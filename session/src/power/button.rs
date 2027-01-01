//! Physical Power trials share one save and input protocol.
//! A single poll owner can relight the panel even while the core is saving.
use super::{Message, key, parse, receive, suspend};
use super::{key::Press, marker::SleepMarker, suspend::Standby};
use crate::{
    battery::{self, Decision, Low, Monitor},
    panel,
};
use std::{
    io::{self, ErrorKind, Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const GRACE: Duration = Duration::from_secs(5);
const LOW_STANDBY: Duration = Duration::from_secs(30);
const RECOVERY: Duration = Duration::from_secs(10);
const ARM: Duration = Duration::from_secs(65);

fn handshake(stream: &mut UnixStream, live: bool) -> io::Result<()> {
    let handshake = Duration::from_secs(3);
    stream.set_write_timeout(Some(handshake))?;
    if receive(stream, Instant::now() + handshake)?.op != "hello" {
        return Err(ErrorKind::InvalidData.into());
    }
    if live {
        stream.write_all(b"{\"v\":1,\"op\":\"watch-live\"}\n")?;
    } else {
        stream.write_all(b"{\"v\":1,\"op\":\"watch\"}\n")?;
    }
    let ready = receive(stream, Instant::now() + handshake)?;
    if ready.op != "listening" || ready.id != live.then_some(1) {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(())
}

type Gauge<'a> = &'a mut dyn FnMut() -> Option<Low>;
type Sleep<'a> = &'a mut dyn FnMut(Instant) -> io::Result<Standby>;

pub(super) fn serve(
    stream: &mut UnixStream,
    live: bool,
    standalone: Option<&AtomicBool>,
    audio: Option<impl FnMut() -> bool>,
) -> io::Result<()> {
    handshake(stream, live)?;
    let input = key::open()?;
    let button = key::Button::default();
    let input_fd = input.as_raw_fd();
    let peer = stream.as_raw_fd();
    let mut sleep = audio.map(|mut ready| {
        move |deadline| suspend::enter(input_fd, peer, deadline, standalone.is_some(), &mut ready)
    });
    let mut watch = Watch::new(stream, input.as_raw_fd(), || button.read(&input))?;
    watch.hold_timer = standalone.map(|_| &button);
    if live {
        if let Some(ready) = standalone {
            ready.store(true, Ordering::Release);
            eprintln!("session: standalone Power ready");
        } else if sleep.is_some() {
            eprintln!("session: attended suspend ready");
        } else {
            eprintln!("session: live Power ready");
        }
        watch.heartbeat = Some(Duration::from_secs(25));
        let mut read_battery = battery::warning;
        loop {
            let gauge = standalone.map(|_| &mut read_battery as Gauge<'_>);
            if watch.wait_awake(gauge)? {
                return Ok(());
            }
            let start = Instant::now();
            let mut panel = panel::blank()?;
            if watch.cycle(
                start,
                GRACE,
                RECOVERY,
                || panel.restore(),
                sleep.as_mut().map(|run| run as Sleep<'_>),
                standalone.map(|_| SleepMarker::tf2()),
            )? {
                panel.leave_for_shutdown();
                return Ok(());
            }
            watch.rearm()?;
            if sleep.is_some() {
                button.rearm()?;
            }
        }
    }
    eprintln!("session: watching for one short Power tap");
    match watch.next(Instant::now() + ARM, false)? {
        Event::Press(_) => (),
        Event::Timer => return watch.send("done"),
        Event::Reply(_) => return Err(ErrorKind::InvalidData.into()),
    }
    let start = Instant::now();
    let mut panel = panel::blank()?;
    watch.cycle(start, GRACE, RECOVERY, || panel.restore(), None, None)?;
    Ok(())
}

enum Event {
    Press(Press),
    Timer,
    Reply(Message),
}

struct Watch<'a, F> {
    peer: &'a mut UnixStream,
    input: libc::c_int,
    read: F,
    hold_timer: Option<&'a key::Button>,
    line: [u8; 256],
    used: usize,
    id: u64,
    heartbeat: Option<Duration>,
}

impl<'a, F: FnMut() -> io::Result<Option<Press>>> Watch<'a, F> {
    fn new(peer: &'a mut UnixStream, input: libc::c_int, read: F) -> io::Result<Self> {
        peer.set_nonblocking(true)?;
        Ok(Self {
            peer,
            input,
            read,
            hold_timer: None,
            line: [0; 256],
            used: 0,
            id: 1,
            heartbeat: None,
        })
    }

    fn send(&mut self, op: &str) -> io::Result<()> {
        let line = format!("{{\"v\":1,\"op\":\"{op}\",\"id\":{}}}\n", self.id);
        self.peer.write_all(line.as_bytes())
    }

    // Only renew supervision after a complete round trip to the UI thread.
    // Keep reading input during that exchange: even a slow acknowledgement
    // must not delay relighting the screen.
    fn listening(
        &mut self,
        timeout: Duration,
        holds: bool,
        mut on_press: impl FnMut(Press) -> io::Result<()>,
    ) -> io::Result<()> {
        let deadline = Instant::now() + timeout;
        loop {
            match self.next(deadline, holds)? {
                Event::Press(press) => on_press(press)?,
                Event::Reply(reply) if reply.op == "listening" && reply.id == Some(self.id) => {
                    // SAFETY: the supervisor owns SIGALRM, blocked before fork.
                    #[cfg(not(test))]
                    unsafe {
                        libc::alarm(90);
                    }
                    return Ok(());
                }
                _ => return Err(ErrorKind::InvalidData.into()),
            }
        }
    }

    fn rearm(&mut self) -> io::Result<()> {
        self.id = self.id.checked_add(1).ok_or(ErrorKind::InvalidData)?;
        // Ignore transition input until the host confirms neutral controls.
        self.listening(Duration::from_secs(35), false, |_| Ok(()))
    }

    // Never carry discharge confirmations across a tap or a cancelled checkpoint.
    fn wait_awake(&mut self, mut gauge: Option<Gauge<'_>>) -> io::Result<bool> {
        let interval = self.heartbeat.ok_or(ErrorKind::InvalidInput)?;
        let standalone = gauge.is_some();
        let mut monitor = Monitor::default();
        let mut first = standalone;
        let mut delay = interval;
        let reason = loop {
            if !first {
                match self.next(Instant::now() + delay, standalone)? {
                    Event::Press(Press::Tap) => return Ok(false),
                    Event::Press(Press::Hold) if self.used == 0 => break "Power hold",
                    Event::Timer if self.used == 0 => (),
                    _ => return Err(ErrorKind::InvalidData.into()),
                }
            }
            let sample = gauge.as_mut().and_then(|read| read());
            let decision = monitor.observe(sample, Instant::now());
            if std::mem::take(&mut first) && decision == Decision::Quiet {
                continue;
            }
            let warning = match decision {
                Decision::Quiet => None,
                Decision::Warn(low) => Some(low),
                Decision::Close => break "critical battery",
            };
            delay = if warning.is_some_and(|low| low.shutdown_pending) {
                interval.min(Duration::from_secs(5))
            } else {
                interval
            };
            match self.ping(standalone, warning, || Ok(()))? {
                Some(Press::Tap) => return Ok(false),
                Some(Press::Hold) => break "Power hold",
                None => (),
            }
        };
        self.send("close")?;
        eprintln!("session: {reason} close requested (id={})", self.id);
        Ok(true)
    }

    fn ping(
        &mut self,
        holds: bool,
        warning: Option<Low>,
        mut on_tap: impl FnMut() -> io::Result<()>,
    ) -> io::Result<Option<Press>> {
        if let Some(low) = warning {
            let mut message = serde_json::json!({
                "v": 1, "op": "heartbeat", "id": self.id, "low_battery": low.percent
            });
            if low.shutdown_pending {
                message["shutdown_pending"] = true.into();
            }
            self.peer.write_all(format!("{message}\n").as_bytes())?;
            eprintln!(
                "session: low battery {}% pending={}",
                low.percent, low.shutdown_pending
            );
        } else {
            self.send("heartbeat")?;
        }
        // Freshness belongs to the evdev read, not the later UI reply.
        let mut pending = None;
        self.listening(Duration::from_secs(7), holds, |press| {
            if pending.is_none() {
                if press == Press::Tap {
                    on_tap()?;
                }
                pending = Some(press);
            }
            Ok(())
        })?;
        Ok(pending)
    }

    fn wait_wake(&mut self, mut restore: impl FnMut() -> io::Result<()>) -> io::Result<()> {
        let interval = self.heartbeat.ok_or(ErrorKind::InvalidInput)?;
        loop {
            match self.next(Instant::now() + interval, false)? {
                Event::Press(Press::Tap) => return restore(),
                Event::Timer if self.used == 0 => {
                    if self.ping(false, None, &mut restore)?.is_some() {
                        return Ok(());
                    }
                }
                _ => return Err(ErrorKind::InvalidData.into()),
            }
        }
    }

    // The first five seconds already elapsed during save and audio release.
    // The remaining wait fits inside the prepared peer's 45-second timeout.
    fn countdown(
        &mut self,
        deadline: Instant,
        confirm: impl FnOnce(libc::c_int, libc::c_int) -> io::Result<bool>,
    ) -> io::Result<&'static str> {
        match self.next(deadline, false)? {
            Event::Press(_) => Ok("wake"),
            Event::Timer if self.used == 0 && confirm(self.input, self.peer.as_raw_fd())? => {
                Ok("close")
            }
            _ => Ok("cancel"),
        }
    }

    // True transfers the blackout and the checkpoint to orderly shutdown.
    fn cycle(
        &mut self,
        start: Instant,
        grace: Duration,
        recovery: Duration,
        mut restore: impl FnMut() -> io::Result<()>,
        sleep: Option<Sleep<'_>>,
        mut marker: Option<SleepMarker<'_>>,
    ) -> io::Result<bool> {
        let end = start + recovery;
        let mut wake = false;
        if marker.is_some() {
            let doze = serde_json::json!({"v":1,"op":"doze","id":self.id,"disk":true});
            self.peer.write_all(format!("{doze}\n").as_bytes())?;
        } else {
            self.send("doze")?;
        }
        let mut phase = Phase::Saving;
        let mut result = loop {
            let deadline = if phase == Phase::Quiet {
                start + grace
            } else {
                end
            };
            match self.next(deadline, false)? {
                Event::Press(_) => {
                    // Never wait for an in-flight save to relight the LCD. Only
                    // its successful completion can unlock automatic resume.
                    if !wake {
                        restore()?;
                        wake = true;
                    }
                }
                Event::Timer if Instant::now() >= end => break "cancel",
                Event::Timer => {
                    if self.used != 0 {
                        return Err(ErrorKind::InvalidData.into());
                    }
                    self.send("prepare")?;
                    phase = Phase::Closing;
                }
                Event::Reply(message) => {
                    if message.id != Some(self.id) || Instant::now() >= end {
                        break "cancel";
                    }
                    phase = match (phase, message.op.as_str()) {
                        (Phase::Saving, "quiet") => {
                            if let Some(marker) = &mut marker
                                && let Err(error) = marker.arm(message.sleep_resume.as_deref())
                            {
                                eprintln!("session: sleep checkpoint unavailable: {error}");
                                break "cancel";
                            }
                            Phase::Quiet
                        }
                        (Phase::Closing, "prepared") => Phase::Prepared,
                        (Phase::Saving | Phase::Closing, "busy" | "failed") => break "cancel",
                        _ => return Err(ErrorKind::InvalidData.into()),
                    };
                    eprintln!("session: button {phase:?} at {:?}", start.elapsed());
                }
            }
            if !wake && phase == Phase::Prepared && self.heartbeat.is_some() {
                if let Some(run) = sleep {
                    // Let an arriving second tap win over suspend. Never
                    // commit while a reply is still arriving or overdue.
                    match self.next(end.min(Instant::now() + Duration::from_millis(30)), false)? {
                        Event::Press(_) => break "wake",
                        Event::Timer if self.used == 0 && Instant::now() < end => {
                            break match run(end)? {
                                Standby::Wake => "wake",
                                Standby::Cancel => "cancel",
                                Standby::Countdown(confirm) if marker.is_some() => {
                                    // Renew the watchdog for the dark wait and teardown.
                                    if self.ping(false, None, &mut restore)?.is_some() {
                                        wake = true;
                                        break "wake";
                                    }
                                    self.countdown(start + LOW_STANDBY, confirm)?
                                }
                                Standby::Countdown(_) => "cancel",
                            };
                        }
                        _ => break "cancel",
                    }
                }
                self.wait_wake(&mut restore)?;
                wake = true;
            }
            if wake && matches!(phase, Phase::Quiet | Phase::Prepared) {
                break "wake";
            }
        };
        if result == "close" {
            let marker = marker.ok_or(ErrorKind::InvalidData)?;
            self.send("close")?;
            marker.keep_for_shutdown();
            eprintln!(
                "session: low standby close requested at {:?}",
                start.elapsed()
            );
            return Ok(true);
        }
        if let Some(marker) = &mut marker
            && let Err(error) = marker.retire()
        {
            // A card fault must not strand the user behind a blank panel.
            eprintln!("session: sleep marker cleanup failed: {error}");
            result = "cancel";
        }
        if !wake {
            restore()?;
        }
        eprintln!(
            "session: button {result} at {:?} ({phase:?})",
            start.elapsed()
        );
        self.send(result)?;
        Ok(false)
    }

    fn next(&mut self, deadline: Instant, holds: bool) -> io::Result<Event> {
        // A wake edge can interrupt a fragmented response. Keep the prefix
        // across poll calls rather than treating the suffix as a new message.
        let line = &mut self.line;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(Event::Timer);
            }
            let mut fds = [self.input, self.peer.as_raw_fd()].map(|fd| libc::pollfd {
                fd,
                events: libc::POLLIN,
                revents: 0,
            });
            // Wake even on a silent key (no auto-repeat). The hold timer
            // never replaces or extends a protocol deadline.
            let hold = match self.hold_timer {
                Some(button) if holds => button.hold_wait(key::now)?,
                _ => None,
            };
            let timeout = remaining.min(hold.unwrap_or(remaining));
            let ms = timeout.as_micros().div_ceil(1000) as libc::c_int;
            // SAFETY: both owned endpoints remain open during this synchronous
            // call and the array contains exactly two initialized pollfds.
            if unsafe { libc::poll(fds.as_mut_ptr(), 2, ms) } < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            // Only the UI socket may disappear during a normal Quit.
            if fds[0].revents & !libc::POLLIN != 0 {
                return Err(io::Error::other("lost Power input"));
            }
            if fds[1].revents & !libc::POLLIN != 0 {
                return Err(ErrorKind::BrokenPipe.into());
            }
            if (fds[0].revents != 0 || hold == Some(Duration::ZERO))
                && let Some(press) = (self.read)().map_err(io::Error::other)?
                && (press == Press::Tap || holds)
            {
                return Ok(Event::Press(press));
            }
            if fds[1].revents != 0 {
                let count = self.peer.read(&mut line[self.used..])?;
                if count == 0 {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                self.used += count;
                let used = self.used;
                if let Some(lf) = line[..used].iter().position(|&b| b == b'\n') {
                    if lf + 1 != used {
                        return Err(ErrorKind::InvalidData.into());
                    }
                    self.used = 0;
                    return parse(&line[..used]).map(Event::Reply);
                }
                if used == line.len() {
                    return Err(ErrorKind::InvalidData.into());
                }
            }
        }
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
enum Phase {
    Saving,
    Quiet,
    Closing,
    Prepared,
}

#[cfg(test)]
mod tests;
