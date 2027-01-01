//! Supervised lifecycle trials. Only explicit "suspend" can request kernel sleep.
mod button;
mod key;
mod marker;
mod suspend;
use serde::Deserialize;
use serde_json::json;
use std::{
    ffi::OsStr,
    io::{self, ErrorKind, Read, Write},
    os::unix::net::UnixStream,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

pub struct Trial {
    reason: &'static str,
    seconds: u64,
}

#[derive(Deserialize)]
struct Message {
    v: u8,
    op: String,
    id: Option<u64>,
    sleep_resume: Option<String>,
}

impl Trial {
    pub fn parse(value: &OsStr) -> io::Result<Self> {
        if let Some(reason) = ["button", "live", "suspend"]
            .into_iter()
            .find(|&name| value == name)
        {
            return Ok(Self { reason, seconds: 0 });
        }
        let invalid = || io::Error::new(ErrorKind::InvalidInput, "invalid RETROFLUX_TRIAL_POWER");
        let (reason, delay) = value
            .to_str()
            .and_then(|s| s.split_once(':'))
            .ok_or_else(invalid)?;
        let reason = ["tap", "idle", "hold"]
            .into_iter()
            .find(|&r| r == reason)
            .ok_or_else(invalid)?;
        let seconds: u64 = delay.parse().map_err(|_| invalid())?;
        if !(1..=60).contains(&seconds) || seconds.to_string() != delay {
            return Err(invalid());
        }
        Ok(Self { reason, seconds })
    }

    pub fn physical(&self) -> bool {
        self.reason == "button" || self.live()
    }

    pub fn live(&self) -> bool {
        matches!(self.reason, "live" | "suspend")
    }

    pub fn serve(
        self,
        mut stream: UnixStream,
        standalone: Option<&AtomicBool>,
        audio_ready: impl FnMut() -> bool,
    ) {
        if self.physical() {
            if let Err(error) = button::serve(
                &mut stream,
                self.live(),
                standalone,
                (self.reason == "suspend").then_some(audio_ready),
            ) {
                // A normal UI Quit also disconnects the socket. For other
                // failures (including a bad heartbeat), fail closed even if
                // the child returns zero before the watchdog expires.
                if let Some(ready) = standalone
                    && !matches!(
                        error.kind(),
                        ErrorKind::BrokenPipe | ErrorKind::UnexpectedEof
                    )
                {
                    ready.store(false, Ordering::Release);
                }
                eprintln!("session: button trial aborted: {error}");
            }
            return;
        }
        let result = self.exchange(
            &mut stream,
            Duration::from_secs(self.seconds),
            Duration::from_secs(3),
            Duration::from_secs(1),
        );
        match result {
            Ok(event) => eprintln!("session: simulated {}: {event}", self.reason),
            Err(error) => eprintln!(
                "session: simulated {} aborted: {}",
                self.reason,
                error.kind()
            ),
        }
    }

    fn exchange(
        &self,
        stream: &mut UnixStream,
        minimum: Duration,
        timeout: Duration,
        sleep: Duration,
    ) -> io::Result<&'static str> {
        stream.set_write_timeout(Some(timeout))?;
        if receive(stream, Instant::now() + timeout)?.op != "hello" {
            return Err(ErrorKind::InvalidData.into());
        }
        let arm = json!({"v":1,"op":"arm","reason":self.reason,"seconds":self.seconds});
        let armed = Instant::now();
        writeln!(stream, "{arm}")?;
        // Only idle can be deferred by input. Leave time for cancellation,
        // neutral input and orderly game teardown before the trial watchdog.
        let limit = if self.reason == "idle" {
            Duration::from_secs(70)
        } else {
            minimum + timeout
        };
        if receive(stream, armed + limit)?.op != "due" || armed.elapsed() < minimum {
            return Err(ErrorKind::InvalidData.into());
        }
        if self.reason == "hold" {
            writeln!(stream, "{}", json!({"v":1,"op":"close","id":1}))?;
            return Ok("close requested");
        }

        let deadline = Instant::now() + timeout;
        writeln!(
            stream,
            "{}",
            json!({"v":1,"op":"prepare","id":1,"timeout_ms":timeout.as_millis()})
        )?;
        let denial = match receive(stream, deadline) {
            Err(error) if error.kind() == ErrorKind::TimedOut => "timeout",
            Err(error) => return Err(error),
            Ok(reply) if reply.id != Some(1) => return Err(ErrorKind::InvalidData.into()),
            Ok(reply) if reply.op == "busy" => "busy",
            Ok(reply) if reply.op == "failed" => "failed",
            Ok(reply) if reply.op == "prepared" => {
                // The mock sleep must be silent. EOF is not a wake.
                match timed_read(stream, &mut [0], sleep) {
                    Err(e) if e.kind() == ErrorKind::TimedOut => (),
                    Err(e) => return Err(e),
                    Ok(_) => return Err(ErrorKind::InvalidData.into()),
                }
                writeln!(stream, "{}", json!({"v":1,"op":"wake","id":1}))?;
                return Ok("wake sent");
            }
            _ => return Err(ErrorKind::InvalidData.into()),
        };
        writeln!(stream, "{}", json!({"v":1,"op":"cancel","id":1}))?;
        Ok(denial)
    }
}

fn timed_read(stream: &mut UnixStream, buf: &mut [u8], remaining: Duration) -> io::Result<usize> {
    if remaining.is_zero() {
        return Err(ErrorKind::TimedOut.into());
    }
    stream.set_read_timeout(Some(remaining))?;
    match stream.read(buf) {
        Err(e) if e.kind() == ErrorKind::WouldBlock => Err(ErrorKind::TimedOut.into()),
        Ok(0) => Err(ErrorKind::UnexpectedEof.into()),
        result => result,
    }
}

// A lockstep peer never pipelines. Reject trailing bytes rather than letting
// read-ahead hide a duplicate acknowledgement during simulated sleep.
fn receive(stream: &mut UnixStream, deadline: Instant) -> io::Result<Message> {
    let mut line = [0; 256];
    let mut used = 0;
    while used < line.len() {
        let n = timed_read(
            stream,
            &mut line[used..],
            deadline.saturating_duration_since(Instant::now()),
        )?;
        used += n;
        let bytes = &line[..used];
        if let Some(lf) = bytes.iter().position(|&b| b == b'\n') {
            if Instant::now() >= deadline {
                return Err(ErrorKind::TimedOut.into());
            }
            if lf + 1 == used {
                return parse(bytes);
            }
            break;
        }
    }
    Err(ErrorKind::InvalidData.into())
}

fn parse(bytes: &[u8]) -> io::Result<Message> {
    if bytes.trim_ascii_start().starts_with(b"{") {
        let msg: Message = serde_json::from_slice(bytes)?;
        if msg.v == 1 {
            return Ok(msg);
        }
    }
    Err(ErrorKind::InvalidData.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::Shutdown,
        thread,
    };

    const TIMEOUT: Duration = Duration::from_secs(3);
    const SLEEP: Duration = Duration::from_millis(20);
    const PREPARED: &str = "{\"v\":1,\"op\":\"prepared\",\"id\":1}\n";

    #[test]
    fn strict_selection() {
        for value in ["tap:1", "hold:60", "idle:5", "button", "live", "suspend"] {
            assert!(Trial::parse(value.as_ref()).is_ok());
        }
        for value in [
            "",
            "tap",
            "off:2",
            "tap:0",
            "tap:61",
            "idle:+2",
            "hold:1:2",
            "button:1",
            "suspend:1",
            "suspend ",
        ] {
            assert!(Trial::parse(value.as_ref()).is_err());
        }
    }

    fn expect(peer: &UnixStream, expected: serde_json::Value) {
        let mut line = String::new();
        BufReader::new(peer).read_line(&mut line).unwrap();
        assert!(line.ends_with('\n') && line.len() <= 256);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&line).unwrap(),
            expected
        );
    }

    fn due(
        reason: &'static str,
        minimum: Duration,
        timeout: Duration,
    ) -> (UnixStream, thread::JoinHandle<io::Result<&'static str>>) {
        let (mut server, mut peer) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(TIMEOUT)).unwrap();
        let trial = Trial { reason, seconds: 1 };
        let task = thread::spawn(move || trial.exchange(&mut server, minimum, timeout, SLEEP));
        writeln!(peer, "{}", json!({"v":1,"op":"hello","extra":true})).unwrap();
        expect(&peer, json!({"v":1,"op":"arm","reason":reason,"seconds":1}));
        writeln!(peer, "{}", json!({"v":1,"op":"due"})).unwrap();
        if reason != "hold" && minimum.is_zero() {
            expect(
                &peer,
                json!({"v":1,"op":"prepare","id":1,"timeout_ms":timeout.as_millis()}),
            );
        }
        (peer, task)
    }

    #[test]
    fn prepared_wakes_after_silent_interval() {
        let (mut server, mut peer) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(TIMEOUT)).unwrap();
        let trial = Trial {
            reason: "tap",
            seconds: 1,
        };
        let task =
            thread::spawn(move || trial.exchange(&mut server, Duration::ZERO, TIMEOUT, SLEEP));
        let start = Instant::now();
        for (i, line) in include_str!("../tests/fixtures/power-trial-v1.jsonl")
            .lines()
            .enumerate()
        {
            if i % 2 == 0 {
                writeln!(peer, "{line}").unwrap();
            } else {
                expect(&peer, serde_json::from_str(line).unwrap());
            }
        }
        assert!(start.elapsed() >= SLEEP);
        assert_eq!(task.join().unwrap().unwrap(), "wake sent");
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn hold_only_requests_close_and_never_before_due() {
        let (mut peer, task) = due("hold", Duration::ZERO, TIMEOUT);
        expect(&peer, json!({"v":1,"op":"close","id":1}));
        assert_eq!(task.join().unwrap().unwrap(), "close requested");
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
        let (mut peer, task) = due("hold", TIMEOUT, TIMEOUT);
        assert!(task.join().unwrap().is_err());
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn silent_handshake_does_not_rely_on_the_child_watchdog() {
        let (mut server, mut peer) = UnixStream::pair().unwrap();
        let trial = Trial {
            reason: "tap",
            seconds: 1,
        };
        peer.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        let task = thread::spawn(move || trial.exchange(&mut server, Duration::ZERO, SLEEP, SLEEP));
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
        assert_eq!(
            task.join().unwrap().unwrap_err().kind(),
            ErrorKind::TimedOut
        );
    }

    #[test]
    fn losing_the_peer_before_cancellation_is_a_transport_error() {
        let (mut peer, task) = due("tap", Duration::ZERO, TIMEOUT);
        peer.shutdown(Shutdown::Read).unwrap();
        writeln!(peer, "{}", json!({"v":1,"op":"failed","id":1})).unwrap();
        assert!(task.join().unwrap().is_err());
    }

    #[test]
    fn denial_or_partial_reply_timeout_cancels_once() {
        for op in ["busy", "failed", "timeout"] {
            let timeout = if op == "timeout" {
                Duration::from_millis(50)
            } else {
                TIMEOUT
            };
            let (mut peer, task) = due("idle", Duration::ZERO, timeout);
            if op == "timeout" {
                peer.write_all(b"{").unwrap();
            } else {
                writeln!(peer, "{}", json!({"v":1,"op":op,"id":1})).unwrap();
            }
            expect(&peer, json!({"v":1,"op":"cancel","id":1}));
            assert_eq!(task.join().unwrap().unwrap(), op);
            assert_eq!(peer.read(&mut [0]).unwrap(), 0);
        }
    }

    #[test]
    fn stale_duplicate_unexpected_or_eof_never_wakes() {
        for input in [
            String::new(),
            PREPARED.into(),
            PREPARED.repeat(2),
            PREPARED.replace("id\":1", "id\":2"),
            PREPARED.replace("prepared", "due"),
            PREPARED.replace("\"v\":1,", ""),
        ] {
            let (mut peer, task) = due("tap", Duration::ZERO, TIMEOUT);
            peer.write_all(input.as_bytes()).unwrap();
            if input.is_empty() || input == PREPARED {
                peer.shutdown(Shutdown::Write).unwrap();
            }
            assert!(task.join().unwrap().is_err());
            assert_eq!(peer.read(&mut [0]).unwrap(), 0);
        }
    }

    #[test]
    fn framing_includes_lf_in_limit_and_requires_versioned_object() {
        for (input, valid) in [
            (format!("{:255}\n", r#"{"v":1,"op":"hello"}"#), true),
            (format!("{:256}\n", r#"{"v":1,"op":"hello"}"#), false),
            ("[1,\"hello\",null]\n".into(), false),
            ("{\"v\":2,\"op\":\"hello\"}\n".into(), false),
            (PREPARED.trim_end().into(), false),
        ] {
            let (mut server, mut peer) = UnixStream::pair().unwrap();
            peer.write_all(input.as_bytes()).unwrap();
            drop(peer);
            assert_eq!(
                receive(&mut server, Instant::now() + TIMEOUT).is_ok(),
                valid
            );
        }
    }
}
