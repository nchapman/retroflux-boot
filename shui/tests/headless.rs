use std::{
    io::Write,
    process::{Command, Stdio},
};

const SHUI: &str = env!("CARGO_BIN_EXE_shui");

fn headless() -> Command {
    let mut command = Command::new(SHUI);
    command.arg("--headless");
    command
}

#[test]
fn timed_message_exits_124() {
    let start = std::time::Instant::now();
    let output = headless()
        .args(["message", "Ready", "--timeout", "1"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(124));
    assert!(start.elapsed().as_secs() >= 1);
    assert!(output.stdout.is_empty());
}

#[test]
fn list_reads_stdin_but_never_selects_without_input() {
    let mut child = headless()
        .args(["list", "--title", "Boot"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"app=Retroflux\nstock=Stock\n")
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
}

#[test]
fn progress_returns_child_status_and_passes_stderr() {
    let output = headless()
        .args([
            "progress",
            "Update",
            "--",
            SHUI,
            "--headless",
            "message",
            "Wait",
            "--timeout",
            "0",
        ])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(124));
    assert!(output.stderr.is_empty());
    let output = headless()
        .args(["progress", "Update", "--", SHUI, "--headless", "invalid"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stderr)
            .unwrap()
            .contains("unexpected argument: invalid")
    );
}

#[cfg(unix)]
#[test]
fn progress_inherits_stdin_and_stdout_unchanged() {
    let mut child = headless()
        .args(["progress", "Update", "--", "cat"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let bytes = b"data\0\xff\n";
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, bytes);
}

#[test]
fn missing_program_is_not_a_successful_update() {
    let output = headless()
        .args(["progress", "Update", "--", "./no-such-shui-program"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(127));
}
