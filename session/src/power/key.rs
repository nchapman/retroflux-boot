//! Passive evdev reader for the RG40XX V BaseOS button trial.
use std::{
    cell::Cell,
    fs::{self, File},
    io::{self, ErrorKind, Read},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
    path::Path,
    time::Duration,
};

const NAME: &str = "axp2202-pek";
const EV_SYN: u16 = 0;
const SYN_DROPPED: u16 = 3;
const EV_KEY: u16 = 1;
const KEY_POWER: u16 = 116;
const MAX_TAP: Duration = Duration::from_millis(600);
const HOLD: Duration = Duration::from_millis(1200);

pub(super) fn open() -> io::Result<File> {
    crate::verify_trial_device()?;
    let mut node = None;
    for entry in fs::read_dir("/sys/class/input")? {
        let entry = entry?;
        let name = entry.file_name();
        if !name
            .to_str()
            .and_then(|s| s.strip_prefix("event"))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        {
            continue;
        }
        let device = fs::read_to_string(entry.path().join("device/name"))?;
        if device.strip_suffix('\n') == Some(NAME) && node.replace(name).is_some() {
            return Err(io::Error::other("ambiguous power key"));
        }
    }
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC | libc::O_NOFOLLOW)
        .open(Path::new("/dev/input").join(node.ok_or(ErrorKind::NotFound)?))?;
    let fd = file.as_raw_fd();
    let mut name = [0u8; 128];
    let get_name = libc::_IOR::<[u8; 128]>(b'E' as u32, 0x06);
    // SAFETY: EVIOCGNAME writes at most the encoded buffer size on this live fd.
    let n = unsafe { libc::ioctl(fd, get_name, name.as_mut_ptr()) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    if n as usize != NAME.len() + 1
        || &name[..NAME.len()] != NAME.as_bytes()
        || name[NAME.len()] != 0
    {
        return Err(ErrorKind::Unsupported.into());
    }
    // As in BaseOS charger-wait.c, select event time on this reader only.
    let set_clock = libc::_IOW::<libc::c_int>(b'E' as u32, 0xa0);
    // SAFETY: EVIOCSCLOCKID copies one int synchronously from the supplied pointer.
    if unsafe { libc::ioctl(fd, set_clock, &libc::CLOCK_MONOTONIC) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(file)
}

pub(super) fn released(fd: libc::c_int) -> io::Result<bool> {
    // EVIOCGKEY returns a bitmap indexed by key code, not a list of events.
    let mut bits = [0u8; 16];
    let get = libc::_IOR::<[u8; 16]>(b'E' as u32, 0x18);
    // SAFETY: the caller owns the evdev handle throughout; the ioctl
    // copies at most the encoded buffer size and retains no pointer.
    let n = unsafe { libc::ioctl(fd, get, bits.as_mut_ptr()) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    let key = usize::from(KEY_POWER);
    Ok(n as usize == bits.len() && bits[key / 8] & (1 << (key % 8)) == 0)
}

pub(super) fn now() -> io::Result<Duration> {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: clock_gettime writes one timespec and retains no pointer.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Duration::new(t.tv_sec as u64, t.tv_nsec as u32))
}

#[derive(Default)]
pub(super) struct Button {
    pressed: Cell<Option<Duration>>,
    can_hold: Cell<bool>,
    accept_after: Cell<Duration>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Press {
    Tap,
    Hold,
}

impl Button {
    // Compare event timestamps, not read time: the wake press can be queued
    // through driver resume or split across the host's neutral-input barrier.
    pub(super) fn rearm(&self) -> io::Result<()> {
        self.pressed.set(None);
        self.accept_after.set(now()? + MAX_TAP);
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn start_hold(&self, start: Duration) {
        self.pressed.set(Some(start));
        self.can_hold.set(true);
    }

    pub(super) fn hold_wait(
        &self,
        clock: impl FnOnce() -> io::Result<Duration>,
    ) -> io::Result<Option<Duration>> {
        let Some(start) = self.pressed.get().filter(|_| self.can_hold.get()) else {
            return Ok(None);
        };
        Ok(Some((start + HOLD).saturating_sub(clock()?)))
    }

    // Stop at the first gesture, leaving any second tap readable for the next poll.
    pub(super) fn read(&self, file: &File) -> io::Result<Option<Press>> {
        self.read_with_clock(file, now, || released(file.as_raw_fd()))
    }

    pub(super) fn read_with_clock(
        &self,
        mut file: &File,
        clock: impl Fn() -> io::Result<Duration>,
        is_up: impl Fn() -> io::Result<bool>,
    ) -> io::Result<Option<Press>> {
        let mut bytes = [0; size_of::<libc::input_event>()];
        for _ in 0..16 {
            match file.read(&mut bytes) {
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    // Drain queued edges first: a short press may have ended
                    // before the deadline even if this thread woke up late.
                    if self.hold_wait(&clock)? == Some(Duration::ZERO) {
                        self.can_hold.set(false);
                        if !is_up()? {
                            self.pressed.set(None);
                            return Ok(Some(Press::Hold));
                        }
                    }
                    break;
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) if n != bytes.len() => return Err(ErrorKind::InvalidData.into()),
                Ok(_) => (),
            }
            // SAFETY: one complete native input_event; all fields are integers.
            let event = unsafe { bytes.as_ptr().cast::<libc::input_event>().read_unaligned() };
            if (event.type_, event.code) == (EV_SYN, SYN_DROPPED) {
                return Err(io::Error::other("power input dropped"));
            }
            if (event.type_, event.code) != (EV_KEY, KEY_POWER) {
                continue;
            }
            let t = event.time;
            if t.tv_sec < 0 || !(0..1_000_000).contains(&t.tv_usec) {
                return Err(ErrorKind::InvalidData.into());
            }
            let at = Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
            if at < self.accept_after.get() {
                continue;
            }
            match event.value {
                1 => {
                    if self.pressed.get().is_none() {
                        self.pressed.set(Some(at));
                        self.can_hold
                            .set(clock()?.checked_sub(at).is_some_and(|age| age <= MAX_TAP));
                    } else {
                        self.can_hold.set(false);
                    }
                }
                2 => (),
                0 => {
                    let Some(start) = self.pressed.take() else {
                        continue;
                    };
                    let held = at.checked_sub(start).ok_or(ErrorKind::InvalidData)?;
                    let queued = clock()?.checked_sub(at).ok_or(ErrorKind::InvalidData)?;
                    if queued > MAX_TAP {
                        continue;
                    }
                    if held <= MAX_TAP {
                        return Ok(Some(Press::Tap));
                    }
                    if self.can_hold.get() && held >= HOLD {
                        return Ok(Some(Press::Hold));
                    }
                }
                _ => return Err(ErrorKind::InvalidData.into()),
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::Write,
        os::{fd::OwnedFd, unix::net::UnixStream},
    };

    fn stream() -> (File, UnixStream) {
        let (reader, writer) = UnixStream::pair().unwrap();
        reader.set_nonblocking(true).unwrap();
        (File::from(OwnedFd::from(reader)), writer)
    }

    fn send(mut peer: &UnixStream, at: Duration, kind: u16, code: u16, value: i32) {
        peer.write_all(&(at.as_secs() as libc::time_t).to_ne_bytes())
            .unwrap();
        peer.write_all(&(at.subsec_micros() as libc::suseconds_t).to_ne_bytes())
            .unwrap();
        peer.write_all(&kind.to_ne_bytes()).unwrap();
        peer.write_all(&code.to_ne_bytes()).unwrap();
        peer.write_all(&value.to_ne_bytes()).unwrap();
    }

    #[test]
    fn matching_edges_survive_poll_boundaries_and_leave_second_tap_queued() {
        let (file, peer) = stream();
        let taps = Button::default();
        let end = now().unwrap();
        let first = end - Duration::from_millis(200);
        send(&peer, first - MAX_TAP, EV_KEY, KEY_POWER, 1);
        send(&peer, first, EV_KEY, 115, 0);
        assert_eq!(taps.read(&file).unwrap(), None);
        send(&peer, first, EV_KEY, KEY_POWER, 0);
        send(&peer, first, EV_KEY, KEY_POWER, 0);
        send(
            &peer,
            end - Duration::from_millis(130),
            EV_KEY,
            KEY_POWER,
            1,
        );
        send(&peer, end, EV_KEY, KEY_POWER, 0);
        assert_eq!(taps.read(&file).unwrap(), Some(Press::Tap));
        assert_eq!(taps.read(&file).unwrap(), Some(Press::Tap));
        assert_eq!(taps.read(&file).unwrap(), None);
    }

    #[test]
    fn wake_edges_and_presses_straddling_rearm_cannot_trigger_a_second_sleep() {
        let (file, peer) = stream();
        let taps = Button::default();
        let end = now().unwrap();
        let queued = end - Duration::from_millis(200);
        send(&peer, queued, EV_KEY, KEY_POWER, 1);
        assert_eq!(taps.read(&file).unwrap(), None);
        taps.rearm().unwrap();
        send(&peer, queued, EV_KEY, KEY_POWER, 0);
        send(&peer, queued, EV_KEY, KEY_POWER, 1);
        send(&peer, end, EV_KEY, KEY_POWER, 0);
        assert_eq!(taps.read(&file).unwrap(), None);
        // A delayed read must still reject an old down with a fresh release.
        taps.accept_after.set(end - Duration::from_millis(50));
        send(&peer, queued, EV_KEY, KEY_POWER, 1);
        send(&peer, end, EV_KEY, KEY_POWER, 0);
        assert_eq!(taps.read(&file).unwrap(), None);
        send(&peer, end, EV_KEY, KEY_POWER, 1);
        send(&peer, end, EV_KEY, KEY_POWER, 0);
        assert_eq!(taps.read(&file).unwrap(), Some(Press::Tap));
    }

    #[test]
    fn stale_taps_orphans_and_repeated_hold_do_not_trigger() {
        let (file, peer) = stream();
        let end = now().unwrap();
        for (ago, value) in [
            (2100, 1),
            (2000, 0),
            (700, 0),
            (601, 1),
            (90, 2),
            (80, 1),
            (0, 0),
        ] {
            send(
                &peer,
                end - Duration::from_millis(ago),
                EV_KEY,
                KEY_POWER,
                value,
            );
        }
        assert_eq!(Button::default().read(&file).unwrap(), None);
    }

    #[test]
    fn hold_fires_once_while_still_down_with_or_without_autorepeat() {
        let ms = Duration::from_millis;
        let down = ms(10_000);
        for repeats in [false, true] {
            let (file, peer) = stream();
            let button = Button::default();
            let read = |elapsed| {
                button
                    .read_with_clock(&file, || Ok(down + ms(elapsed)), || Ok(false))
                    .unwrap()
            };
            send(&peer, down, EV_KEY, KEY_POWER, 1);
            assert_eq!(read(0), None);
            if repeats {
                for elapsed in [257, 317, 1187] {
                    send(&peer, down + ms(elapsed), EV_KEY, KEY_POWER, 2);
                    assert_eq!(read(elapsed), None);
                }
            }
            assert_eq!(read(1199), None);
            assert_eq!(read(1200), Some(Press::Hold));
            send(&peer, down + ms(1237), EV_KEY, KEY_POWER, 2);
            assert_eq!(read(1237), None);
            send(&peer, down + ms(4000), EV_KEY, KEY_POWER, 0);
            assert_eq!(read(4000), None);
        }
    }

    #[test]
    fn expired_timer_checks_physical_state_and_drains_queued_releases_first() {
        let down = Duration::from_secs(10);
        let (file, peer) = stream();
        let button = Button::default();
        button.start_hold(down);
        let expired = || Ok(down + HOLD);
        assert_eq!(
            button.read_with_clock(&file, expired, || Ok(true)).unwrap(),
            None
        );
        assert_eq!(button.hold_wait(expired).unwrap(), None);

        button.start_hold(down);
        send(
            &peer,
            down + Duration::from_millis(1150),
            EV_KEY,
            KEY_POWER,
            0,
        );
        assert_eq!(
            button
                .read_with_clock(&file, expired, || panic!("already released"))
                .unwrap(),
            None
        );
        assert_eq!(button.hold_wait(expired).unwrap(), None);
    }

    #[test]
    fn queued_release_uses_fresh_edges_even_if_the_timer_has_not_run() {
        let ms = Duration::from_millis;
        let down = ms(10_000);
        for (length, down_age, up_age, expected) in [
            (600, 0, 0, Some(Press::Tap)),
            (601, 0, 0, None),
            (1199, 0, 0, None),
            (1200, 0, 0, Some(Press::Hold)),
            (3000, 600, 600, Some(Press::Hold)),
            (3001, 0, 0, Some(Press::Hold)),
            (1500, 601, 0, None),
            (1500, 0, 601, None),
        ] {
            let (file, peer) = stream();
            let button = Button::default();
            let read = |at| {
                button
                    .read_with_clock(&file, || Ok(at), || Ok(false))
                    .unwrap()
            };
            send(&peer, down, EV_KEY, KEY_POWER, 1);
            assert_eq!(read(down + ms(down_age)), None);
            send(&peer, down + ms(600), EV_KEY, KEY_POWER, 2);
            assert_eq!(read(down + ms(600)), None);
            let up = down + ms(length);
            send(&peer, up, EV_KEY, KEY_POWER, 0);
            send(&peer, up, EV_KEY, KEY_POWER, 0);
            assert_eq!(read(up + ms(up_age)), expected);
            assert_eq!(read(up + ms(up_age)), None);
        }
    }

    #[test]
    fn orphan_repeat_duplicate_down_and_wake_hold_cannot_close() {
        let down = Duration::from_secs(10);
        for edges in [&[2][..], &[1, 1], &[1]] {
            let (file, peer) = stream();
            let button = Button::default();
            for &value in edges {
                send(&peer, down, EV_KEY, KEY_POWER, value);
            }
            assert_eq!(
                button
                    .read_with_clock(&file, || Ok(down), || Ok(false))
                    .unwrap(),
                None
            );
            if edges == [1] {
                button.rearm().unwrap();
            }
            let up = down + Duration::from_secs(2);
            send(&peer, up, EV_KEY, KEY_POWER, 0);
            assert_eq!(
                button
                    .read_with_clock(&file, || Ok(up), || Ok(false))
                    .unwrap(),
                None
            );
        }
    }

    #[test]
    fn dropped_invalid_short_or_detached_stream_aborts() {
        for (kind, code, value) in [(EV_SYN, SYN_DROPPED, 0), (EV_KEY, KEY_POWER, 3)] {
            let (file, peer) = stream();
            send(&peer, now().unwrap(), kind, code, value);
            assert!(Button::default().read(&file).is_err());
        }
        let (file, mut peer) = stream();
        peer.write_all(&[1]).unwrap();
        assert_eq!(
            Button::default().read(&file).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        drop(peer);
        assert_eq!(
            Button::default().read(&file).unwrap_err().kind(),
            ErrorKind::UnexpectedEof
        );
    }
}
