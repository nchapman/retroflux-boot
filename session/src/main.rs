//! One Linux frontend, with a hard deadline for disposable trial data only.

mod battery;
mod panel;
mod power;
mod protocol;
mod volume;

use std::{
    env, io,
    os::fd::{AsRawFd, RawFd},
    os::unix::net::UnixStream,
    os::unix::process::{CommandExt, ExitStatusExt},
    process::{Child, Command, ExitCode},
    ptr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

fn policy(mode: &str, grant: bool) -> Option<(bool, Option<volume::Playback>, u32)> {
    match mode {
        "probe" => Some((true, None, 30)),
        "library" => Some((false, grant.then_some(volume::Playback::Muted), 90)),
        "listen" => Some((false, Some(volume::Playback::Speaker), 90)),
        _ => None,
    }
}

#[test]
fn only_listen_can_enable_speaker_playback_and_it_always_requires_a_lease() {
    use volume::Playback::{Muted, Speaker};
    for grant in [false, true] {
        assert!(matches!(
            policy("listen", grant),
            Some((false, Some(Speaker), 90))
        ));
        assert!(matches!(policy("probe", grant), Some((true, None, 30))));
    }
    assert!(matches!(
        policy("library", true),
        Some((false, Some(Muted), 90))
    ));
    assert!(matches!(policy("library", false), Some((false, None, 90))));
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let mode = match args.as_slice() {
        [mode] => mode.to_str().unwrap_or_default(),
        _ => "",
    };
    if mode == "restore-panel" {
        return match panel::restore() {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("session: cannot restore brightness: {error}");
                ExitCode::FAILURE
            }
        };
    }
    let grant = env::var("RETROFLUX_TRIAL_VOLUME").as_deref() == Ok("1");
    let Some((probe, playback, seconds)) = policy(mode, grant) else {
        eprintln!("usage: retroflux-device-session probe|library|listen|restore-panel");
        return ExitCode::from(2);
    };
    match supervise(probe, playback, seconds) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("session: supervision failed: {error}");
            ExitCode::from(125)
        }
    }
}

fn verify_trial_device() -> io::Result<(&'static str, &'static str)> {
    let release = std::fs::read_to_string("/etc/baseos-release")?;
    if !cfg!(target_arch = "aarch64")
        || ![
            "BASEOS=1",
            "BASEOS_VERSION=1.7.2",
            "BASEOS_TARGET=rg40xxv",
            "BASEOS_PANEL_ROTATION_CCW=0",
        ]
        .iter()
        .all(|expected| release.lines().any(|line| line == *expected))
    {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(("Anbernic RG40XX V", "BaseOS 1.7.2"))
}

fn supervise(probe: bool, playback: Option<volume::Playback>, seconds: u32) -> io::Result<u8> {
    // Leave the opt-in in the inherited environment for Handheld. A clean
    // child exit alone cannot authorize shutdown if live Power never started.
    let standalone = (env::var("RETROFLUX_STANDALONE").as_deref() == Ok("1"))
        .then(|| Arc::new(AtomicBool::new(false)));
    if standalone.is_some()
        && (!matches!(playback, Some(volume::Playback::Speaker))
            || env::var("RETROFLUX_TRIAL_POWER").as_deref() != Ok("suspend"))
    {
        return Err(io::Error::other("standalone requires listen and suspend"));
    }
    // Block before fork so even an immediate exit stays pending for sigwait.
    // SAFETY: this single-threaded binary owns its signal dispositions for
    // its entire lifetime. The set is initialized before use and not retained.
    let signals = unsafe {
        let mut set = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for signal in [
            libc::SIGCHLD,
            libc::SIGALRM,
            libc::SIGTERM,
            libc::SIGINT,
            libc::SIGHUP,
        ] {
            libc::sigaddset(&mut set, signal);
            // In particular, don't inherit SIG_IGN and auto-reap our child.
            if libc::signal(signal, libc::SIG_DFL) == libc::SIG_ERR {
                return Err(io::Error::last_os_error());
            }
        }
        if libc::sigprocmask(libc::SIG_BLOCK, &set, ptr::null_mut()) == -1 {
            return Err(io::Error::last_os_error());
        }
        libc::alarm(seconds);
        set
    };
    let (server, client) = UnixStream::pair()?;
    let fd = client.as_raw_fd();
    let mut panel = !probe && env::var("RETROFLUX_TRIAL_PANEL").as_deref() == Ok("1");
    let identity = if probe {
        None
    } else {
        verify_trial_device().ok()
    };
    let power = if let Some(value) = env::var_os("RETROFLUX_TRIAL_POWER") {
        let trial = power::Trial::parse(&value)?;
        let permitted = match playback {
            Some(volume::Playback::Muted) => true,
            Some(volume::Playback::Speaker) => trial.live(),
            None => false,
        };
        if identity.is_none() || !permitted {
            return Err(io::Error::other(
                "power trial requires a verified playback mode",
            ));
        }
        if trial.physical() {
            if !panel {
                return Err(io::Error::other("button trial requires the panel lease"));
            }
            // Only the standalone card shares the LCD lease with Power.
            panel = standalone.is_some();
        }
        let (server, client) = UnixStream::pair()?;
        Some((trial, server, client))
    } else {
        None
    };
    let power_fd = power.as_ref().map(|(_, _, client)| client.as_raw_fd());
    // SAFETY: still single-threaded; no environment references are live.
    // Our pre_exec calls execv directly, before Command applies any env edits.
    unsafe {
        env::set_var("RETROFLUX_SESSION_FD", fd.to_string());
        env::remove_var("RETROFLUX_TRIAL_POWER");
        if let Some(fd) = power_fd {
            env::set_var("RETROFLUX_POWER_FD", fd.to_string());
        } else {
            env::remove_var("RETROFLUX_POWER_FD");
        }
        env::remove_var("RETROFLUX_TRIAL_PANEL");
        env::remove_var("RETROFLUX_TRIAL_VOLUME");
        if let Some((model, firmware)) = identity {
            env::set_var("RETROFLUX_SESSION_MODEL", model);
            env::set_var("RETROFLUX_SESSION_FIRMWARE", firmware);
        } else {
            env::remove_var("RETROFLUX_SESSION_MODEL");
            env::remove_var("RETROFLUX_SESSION_FIRMWARE");
        }
        if panel {
            env::set_var(
                "RETROFLUX_SESSION_BRIGHTNESS",
                if standalone.is_some() { "live" } else { "1" },
            );
        } else {
            env::remove_var("RETROFLUX_SESSION_BRIGHTNESS");
        }
        let volume = "RETROFLUX_SESSION_SPEAKER_VOLUME";
        match playback {
            Some(volume::Playback::Speaker) => env::set_var(volume, "live"),
            Some(volume::Playback::Muted) => env::set_var(volume, "1"),
            None => env::remove_var(volume),
        }
    }
    // The library's private PCM omits its gain hook. Never launch in that
    // mode without the replacement lock, even if the optional worker fails.
    let lease = if let Some(playback) = playback {
        Some(
            volume::baseos(playback)
                .ok_or_else(|| io::Error::other("cannot lease speaker gain"))?,
        )
    } else {
        None
    };
    let mut child = match launch(probe, signals, fd, power_fd) {
        Ok(child) => child,
        Err(error) => {
            eprintln!("session: cannot launch frontend: {error}");
            return Ok(126);
        }
    };

    drop(client);
    if let Some((trial, server, client)) = power {
        drop(client);
        let ready = standalone.clone();
        let mut audio = lease.as_ref().map(|lease| lease.controller(child.id()));
        if let Err(error) = std::thread::Builder::new()
            .name("trial-power".into())
            .spawn(move || {
                trial.serve(server, ready.as_deref(), || {
                    audio.as_mut().is_some_and(|read| read(None).is_some())
                })
            })
        {
            eprintln!("session: power trial unavailable: {error}");
        }
    }
    let speaker = lease.as_ref().map(|lease| lease.controller(child.id()));
    // Spawn after fork with the supervision signals still blocked. This
    // optional worker never owns the child deadline. The launcher restores
    // the panel independently after the entire supervisor has exited.
    if let Err(error) = std::thread::Builder::new()
        .name("device-status".into())
        .spawn(move || {
            let display = if panel { panel::baseos() } else { None };
            protocol::serve(server, battery::baseos, display, speaker);
        })
    {
        eprintln!("session: status unavailable: {error}");
    }

    loop {
        let mut signal = 0;
        // SAFETY: signals is the blocked set above; signal is writable.
        let error = unsafe { libc::sigwait(&signals, &mut signal) };
        if error != 0 {
            terminate(&mut child)?;
            return Err(io::Error::from_raw_os_error(error));
        }
        if signal != libc::SIGCHLD {
            terminate(&mut child)?;
            if signal == libc::SIGALRM {
                eprintln!("session: frontend timed out after {seconds}s");
                return Ok(124);
            }
            eprintln!("session: interrupted by signal {signal}");
            return Ok(128 + signal as u8);
        }
        // A stop or continue also raises SIGCHLD; keep the original alarm.
        if let Some(status) = child.try_wait()? {
            if status.success() && standalone.is_some_and(|ready| !ready.load(Ordering::Acquire)) {
                return Err(io::Error::other("standalone Power unavailable"));
            }
            if !status.success() {
                eprintln!("session: frontend failed: {status}");
            }
            return Ok(status
                .code()
                .unwrap_or_else(|| 128 + status.signal().unwrap()) as u8);
        }
    }
}

fn terminate(child: &mut Child) -> io::Result<()> {
    child.kill()?;
    child.wait()?;
    Ok(())
}

fn launch(
    probe: bool,
    signals: libc::sigset_t,
    fd: RawFd,
    power_fd: Option<RawFd>,
) -> io::Result<Child> {
    let parent = std::process::id();
    let path = c"./retroflux-handheld";
    let mut command = Command::new(path.to_str().unwrap());
    // SAFETY: no allocation, locks or unwinding after fork. Linux prctl uses
    // scalar arguments; the signal set is copied and argv is null-terminated
    // with static C strings. On failure spawn reports errno and reaps.
    unsafe {
        command.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            // Parent death before prctl doesn't generate a signal.
            if libc::getppid() as u32 != parent {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            if libc::sigprocmask(libc::SIG_UNBLOCK, &signals, ptr::null_mut()) == -1 {
                return Err(io::Error::last_os_error());
            }
            // Only client endpoints cross exec; the parent still
            // owns them until spawn returns. F_SETFD takes an integer.
            for client in [Some(fd), power_fd].into_iter().flatten() {
                if libc::fcntl(client, libc::F_SETFD, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
            }
            // Command normally uses execvp, which can run malformed files
            // through /bin/sh. Use execv directly with the launcher's env.
            let argv = [
                path.as_ptr(),
                c"--device".as_ptr(),
                if probe {
                    c"--probe".as_ptr()
                } else {
                    ptr::null()
                },
                ptr::null(),
            ];
            libc::execv(argv[0], argv.as_ptr());
            Err(io::Error::last_os_error())
        });
    }
    command.spawn()
}
