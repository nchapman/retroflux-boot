//! One Linux frontend, with a hard deadline for disposable trial data only.

use std::{
    env, io,
    os::unix::process::{CommandExt, ExitStatusExt},
    process::{Child, Command, ExitCode},
    ptr,
};

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let (probe, seconds) = match args.as_slice() {
        [mode] if mode == "probe" => (true, 30),
        [mode] if mode == "library" => (false, 90),
        _ => {
            eprintln!("usage: retroflux-device-session probe|library");
            return ExitCode::from(2);
        }
    };
    match supervise(probe, seconds) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("session: supervision failed: {error}");
            ExitCode::from(125)
        }
    }
}

fn supervise(probe: bool, seconds: u32) -> io::Result<u8> {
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
    let mut child = match launch(probe, signals) {
        Ok(child) => child,
        Err(error) => {
            eprintln!("session: cannot launch frontend: {error}");
            return Ok(126);
        }
    };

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

fn launch(probe: bool, signals: libc::sigset_t) -> io::Result<Child> {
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
