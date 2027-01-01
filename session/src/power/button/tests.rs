use super::*;
use std::{
    io::{BufRead, BufReader},
    sync::mpsc,
    thread,
};

const TRIAL: &str = include_str!("../../../tests/fixtures/power-button-v1.jsonl");
const WAIT: Duration = Duration::from_secs(3);
const SHORT: Duration = Duration::from_millis(30);

struct Trial {
    peer: UnixStream,
    tap: UnixStream,
    lit: mpsc::Receiver<()>,
    task: thread::JoinHandle<io::Result<()>>,
}

impl Trial {
    fn start(grace: Duration, recovery: Duration) -> Self {
        Self::with_sleep(grace, recovery, None::<fn(Instant) -> io::Result<bool>>)
    }

    fn with_sleep(
        grace: Duration,
        recovery: Duration,
        mut sleep: Option<impl FnMut(Instant) -> io::Result<bool> + Send + 'static>,
    ) -> Self {
        let (mut stream, peer) = UnixStream::pair().unwrap();
        let (mut input, tap) = UnixStream::pair().unwrap();
        let (light, lit) = mpsc::channel();
        peer.set_read_timeout(Some(WAIT)).unwrap();
        let task = thread::spawn(move || {
            handshake(&mut stream, false)?;
            let mut watch = Watch::new(&mut stream, input.as_raw_fd(), || {
                input.read_exact(&mut [0])?;
                Ok(true)
            })?;
            if sleep.is_some() {
                watch.heartbeat = Some(WAIT);
            }
            watch.cycle(
                Instant::now(),
                grace,
                recovery,
                || {
                    light.send(()).unwrap();
                    Ok(())
                },
                sleep.as_mut().map(|run| run as Sleep<'_>),
            )
        });
        let mut trial = Self {
            peer,
            tap,
            lit,
            task,
        };
        for (i, line) in TRIAL.split_inclusive('\n').take(4).enumerate() {
            if i % 2 == 0 {
                trial.peer.write_all(line.as_bytes()).unwrap();
            } else {
                assert_eq!(trial.read(), line);
            }
        }
        trial
    }

    fn read(&self) -> String {
        let mut response = String::new();
        BufReader::new(&self.peer).read_line(&mut response).unwrap();
        response
    }

    fn finish(self, outcome: &str) {
        assert_eq!(
            self.read(),
            format!("{{\"v\":1,\"op\":\"{outcome}\",\"id\":1}}\n")
        );
        self.lit.recv_timeout(WAIT).unwrap();
        self.task.join().unwrap().unwrap();
    }
}

#[test]
fn grace_elapses_before_releasing_audio_and_second_tap_wakes() {
    let start = Instant::now();
    let mut trial = Trial::start(SHORT, WAIT);
    let mut lines = TRIAL.split_inclusive('\n').skip(4);
    trial
        .peer
        .write_all(lines.next().unwrap().as_bytes())
        .unwrap();
    assert_eq!(trial.read(), lines.next().unwrap());
    assert!(start.elapsed() >= SHORT);
    trial
        .peer
        .write_all(lines.next().unwrap().as_bytes())
        .unwrap();
    trial.tap.write_all(&[1]).unwrap();
    assert_eq!(trial.read(), lines.next().unwrap());
    trial.lit.recv_timeout(WAIT).unwrap();
    trial.task.join().unwrap().unwrap();
}

#[test]
fn accidental_tap_relights_during_a_fragmented_save_reply_but_cannot_bypass_it() {
    for (op, outcome) in [("quiet", "wake"), ("failed", "cancel")] {
        let mut trial = Trial::start(WAIT, WAIT);
        trial.peer.write_all(b"{\"v\":1,").unwrap();
        trial.tap.write_all(&[1]).unwrap();
        trial.lit.recv_timeout(WAIT).unwrap();
        writeln!(trial.peer, "\"op\":\"{op}\",\"id\":1}}").unwrap();
        assert_eq!(
            trial.read(),
            format!("{{\"v\":1,\"op\":\"{outcome}\",\"id\":1}}\n")
        );
        trial.task.join().unwrap().unwrap();
    }
}

#[test]
fn quiet_without_a_second_tap_relights_without_automatic_play() {
    let mut trial = Trial::start(Duration::ZERO, Duration::from_millis(200));
    trial
        .peer
        .write_all(b"{\"v\":1,\"op\":\"quiet\",\"id\":1}\n")
        .unwrap();
    assert!(trial.read().contains("prepare"));
    trial
        .peer
        .write_all(b"{\"v\":1,\"op\":\"prepared\",\"id\":1}\n")
        .unwrap();
    trial.finish("cancel");
}

#[test]
fn missing_save_busy_and_stale_tickets_never_deepen_or_resume() {
    for response in [
        "",
        "{",
        "{\"v\":1,\"op\":\"busy\",\"id\":1}\n",
        "{\"v\":1,\"op\":\"quiet\",\"id\":2}\n",
    ] {
        let mut trial = Trial::start(Duration::ZERO, SHORT);
        trial.peer.write_all(response.as_bytes()).unwrap();
        trial.finish("cancel");
    }
}

#[test]
fn live_standby_waits_for_input_then_rearms_for_another_cycle() {
    let (mut stream, mut peer) = UnixStream::pair().unwrap();
    let (mut input, mut tap) = UnixStream::pair().unwrap();
    peer.set_read_timeout(Some(WAIT)).unwrap();
    let (light, lit) = mpsc::channel();
    let (ready, rearmed) = mpsc::channel();
    let task = thread::spawn(move || {
        handshake(&mut stream, true)?;
        let mut watch = Watch::new(&mut stream, input.as_raw_fd(), || {
            input.read_exact(&mut [0])?;
            Ok(true)
        })?;
        watch.heartbeat = Some(SHORT);
        for grace in [Duration::ZERO, WAIT] {
            watch.wait_tap(|| Ok(()))?;
            watch.cycle(
                Instant::now(),
                grace,
                WAIT,
                || {
                    light.send(()).unwrap();
                    Ok(())
                },
                None,
            )?;
            watch.rearm()?;
            ready.send(()).unwrap();
        }
        io::Result::Ok(())
    });
    let mut reader = BufReader::new(peer.try_clone().unwrap());
    for (index, line) in include_str!("../../../tests/fixtures/power-live-v1.jsonl")
        .split_inclusive('\n')
        .enumerate()
    {
        if index == 10 {
            assert!(lit.try_recv().is_err());
        }
        if matches!(index, 4 | 10 | 14) {
            tap.write_all(&[1]).unwrap();
        }
        if index % 2 == 0 {
            peer.write_all(line.as_bytes()).unwrap();
            if index == 12 {
                rearmed.recv_timeout(WAIT).unwrap();
                tap.write_all(&[1]).unwrap();
            }
        } else {
            let mut actual = String::new();
            reader.read_line(&mut actual).unwrap();
            assert_eq!(actual, line);
            if matches!(index, 11 | 15) {
                lit.recv_timeout(WAIT).unwrap();
            }
        }
    }
    task.join().unwrap().unwrap();
}

#[test]
fn only_a_confirmed_suspend_resumes_without_a_second_tap() {
    for success in [true, false] {
        let (calls, call) = mpsc::channel();
        let mut trial = Trial::with_sleep(
            Duration::ZERO,
            WAIT,
            Some(move |_| {
                calls.send(()).unwrap();
                Ok(success)
            }),
        );
        trial
            .peer
            .write_all(b"{\"v\":1,\"op\":\"quiet\",\"id\":1}\n")
            .unwrap();
        assert!(trial.read().contains("prepare"));
        assert!(call.try_recv().is_err());
        trial
            .peer
            .write_all(b"{\"v\":1,\"op\":\"prepared\",\"id\":1}\n")
            .unwrap();
        trial.finish(if success { "wake" } else { "cancel" });
        assert_eq!(call.into_iter().count(), 1);
    }
}

#[test]
fn second_tap_or_untrusted_checkpoint_never_calls_suspend() {
    for (op, id, tap) in [
        ("failed", 1, false),
        ("prepared", 2, false),
        ("prepared", 1, true),
    ] {
        let mut trial =
            Trial::with_sleep(Duration::ZERO, WAIT, Some(|_| panic!("unexpected suspend")));
        trial
            .peer
            .write_all(b"{\"v\":1,\"op\":\"quiet\",\"id\":1}\n")
            .unwrap();
        assert!(trial.read().contains("prepare"));
        if tap {
            trial.tap.write_all(&[1]).unwrap();
        }
        writeln!(trial.peer, "{{\"v\":1,\"op\":\"{op}\",\"id\":{id}}}").unwrap();
        trial.finish(if tap { "wake" } else { "cancel" });
    }
}

#[test]
fn disconnect_aborts_instead_of_authorizing_wake() {
    let trial = Trial::start(WAIT, WAIT);
    drop(trial.peer);
    assert!(trial.task.join().unwrap().is_err());
}
