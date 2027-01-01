use std::{
    env, fs,
    io::{self, BufRead, BufReader, Read},
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        net::UnixStream,
        process::ExitStatusExt,
    },
    path::PathBuf,
    process::{Command, Stdio},
    time::Duration,
};

struct Trial(PathBuf);

impl Trial {
    fn new(name: &str) -> Self {
        let path = env::temp_dir().join(format!("session-{}-{name}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path)
    }

    fn install(&self, script: &str) {
        let path = self.0.join("retroflux-handheld");
        fs::write(&path, script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }

    fn session(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_retroflux-device-session"));
        command
            .current_dir(&self.0)
            .env_clear()
            .env("PATH", "/nonexistent")
            .env("TEST", "inherited");
        command
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn fixed_modes_and_child_status() {
    let trial = Trial::new("modes");
    trial.install("#!/bin/sh\necho \"$TEST $# $*\"\nexit \"${STATUS:-0}\"\n");
    for args in [&[][..], &["other"], &["library", "--probe"]] {
        let output = trial.session().args(args).output().unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
    }
    let output = trial.session().arg("probe").output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"inherited 2 --device --probe\n");
    assert!(output.stderr.is_empty());

    let output = trial
        .session()
        .arg("library")
        .env("STATUS", "126")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(126));
    assert_eq!(output.stdout, b"inherited 1 --device\n");
    assert!(String::from_utf8_lossy(&output.stderr).contains("frontend failed"));
}

#[test]
fn unverified_or_probe_launches_cannot_inherit_device_labels() {
    let trial = Trial::new("identity");
    trial.install(
        r#"#!/bin/sh
test -z "${RETROFLUX_POWER_FD+x}" && test -z "${RETROFLUX_SESSION_MODEL+x}" && test -z "${RETROFLUX_SESSION_FIRMWARE+x}"
"#,
    );
    for mode in ["probe", "library"] {
        if mode == "library" && cfg!(target_arch = "aarch64") {
            continue;
        }
        let output = trial
            .session()
            .arg(mode)
            .env("RETROFLUX_POWER_FD", "1")
            .env("RETROFLUX_SESSION_MODEL", "stale")
            .env("RETROFLUX_SESSION_FIRMWARE", "stale")
            .output()
            .unwrap();
        assert!(output.status.success(), "{mode}: {output:?}");
    }
}

#[test]
fn power_requires_a_verified_playback_mode_before_launch() {
    let trial = Trial::new("power");
    trial.install("#!/bin/sh\necho launched\n");
    for (mode, grant, power) in [
        ("probe", "1", "tap:1"),
        ("library", "0", "tap:1"),
        ("listen", "1", "tap:1"),
        ("probe", "1", "suspend"),
        ("library", "1", "suspend"),
        ("listen", "1", "suspend"),
    ] {
        let output = trial
            .session()
            .arg(mode)
            .env("RETROFLUX_TRIAL_VOLUME", grant)
            .env("RETROFLUX_TRIAL_POWER", power)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(125));
        assert!(output.stdout.is_empty());
    }
}

#[test]
fn private_session_stream_survives_exec_and_is_not_a_standard_stream() {
    let trial = Trial::new("battery");
    trial.install(
        r#"#!/usr/bin/env python3
import json, os, socket
fd = int(os.environ["RETROFLUX_SESSION_FD"])
assert fd > 2
with socket.socket(fileno=fd) as peer:
    peer.settimeout(3)
    peer.sendall(b'{"v":1,"get":"battery"}\n')
    line = peer.makefile('rb').readline(256)
    assert line.endswith(b'\n')
    snapshot = json.loads(line)
    assert snapshot["v"] == 1 and "battery" in snapshot
print("done")
"#,
    );
    for mode in ["probe", "library"] {
        let output = trial
            .session()
            .env("PATH", env::var_os("PATH").unwrap())
            .env("RETROFLUX_SESSION_FD", "1")
            .arg(mode)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"done\n");
    }
}

#[cfg(not(target_arch = "aarch64"))]
#[test]
fn a_required_gain_lease_must_exist_before_launch() {
    let trial = Trial::new("gain");
    trial.install("#!/bin/sh\necho launched\n");
    let output = trial
        .session()
        .arg("library")
        .env("RETROFLUX_TRIAL_VOLUME", "1")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(125));
    assert!(output.stdout.is_empty());
    // A listening session must acquire the lease even without an env grant.
    for grant in [None, Some("1")] {
        let mut command = trial.session();
        if let Some(value) = grant {
            command.env("RETROFLUX_TRIAL_VOLUME", value);
        }
        let listen = command.arg("listen").output().unwrap();
        assert_eq!(listen.status.code(), Some(125));
        assert!(listen.stdout.is_empty());
    }
    let probe = trial
        .session()
        .arg("probe")
        .env("RETROFLUX_TRIAL_VOLUME", "1")
        .output()
        .unwrap();
    assert!(probe.status.success());
}

#[test]
fn launch_failure_never_falls_back_to_shell() {
    let trial = Trial::new("launch");
    for script in [None, Some("echo unexpected; exit 0\n")] {
        if let Some(script) = script {
            trial.install(script);
        }
        let output = trial.session().arg("probe").output().unwrap();
        assert_eq!(output.status.code(), Some(126));
        assert!(String::from_utf8_lossy(&output.stderr).contains("cannot launch"));
    }
}

#[test]
fn frontend_can_receive_signals() {
    let trial = Trial::new("death");
    trial.install("#!/bin/sh\nkill -TERM $$\nexit 0\n");
    let output = trial.session().arg("library").output().unwrap();
    assert_eq!(output.status.code(), Some(143));
    assert!(String::from_utf8_lossy(&output.stderr).contains("frontend failed"));
}

#[test]
fn interruption_deadline_and_supervisor_death() {
    // Adopt the frontend if its supervisor dies so we can verify and reap it.
    // SAFETY: this test binary has no unrelated descendants; scalar arguments.
    let result = unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) };
    assert_eq!(result, 0);
    let trial = Trial::new("signals");
    trial.install("#!/bin/sh\ntrap '' TERM INT HUP\necho $$\nread -r line\n");
    for (signal, mode, code, diagnostic) in [
        (libc::SIGALRM, "probe", 124, "timed out after 30s"),
        (libc::SIGALRM, "library", 124, "timed out after 90s"),
        (libc::SIGTERM, "probe", 143, "interrupted"),
        (libc::SIGINT, "probe", 130, "interrupted"),
        (libc::SIGHUP, "probe", 129, "interrupted"),
        (libc::SIGKILL, "library", 0, ""),
    ] {
        // Hold stdin open; wait for the trap before injecting a real signal
        // (including the alarm event, without sleeping for the whole trial).
        let (reader, writer) = UnixStream::pair().unwrap();
        reader
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let session = trial
            .session()
            .arg(mode)
            .stdin(Stdio::piped())
            .stdout(std::os::fd::OwnedFd::from(writer))
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut reader = BufReader::new(reader);
        let mut pid = String::new();
        reader.read_line(&mut pid).unwrap();
        let frontend = pid.trim().parse::<i32>().unwrap();
        // SAFETY: the session is our unreaped child; PID cannot be reused.
        assert_eq!(unsafe { libc::kill(session.id() as i32, signal) }, 0);
        // Both writers must close before we release the frontend's stdin.
        assert_eq!(reader.read(&mut [0]).unwrap(), 0);
        let output = session.wait_with_output().unwrap();
        let mut status = 0;
        // SAFETY: wait only for the scripted child; status is writable.
        let waited = unsafe { libc::waitpid(frontend, &mut status, 0) };
        if signal == libc::SIGKILL {
            assert_eq!(output.status.signal(), Some(signal));
            assert_eq!(waited, frontend);
            assert!(libc::WIFSIGNALED(status));
            assert_eq!(libc::WTERMSIG(status), libc::SIGKILL);
        } else {
            assert_eq!(waited, -1);
            assert_eq!(
                io::Error::last_os_error().raw_os_error(),
                Some(libc::ECHILD)
            );
            assert_eq!(output.status.code(), Some(code));
            assert!(String::from_utf8_lossy(&output.stderr).contains(diagnostic));
        }
    }
}

#[test]
fn standalone_requires_listen_and_explicit_suspend_before_launch() {
    let trial = Trial::new("standalone");
    trial.install("#!/bin/sh\necho launched\n");
    for (mode, power) in [
        ("probe", None),
        ("library", None),
        ("listen", None),
        ("listen", Some("live")),
        ("library", Some("suspend")),
    ] {
        let mut command = trial.session();
        command.arg(mode).env("RETROFLUX_STANDALONE", "1");
        if let Some(value) = power {
            command.env("RETROFLUX_TRIAL_POWER", value);
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(125));
        assert!(output.stdout.is_empty());
    }
}
