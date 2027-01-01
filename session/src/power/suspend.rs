//! Attended RG40XX V BaseOS trial only. No wake-source or power-policy changes.
use super::key;
use crate::battery;
use std::{
    fs::{File, read_to_string as read},
    io::{self, Write},
    os::fd::RawFd,
    path::Path,
    time::Instant,
};

const STATS: &str = "/sys/kernel/debug/suspend_stats";
const STATE: &str = "/sys/power/state";

// Device timeouts use CLOCK_MONOTONIC, which excludes the interval in RAM.
// An accepted write alone isn't proof of a successful transition.
fn successes(stats: &str) -> io::Result<u64> {
    let mut lines = stats.lines();
    let count = lines.next().and_then(|line| line.strip_prefix("success: "));
    if lines.next() != Some("fail: 0") {
        return Err(io::Error::other(
            "missing counters or previous suspend failure",
        ));
    }
    count
        .and_then(|s| s.parse().ok())
        .ok_or(io::ErrorKind::InvalidData.into())
}

fn idle(audio_ready: &mut impl FnMut() -> bool) -> io::Result<()> {
    if read("/proc/asound/card0/pcm0p/sub0/status")?.trim() != "closed" || !audio_ready() {
        return Err(io::Error::other(
            "cannot verify idle audio route and leased gain",
        ));
    }
    Ok(())
}

fn enough_reserve(sample: Option<battery::Battery>, standalone: bool) -> bool {
    sample.is_some_and(|b| {
        if standalone {
            b.percent > battery::LOW_SLEEP
        } else {
            b.percent >= battery::SLEEP_RESERVE
        }
    })
}

fn available(standalone: bool) -> io::Result<()> {
    crate::verify_trial_device()?;
    if Path::new("/run/baseos-shutting-down").try_exists()?
        || Path::new("/run/usb-storage-device").try_exists()?
        || !read(STATE)?.split_whitespace().any(|mode| mode == "mem")
        || !read("/sys/power/pm_test")?.starts_with("[none] ")
        || read("/sys/bus/i2c/devices/5-0034/power/wakeup")?.trim() != "enabled"
        || !read("/sys/class/disp/disp/attr/sys")?.contains("backlight(  0)")
        || !enough_reserve(battery::baseos(), standalone)
        || !matches!(
            read("/sys/class/thermal/thermal_zone0/temp")?
                .trim()
                .parse::<i32>(),
            Ok(0..65_000)
        )
    {
        return Err(io::Error::other("suspend inhibited"));
    }
    Ok(())
}

fn quiet(input: RawFd, peer: RawFd) -> io::Result<bool> {
    // The USB gadget can keep wakeup_count blocked indefinitely. Never
    // disable it. Check both descriptors again immediately before commit.
    let mut fds = [input, peer].map(|fd| libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    });
    // SAFETY: both descriptors and the initialized array outlive this call.
    match unsafe { libc::poll(fds.as_mut_ptr(), 2, 0) } {
        -1 => Err(io::Error::last_os_error()),
        n => Ok(n == 0),
    }
}

// ADB disappears in standby. Keep both gauge samples in the RAM log;
// /proc/uptime includes sleep, unlike the protocol's monotonic deadlines.
fn sample(phase: &str) -> Option<battery::Battery> {
    let value = |path| read(path).ok().and_then(|s| s.trim().parse::<u64>().ok());
    let uptime = read("/proc/uptime").unwrap_or_default();
    let seconds = uptime.split_whitespace().next().unwrap_or("?");
    let usb = value("/sys/class/power_supply/axp2202-usb/online");
    let charge = value("/sys/class/power_supply/axp2202-battery/charge_counter");
    let reading = battery::baseos();
    let percent = reading.as_ref().map(|battery| battery.percent);
    eprintln!(
        "session: {phase} uptime={seconds} usb={usb:?} percent={percent:?} charge={charge:?}"
    );
    reading
}

fn request(input: RawFd, peer: RawFd, deadline: Instant, standalone: bool) -> io::Result<()> {
    available(standalone)?;
    let before = successes(&read(STATS)?)?;
    // Open the existing attribute only, never create or truncate a file.
    let mut state = File::options().write(true).open(STATE)?;
    if !key::released(input)? || !quiet(input, peer)? || Instant::now() >= deadline {
        return Err(io::Error::other("input, peer or deadline changed"));
    }
    // A short or interrupted write is ambiguous. Don't retry it.
    if state.write(b"mem\n")? != 4 {
        return Err(io::Error::other("short suspend request"));
    }
    let after = successes(&read(STATS)?)?;
    if before.checked_add(1) != Some(after) {
        return Err(io::Error::other("suspend not confirmed"));
    }
    eprintln!("session: kernel mem resumed ({before} -> {after})");
    Ok(())
}

pub(super) enum Standby {
    Wake,
    Cancel,
    Countdown(fn(RawFd, RawFd) -> io::Result<bool>),
}

fn confirm_shutdown(input: RawFd, peer: RawFd) -> io::Result<bool> {
    Ok(battery::shutdown_in_standby() && key::released(input)? && quiet(input, peer)?)
}

pub(super) fn enter(
    input: RawFd,
    peer: RawFd,
    deadline: Instant,
    standalone: bool,
    audio_ready: &mut impl FnMut() -> bool,
) -> io::Result<Standby> {
    idle(audio_ready)?;
    if standalone && battery::shutdown_in_standby() {
        return Ok(Standby::Countdown(confirm_shutdown));
    }
    sample("before mem");
    let result = request(input, peer, deadline, standalone);
    let after = sample("after mem");
    // Even a failed write may have cycled drivers. A lost gain lease must
    // close the session, not make a manual resume at unknown gain possible.
    idle(audio_ready)?;
    if let Err(error) = result {
        eprintln!("session: suspend cancelled: {error}");
        return Ok(Standby::Cancel);
    }
    // Userspace cannot supervise the battery during mem. Relight on a
    // low or missing reading but don't automatically restart gameplay.
    if !enough_reserve(after, standalone) {
        eprintln!("session: wake to Pause: battery reserve low or unavailable");
        return Ok(Standby::Cancel);
    }
    Ok(Standby::Wake)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::{fd::AsRawFd, unix::net::UnixStream};

    #[test]
    fn low_or_unknown_reserve_blocks_sleep_and_automatic_play_after_wake() {
        assert!(!enough_reserve(None, true));
        for (percent, allowed) in [(0, false), (10, false), (11, true), (24, true)] {
            assert_eq!(
                enough_reserve(
                    Some(battery::Battery {
                        percent,
                        charging: false
                    }),
                    true
                ),
                allowed
            );
        }
        assert!(!enough_reserve(None, false));
        for (percent, allowed) in [(0, false), (5, false), (24, false), (25, true), (100, true)] {
            for charging in [true, false] {
                assert_eq!(
                    enough_reserve(Some(battery::Battery { percent, charging }), false),
                    allowed
                );
            }
        }
    }

    #[test]
    fn missing_or_failed_kernel_counters_cannot_authorize_sleep() {
        assert_eq!(
            successes("success: 12\nfail: 0\nfailed_freeze: 0\n").unwrap(),
            12
        );
        for stats in [
            "",
            "success: 0",
            "success: -1\nfail: 0",
            "success: 1\nfail: 1",
        ] {
            assert!(successes(stats).is_err());
        }
    }

    #[test]
    fn input_pending_protocol_data_and_peer_loss_all_veto_commit() {
        let (input, mut key) = UnixStream::pair().unwrap();
        let (peer, mut host) = UnixStream::pair().unwrap();
        let check = || quiet(input.as_raw_fd(), peer.as_raw_fd()).unwrap();
        assert!(check());
        host.write_all(b"{").unwrap();
        assert!(!check());
        std::io::Read::read_exact(&mut &peer, &mut [0]).unwrap();
        key.write_all(b"k").unwrap();
        assert!(!check());
        std::io::Read::read_exact(&mut &input, &mut [0]).unwrap();
        assert!(check());
        drop(host);
        assert!(!check());
    }
}
