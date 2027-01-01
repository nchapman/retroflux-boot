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
        Self::with_sleep(grace, recovery, None::<fn(Instant) -> io::Result<Standby>>)
    }

    fn with_sleep(
        grace: Duration,
        recovery: Duration,
        mut sleep: Option<impl FnMut(Instant) -> io::Result<Standby> + Send + 'static>,
    ) -> Self {
        let (mut stream, peer) = UnixStream::pair().unwrap();
        let (mut input, tap) = UnixStream::pair().unwrap();
        let (light, lit) = mpsc::channel();
        peer.set_read_timeout(Some(WAIT)).unwrap();
        let task = thread::spawn(move || {
            handshake(&mut stream, false)?;
            let mut watch = Watch::new(&mut stream, input.as_raw_fd(), || {
                input.read_exact(&mut [0])?;
                Ok(Some(Press::Tap))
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
                None,
            )?;
            Ok(())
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
fn low_standby_is_interruptible_and_requires_a_fresh_confirmation_at_expiry() {
    let (mut stream, _peer) = UnixStream::pair().unwrap();
    let (mut input, mut tap) = UnixStream::pair().unwrap();
    let mut watch = Watch::new(&mut stream, input.as_raw_fd(), || {
        input.read_exact(&mut [0])?;
        Ok(Some(Press::Tap))
    })
    .unwrap();
    tap.write_all(&[1]).unwrap();
    assert_eq!(
        watch
            .countdown(Instant::now() + WAIT, |_, _| panic!("tap should wake"))
            .unwrap(),
        "wake"
    );
    let deadline = Instant::now() + SHORT;
    assert_eq!(watch.countdown(deadline, |_, _| Ok(true)).unwrap(), "close");
    assert!(Instant::now() >= deadline);
    assert_eq!(
        watch.countdown(Instant::now(), |_, _| Ok(false)).unwrap(),
        "cancel"
    );
}

#[test]
fn standalone_sleep_arms_the_boot_hint_only_until_wake_or_cancel() {
    use std::fs;
    let dir = std::env::temp_dir().join(format!("sleep-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let marker = dir.join("rg40xxv-resume-v1");
    let hint = format!("pause-v1:{}", "a".repeat(64));
    for (receipt, expected, result, fail_cleanup) in [
        (Some(hint.as_str()), "wake", true, false),
        (Some(hint.as_str()), "close", true, false),
        (Some(hint.as_str()), "cancel", false, false),
        (Some(hint.as_str()), "cancel", true, true),
        (Some("library"), "wake", true, false),
        (Some("library"), "close", true, false),
        (None, "cancel", false, false),
        (Some("../bad"), "cancel", false, false),
    ] {
        if receipt == Some("library") {
            fs::write(&marker, format!("{hint}\n")).unwrap();
        }
        let (mut stream, peer) = UnixStream::pair().unwrap();
        let (input, _key) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(WAIT)).unwrap();
        let mut watch = Watch::new(&mut stream, input.as_raw_fd(), || Ok(None)).unwrap();
        watch.heartbeat = Some(WAIT);
        let valid = receipt == Some(&hint) || receipt == Some("library");
        let quiet = serde_json::json!({"v":1,"op":"quiet","id":1,"sleep_resume":receipt});
        let frontend = thread::spawn(move || {
            let mut peer = &peer;
            let mut reader = BufReader::new(peer);
            let mut op = || {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                serde_json::from_str::<serde_json::Value>(&line).unwrap()
            };
            assert_eq!(
                op(),
                serde_json::json!({"v":1,"op":"doze","id":1,"disk":true})
            );
            writeln!(peer, "{quiet}").unwrap();
            if valid {
                assert_eq!(op()["op"], "prepare");
                writeln!(peer, "{{\"v\":1,\"op\":\"prepared\",\"id\":1}}").unwrap();
            }
            if expected == "close" {
                assert_eq!(op()["op"], "heartbeat");
                writeln!(peer, "{{\"v\":1,\"op\":\"listening\",\"id\":1}}").unwrap();
            }
            assert_eq!(op(), serde_json::json!({"v":1,"op":expected,"id":1}));
        });
        let mut called = false;
        let mut suspend = |_| {
            called = true;
            if receipt == Some("library") {
                assert!(!marker.exists());
            } else {
                assert_eq!(fs::read_to_string(&marker).unwrap(), format!("{hint}\n"));
            }
            if fail_cleanup {
                fs::write(dir.join("fail-sync"), "").unwrap();
            }
            if expected == "close" {
                return Ok(Standby::Countdown(|_, _| Ok(true)));
            }
            Ok(if result {
                Standby::Wake
            } else {
                Standby::Cancel
            })
        };
        let mut lit = false;
        // Backdate the tap rather than waiting out a production countdown.
        let elapsed = if expected == "close" {
            LOW_STANDBY
        } else {
            Duration::ZERO
        };
        let closing = watch
            .cycle(
                Instant::now() - elapsed,
                Duration::ZERO,
                WAIT + elapsed,
                || {
                    lit = true;
                    Ok(())
                },
                Some(&mut suspend),
                Some(SleepMarker::new(&dir, |dir| {
                    if dir.join("fail-sync").exists() {
                        fs::remove_file(dir.join("fail-sync"))?;
                        return Err(io::Error::other("sync failed"));
                    }
                    Ok(())
                })),
            )
            .unwrap();
        frontend.join().unwrap();
        assert_eq!(closing, expected == "close");
        assert_eq!(lit, !closing);
        assert_eq!(called, valid);
        assert_eq!(marker.exists(), closing && receipt != Some("library"));
        if marker.exists() {
            fs::remove_file(&marker).unwrap();
        }
    }
    fs::remove_dir_all(dir).unwrap();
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
            Ok(Some(Press::Tap))
        })?;
        watch.heartbeat = Some(SHORT);
        for grace in [Duration::ZERO, WAIT] {
            assert!(!watch.wait_awake(None)?);
            watch.cycle(
                Instant::now(),
                grace,
                WAIT,
                || {
                    light.send(()).unwrap();
                    Ok(())
                },
                None,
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
                Ok(if success {
                    Standby::Wake
                } else {
                    Standby::Cancel
                })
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

#[test]
fn standalone_hold_closes_only_while_awake_on_the_current_ticket() {
    let (mut stream, mut peer) = UnixStream::pair().unwrap();
    let (mut input, mut key) = UnixStream::pair().unwrap();
    peer.set_read_timeout(Some(WAIT)).unwrap();
    let mut watch = Watch::new(&mut stream, input.as_raw_fd(), || {
        let mut byte = [0];
        input.read_exact(&mut byte)?;
        Ok(Some(if byte[0] == 1 {
            Press::Tap
        } else {
            Press::Hold
        }))
    })
    .unwrap();
    watch.heartbeat = Some(WAIT);
    // Attended mode ignores a hold. A standalone tap still starts a doze.
    key.write_all(&[2, 1, 1]).unwrap();
    assert!(!watch.wait_awake(None).unwrap());
    assert!(!watch.wait_awake(Some(&mut || None)).unwrap());
    // A hold while prepared cannot close or wake. Only the tap wakes.
    key.write_all(&[2, 1]).unwrap();
    watch.wait_wake(|| Ok(())).unwrap();
    peer.write_all(b"{\"v\":1,\"op\":\"listening\",\"id\":2}\n")
        .unwrap();
    watch.rearm().unwrap();
    key.write_all(&[2]).unwrap();
    assert!(watch.wait_awake(Some(&mut || None)).unwrap());
    drop(stream);
    let mut sent = String::new();
    peer.read_to_string(&mut sent).unwrap();
    assert_eq!(sent, "{\"v\":1,\"op\":\"close\",\"id\":2}\n");
}

#[test]
fn silent_key_wakes_the_poll_loop_to_close_without_release() {
    let (mut stream, mut peer) = UnixStream::pair().unwrap();
    let (input, _key) = UnixStream::pair().unwrap();
    input.set_nonblocking(true).unwrap();
    let file = std::fs::File::from(std::os::fd::OwnedFd::from(input));
    let button = key::Button::default();
    button.start_hold(key::now().unwrap() - Duration::from_millis(1170));
    let mut watch = Watch::new(&mut stream, file.as_raw_fd(), || {
        button.read_with_clock(&file, key::now, || Ok(false))
    })
    .unwrap();
    watch.hold_timer = Some(&button);
    watch.heartbeat = Some(WAIT);
    peer.set_read_timeout(Some(WAIT)).unwrap();
    assert!(watch.wait_awake(Some(&mut || None)).unwrap());
    let mut sent = String::new();
    BufReader::new(&mut peer).read_line(&mut sent).unwrap();
    assert_eq!(sent, "{\"v\":1,\"op\":\"close\",\"id\":1}\n");
}

#[test]
fn hold_during_heartbeat_waits_for_matching_listening() {
    for id in [1, 2] {
        let (mut stream, mut peer) = UnixStream::pair().unwrap();
        let (mut input, mut key) = UnixStream::pair().unwrap();
        peer.set_read_timeout(Some(WAIT)).unwrap();
        let task = thread::spawn(move || {
            let mut watch = Watch::new(&mut stream, input.as_raw_fd(), || {
                input.read_exact(&mut [0])?;
                // Already accepted by the evdev reader. The acknowledgement
                // can arrive after the original input freshness window.
                Ok(Some(Press::Hold))
            })?;
            watch.heartbeat = Some(SHORT);
            watch.wait_awake(Some(&mut || None))
        });
        let mut line = String::new();
        BufReader::new(&peer).read_line(&mut line).unwrap();
        assert_eq!(line, "{\"v\":1,\"op\":\"heartbeat\",\"id\":1}\n");
        key.write_all(&[1]).unwrap();
        writeln!(peer, "{{\"v\":1,\"op\":\"listening\",\"id\":{id}}}").unwrap();
        line.clear();
        BufReader::new(&peer).read_line(&mut line).unwrap();
        let result = task.join().unwrap();
        if id == 1 {
            assert!(result.unwrap());
            assert_eq!(line, "{\"v\":1,\"op\":\"close\",\"id\":1}\n");
        } else {
            assert!(result.is_err());
            assert!(line.is_empty());
        }
    }
}

#[test]
fn confirmed_critical_battery_closes_only_after_two_acknowledged_warnings() {
    let (mut stream, peer) = UnixStream::pair().unwrap();
    let (input, _key) = UnixStream::pair().unwrap();
    peer.set_read_timeout(Some(WAIT)).unwrap();
    let task = thread::spawn(move || {
        let mut watch = Watch::new(&mut stream, input.as_raw_fd(), || Ok(None))?;
        watch.heartbeat = Some(SHORT);
        watch.id = 3;
        let mut samples = [Some(5), None, Some(5), Some(4), Some(4)].into_iter();
        watch.wait_awake(Some(&mut || {
            samples.next().unwrap().map(|percent| Low {
                percent,
                shutdown_pending: true,
            })
        }))
    });
    let mut reader = BufReader::new(peer);
    for percent in [Some(5), None, Some(5), Some(4)] {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let mut expected = serde_json::json!({"v":1,"op":"heartbeat","id":3});
        if let Some(percent) = percent {
            expected["low_battery"] = percent.into();
            expected["shutdown_pending"] = true.into();
        }
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&line).unwrap(),
            expected
        );
        reader
            .get_mut()
            .write_all(b"{\"v\":1,\"op\":\"listening\",\"id\":3}\n")
            .unwrap();
    }
    let mut end = String::new();
    reader.read_to_string(&mut end).unwrap();
    assert_eq!(end, "{\"v\":1,\"op\":\"close\",\"id\":3}\n");
    assert!(task.join().unwrap().unwrap());
}

#[test]
fn stale_warning_acknowledgement_aborts_instead_of_closing() {
    let (mut stream, mut peer) = UnixStream::pair().unwrap();
    let (input, _key) = UnixStream::pair().unwrap();
    peer.set_read_timeout(Some(WAIT)).unwrap();
    let mut watch = Watch::new(&mut stream, input.as_raw_fd(), || Ok(None)).unwrap();
    watch.heartbeat = Some(SHORT);
    let mut samples = [15, 5].into_iter();
    let mut read = || {
        let percent = samples.next().unwrap();
        Some(Low {
            percent,
            shutdown_pending: percent <= 5,
        })
    };
    let task = thread::spawn(move || {
        let mut reader = BufReader::new(&peer);
        for (percent, id) in [(15, 1), (5, 2)] {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let message: serde_json::Value = serde_json::from_str(&line).unwrap();
            assert_eq!(message["op"], "heartbeat");
            assert_eq!(message["low_battery"], percent);
            assert_eq!(message.get("shutdown_pending").is_some(), percent == 5);
            writeln!(&peer, "{{\"v\":1,\"op\":\"listening\",\"id\":{id}}}").unwrap();
        }
        let mut tail = String::new();
        peer.read_to_string(&mut tail).unwrap();
        assert!(tail.is_empty());
    });
    let result = watch.wait_awake(Some(&mut read));
    assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidData);
    drop(stream);
    task.join().unwrap();
}

#[test]
fn lost_power_device_is_not_a_normal_ui_disconnect() {
    let (mut stream, _peer) = UnixStream::pair().unwrap();
    let (input, key) = UnixStream::pair().unwrap();
    let mut watch = Watch::new(&mut stream, input.as_raw_fd(), || Ok(None)).unwrap();
    watch.heartbeat = Some(WAIT);
    drop(key);
    assert_eq!(
        watch.wait_awake(Some(&mut || None)).unwrap_err().kind(),
        ErrorKind::Other
    );
}

#[test]
fn failed_handshake_does_not_authorize_standalone_shutdown() {
    let (mut stream, mut peer) = UnixStream::pair().unwrap();
    let ready = AtomicBool::new(false);
    let frontend = thread::spawn(move || {
        peer.set_read_timeout(Some(WAIT)).unwrap();
        peer.write_all(b"{\"v\":1,\"op\":\"hello\"}\n").unwrap();
        let mut line = String::new();
        BufReader::new(&peer).read_line(&mut line).unwrap();
        assert_eq!(line, "{\"v\":1,\"op\":\"watch-live\"}\n");
        peer.write_all(b"{\"v\":1,\"op\":\"listening\",\"id\":2}\n")
            .unwrap();
    });
    let error = serve(&mut stream, true, Some(&ready), Some(|| true)).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::InvalidData);
    frontend.join().unwrap();
    assert!(!ready.load(Ordering::Acquire));
}
