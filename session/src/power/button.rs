//! The trial blanks the backlight, never the framebuffer or the kernel.
//! A single poll owner can relight the panel even while the core is saving.
use super::{Message, key, parse, receive};
use crate::panel;
use std::{
    io::{self, ErrorKind, Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    time::{Duration, Instant},
};

const GRACE: Duration = Duration::from_secs(5);
const RECOVERY: Duration = Duration::from_secs(10);
const ARM: Duration = Duration::from_secs(65);

fn handshake(stream: &mut UnixStream) -> io::Result<()> {
    let handshake = Duration::from_secs(3);
    stream.set_write_timeout(Some(handshake))?;
    if receive(stream, Instant::now() + handshake)?.op != "hello" {
        return Err(ErrorKind::InvalidData.into());
    }
    stream.write_all(b"{\"v\":1,\"op\":\"watch\"}\n")?;
    if receive(stream, Instant::now() + handshake)?.op != "listening" {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(())
}

pub(super) fn serve(stream: &mut UnixStream) -> io::Result<()> {
    handshake(stream)?;
    let input = key::open()?;
    let mut taps = key::Taps::default();
    let mut watch = Watch::new(stream, input.as_raw_fd(), || taps.read(&input))?;
    eprintln!("session: watching for one short Power tap");
    match watch.next(Instant::now() + ARM)? {
        Event::Tap => (),
        Event::Timer => return watch.send("done"),
        Event::Reply(_) => return Err(ErrorKind::InvalidData.into()),
    }
    let start = Instant::now();
    let mut panel = panel::blank()?;
    watch.cycle(start, GRACE, RECOVERY, || panel.restore())
}

enum Event {
    Tap,
    Timer,
    Reply(Message),
}

struct Watch<'a, F> {
    peer: &'a mut UnixStream,
    input: libc::c_int,
    tap: F,
    line: [u8; 256],
    used: usize,
}

impl<'a, F: FnMut() -> io::Result<bool>> Watch<'a, F> {
    fn new(peer: &'a mut UnixStream, input: libc::c_int, tap: F) -> io::Result<Self> {
        peer.set_nonblocking(true)?;
        Ok(Self {
            peer,
            input,
            tap,
            line: [0; 256],
            used: 0,
        })
    }

    fn send(&mut self, op: &str) -> io::Result<()> {
        let line = format!("{{\"v\":1,\"op\":\"{op}\",\"id\":1}}\n");
        self.peer.write_all(line.as_bytes())
    }

    fn cycle(
        &mut self,
        start: Instant,
        grace: Duration,
        recovery: Duration,
        mut restore: impl FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        let end = start + recovery;
        let mut wake = false;
        self.send("doze")?;
        let mut phase = Phase::Saving;
        let result = loop {
            let deadline = if phase == Phase::Quiet {
                start + grace
            } else {
                end
            };
            match self.next(deadline)? {
                Event::Tap => {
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
                    if message.id != Some(1) || Instant::now() >= end {
                        break "cancel";
                    }
                    phase = match (phase, message.op.as_str()) {
                        (Phase::Saving, "quiet") => Phase::Quiet,
                        (Phase::Closing, "prepared") => Phase::Prepared,
                        (Phase::Saving | Phase::Closing, "busy" | "failed") => break "cancel",
                        _ => return Err(ErrorKind::InvalidData.into()),
                    };
                    eprintln!("session: button {phase:?} at {:?}", start.elapsed());
                }
            }
            if wake && matches!(phase, Phase::Quiet | Phase::Prepared) {
                break "wake";
            }
        };
        if !wake {
            restore()?;
        }
        eprintln!(
            "session: button {result} at {:?} ({phase:?})",
            start.elapsed()
        );
        self.send(result)
    }

    fn next(&mut self, deadline: Instant) -> io::Result<Event> {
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
            let ms = remaining.as_micros().div_ceil(1000).max(1) as libc::c_int;
            // SAFETY: both owned endpoints remain open during this synchronous
            // call and the array contains exactly two initialized pollfds.
            if unsafe { libc::poll(fds.as_mut_ptr(), 2, ms) } < 0 {
                let error = io::Error::last_os_error();
                if error.kind() == ErrorKind::Interrupted {
                    continue;
                }
                return Err(error);
            }
            if fds.iter().any(|fd| fd.revents & !libc::POLLIN != 0) {
                return Err(ErrorKind::BrokenPipe.into());
            }
            if fds[0].revents != 0 && (self.tap)()? {
                return Ok(Event::Tap);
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
