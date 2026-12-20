use std::{ffi::OsString, io::BufRead, time::Duration};

pub const USAGE: &str = "Usage: shui [--fullscreen] [--headless] COMMAND
  message TEXT [--subtext TEXT] [--timeout S] [--confirm LABEL] [--cancel LABEL]
  progress TEXT [--subtext TEXT] -- CMD [ARG...]
  list --title TEXT [--confirm LABEL] [--cancel LABEL]  (stdin: value=label per line)

Z/A selects (0), X/B cancels (2), Esc/Menu exits (3). Timeout: 124.
Headless waits for timers or commands; prompts without a timeout cancel.";

#[derive(Debug, Default)]
pub struct Buttons {
    pub confirm: Option<String>,
    pub cancel: Option<String>,
}

#[derive(Debug)]
pub enum Command {
    Message {
        subtext: Option<String>,
        buttons: Buttons,
        timeout: Option<Duration>,
    },
    Progress {
        subtext: String,
        argv: Vec<OsString>,
    },
    List(Buttons),
}

#[derive(Debug)]
pub struct Cli {
    pub fullscreen: bool,
    pub headless: bool,
    pub title: String,
    pub command: Command,
}

pub fn parse(args: Vec<OsString>) -> Result<Cli, String> {
    // Only shui's own arguments need to be UTF-8. Never interpret child options.
    let mut args = args.splitn(2, |arg| arg == "--");
    let mut options = args.next().unwrap().iter();
    let child = args.next();
    let mut headless = false;
    let mut fullscreen = false;
    let mut name = None;
    let mut title = None;
    let mut subtext = None;
    let mut timeout = None;
    let mut buttons = Buttons::default();
    while let Some(arg) = options.next() {
        let arg = arg.to_str().ok_or("expected UTF-8 option")?;
        let mut value = || {
            options
                .next()
                .and_then(|v| v.to_str())
                .filter(|v| !v.starts_with("--") && !v.is_empty())
                .map(str::to_owned)
                .ok_or_else(|| format!("missing value for {arg}"))
        };
        match (name, arg) {
            (_, "--headless") => headless = true,
            (_, "--fullscreen") => fullscreen = true,
            (None, "message" | "progress" | "list") => name = Some(arg),
            (Some("list"), "--title") if title.is_none() => title = Some(value()?),
            (Some("message" | "progress"), "--subtext") => subtext = Some(value()?),
            (Some("message" | "list"), "--confirm") => buttons.confirm = Some(value()?),
            (Some("message" | "list"), "--cancel") => buttons.cancel = Some(value()?),
            (Some("message"), "--timeout") => {
                timeout = Some(Duration::from_secs(
                    value()?.parse().map_err(|_| "expected whole seconds")?,
                ));
            }
            (Some("message" | "progress"), text)
                if title.is_none() && !text.starts_with('-') && !text.is_empty() =>
            {
                title = Some(text.to_owned())
            }
            _ => return Err(format!("unexpected argument: {arg}")),
        }
    }
    if name != Some("progress") && child.is_some() {
        return Err("only progress takes a command".into());
    }
    let command = match name {
        Some("message") => {
            if buttons.confirm.is_none() && buttons.cancel.is_none() {
                timeout.get_or_insert(Duration::from_secs(2));
            }
            Command::Message {
                subtext,
                buttons,
                timeout,
            }
        }
        Some("progress") => {
            let argv = child
                .filter(|args| args.first().is_some_and(|s| !s.is_empty()))
                .ok_or("expected -- CMD")?;
            Command::Progress {
                subtext: subtext.unwrap_or_else(|| "Do not power off".into()),
                argv: argv.to_vec(),
            }
        }
        Some("list") => {
            buttons.confirm.get_or_insert_with(|| "Select".into());
            buttons.cancel.get_or_insert_with(|| "Cancel".into());
            Command::List(buttons)
        }
        _ => return Err("expected a command".into()),
    };
    let title = match title {
        Some(title) => title,
        None if headless && name != Some("list") => String::new(),
        None => return Err("missing title".into()),
    };
    Ok(Cli {
        fullscreen,
        headless,
        title,
        command,
    })
}

#[derive(Debug)]
pub struct Item {
    pub value: String,
    pub label: String,
}

pub fn items(input: impl BufRead) -> Result<Vec<Item>, String> {
    let mut items = vec![];
    for (i, line) in input.lines().enumerate() {
        let line = line.map_err(|e| e.to_string())?;
        let (value, label) = line
            .split_once('=')
            .filter(|(v, l)| !v.is_empty() && !l.is_empty())
            .ok_or_else(|| format!("line {}: expected value=label", i + 1))?;
        items.push(Item {
            value: value.into(),
            label: label.into(),
        });
    }
    if items.is_empty() {
        return Err("empty list".into());
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cli(args: &str) -> Result<Cli, String> {
        parse(args.split_whitespace().map(OsString::from).collect())
    }

    #[test]
    fn timeout_defaults_only_for_status_messages() {
        for (args, secs) in [
            ("message Ready", Some(2)),
            ("message Ready --confirm OK", None),
            ("message Stop --cancel Back --timeout 5", Some(5)),
        ] {
            let Command::Message { timeout, .. } = cli(args).unwrap().command else {
                panic!()
            };
            assert_eq!(timeout, secs.map(Duration::from_secs));
        }
    }

    #[test]
    fn progress_preserves_child_options() {
        let cli = cli("--fullscreen progress Update --subtext Wait -- tool --headless --").unwrap();
        assert!(cli.fullscreen && !cli.headless);
        let Command::Progress { subtext, argv } = cli.command else {
            panic!()
        };
        assert_eq!(subtext, "Wait");
        assert_eq!(argv, ["tool", "--headless", "--"]);
    }

    #[test]
    fn rejects_bad_commands_and_items() {
        for args in [
            "",
            "message",
            "message hi --timeout -1",
            "message hi --cancel",
            "progress hi --",
            "list --title Menu --timeout 1",
            "list",
        ] {
            assert!(cli(args).is_err(), "{args}");
        }
        for input in ["", "a", "=a", "a="] {
            assert!(items(input.as_bytes()).is_err());
        }
        let rows = items("a=b=c\r\n".as_bytes()).unwrap();
        assert_eq!(rows[0].value, "a");
        assert_eq!(rows[0].label, "b=c");
    }
}
