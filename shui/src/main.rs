mod cli;
mod input;
mod screen;
mod screens;

use std::{
    env,
    ffi::OsString,
    io,
    process::{Child, Command, ExitCode, ExitStatus},
    thread,
    time::{Duration, Instant},
};

use cli::{Buttons, Cli, Item};
use input::Input;
use retroflux_ui::ListState;
use screen::Screen;
use screens::Action;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const TICK: Duration = Duration::from_millis(16);

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if args.first().is_some_and(|s| s == "--help" || s == "-h") {
        println!("{}", cli::USAGE);
        return ExitCode::SUCCESS;
    }
    let cli = match cli::parse(args) {
        Ok(cli) => cli,
        Err(error) => {
            eprintln!("shui: {error}\n{}", cli::USAGE);
            return ExitCode::FAILURE;
        }
    };
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("shui: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> Result<u8> {
    let (buttons, timeout, subtext, items) = match &cli.command {
        cli::Command::Progress { subtext, argv } => {
            return progress(argv, |child| animate(&cli, subtext, child));
        }
        cli::Command::Message {
            subtext,
            buttons,
            timeout,
        } => (buttons, *timeout, subtext.as_deref(), vec![]),
        cli::Command::List(buttons) => (buttons, None, None, cli::items(io::stdin().lock())?),
    };
    let action = if cli.headless {
        if let Some(timeout) = timeout {
            thread::sleep(timeout);
            Action::Timeout
        } else {
            Action::Cancel
        }
    } else {
        prompt(&cli, buttons, timeout, subtext, &items)?
    };
    finish(action, &items, io::stdout().lock())
}

fn finish(action: Action, items: &[Item], mut output: impl io::Write) -> Result<u8> {
    Ok(match action {
        Action::Select(index) => {
            writeln!(output, "{}", items[index].value)?;
            0
        }
        Action::Confirm => 0,
        Action::Cancel => 2,
        Action::Menu => 3,
        Action::Timeout => 124,
    })
}

fn prompt(
    cli: &Cli,
    buttons: &Buttons,
    timeout: Option<Duration>,
    subtext: Option<&str>,
    items: &[Item],
) -> Result<Action> {
    let mut screen = Screen::new(
        cli.fullscreen,
        timeout.is_none() || buttons.confirm.is_some() || buttons.cancel.is_some(),
    )?;
    let mut state = ListState::default();
    let start = Instant::now();
    loop {
        let frame = if items.is_empty() {
            screen.draw(screens::message(&cli.title, subtext, buttons))?
        } else {
            screen.draw(screens::choices(&cli.title, buttons, items, &mut state))?
        };
        loop {
            if timeout.is_some_and(|limit| start.elapsed() >= limit) {
                return Ok(Action::Timeout);
            }
            match screen.poll() {
                Some(Input::Menu) => return Ok(Action::Menu),
                Some(Input::Cancel) if buttons.cancel.is_some() => return Ok(Action::Cancel),
                Some(Input::Confirm) => {
                    if let Some(action) = frame.confirm() {
                        return Ok(*action);
                    }
                }
                Some(Input::Redraw) => break,
                Some(Input::Move(direction)) if state.navigate_wrapping(direction) => break,
                Some(_) => (),
                None => thread::sleep(TICK),
            }
        }
    }
}

fn progress(argv: &[OsString], display: impl FnOnce(&mut Child) -> Result<()>) -> Result<u8> {
    // Spawn once, inheriting all three streams. The display is best effort:
    // neither a failed swap nor closing the window may interrupt an update.
    let mut child = match Command::new(&argv[0]).args(&argv[1..]).spawn() {
        Ok(child) => child,
        Err(error) => {
            eprintln!("shui: {:?}: {error}", argv[0]);
            return Ok(if error.kind() == io::ErrorKind::NotFound {
                127
            } else {
                126
            });
        }
    };
    if let Err(error) = display(&mut child) {
        eprintln!("shui: continuing without progress display: {error}");
    }
    Ok(child_status(child.wait()?))
}

fn animate(cli: &Cli, subtext: &str, child: &mut Child) -> Result<()> {
    if cli.headless {
        return Ok(());
    }
    // SDL's GL attribute setters and glow's loader can panic on unsupported drivers.
    let mut screen = std::panic::catch_unwind(|| Screen::new(cli.fullscreen, false))
        .map_err(|_| "GLES setup failed")??;
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if screen.poll() == Some(Input::Menu) {
            break;
        }
        screen.draw(screens::progress(&cli.title, subtext, start.elapsed()))?;
        thread::sleep(TICK);
    }
    Ok(())
}

fn child_status(status: ExitStatus) -> u8 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return (128 + signal) as u8;
        }
    }
    status.code().unwrap_or(1) as u8
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    #[test]
    fn only_a_selection_writes_to_stdout() {
        let items = cli::items("app=Retroflux\nstock=Stock".as_bytes()).unwrap();
        let mut output = Vec::new();
        for (action, code) in [
            (Action::Confirm, 0),
            (Action::Cancel, 2),
            (Action::Menu, 3),
            (Action::Timeout, 124),
        ] {
            assert_eq!(finish(action, &items, &mut output).unwrap(), code);
        }
        assert!(output.is_empty());
        assert_eq!(finish(Action::Select(1), &items, &mut output).unwrap(), 0);
        assert_eq!(output, b"stock\n");
    }

    #[test]
    fn display_failure_does_not_replace_child_status() {
        for (command, status) in [("true", 0), ("false", 1)] {
            let result = progress(&[command.into()], |_| Err("no video device".into()));
            assert_eq!(result.unwrap(), status);
        }
    }

    #[test]
    fn child_exit_and_signal_follow_shell_conventions() {
        assert_eq!(child_status(ExitStatus::from_raw(3 << 8)), 3);
        assert_eq!(child_status(ExitStatus::from_raw(15)), 143);
    }
}
