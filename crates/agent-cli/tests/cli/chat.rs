use std::io::Write as _;
use std::process::{Command, Stdio};

use tempfile::TempDir;

#[test]
fn chat_reports_a_failed_turn_and_keeps_going() {
    let temp = TempDir::new().expect("tempdir");
    let mut child = Command::new(env!("CARGO_BIN_EXE_darkhorse"))
        .arg("--config-dir")
        .arg(temp.path().join("config"))
        .args(["chat", "--provider", "mock", "--context-window", "100"])
        .arg("--workspace")
        .arg(temp.path())
        .env_remove("DARKHORSE_PROFILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn darkhorse");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"hello\nagain\n/status\n/exit\n")
        .expect("write input");
    let output = child.wait_with_output().expect("chat output");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert_eq!(
        stdout.matches("error: request needs about").count(),
        2,
        "{stdout}"
    );
    assert!(stdout.contains("thread="), "{stdout}");
}

#[test]
fn chat_survives_an_unknown_resume_id() {
    let temp = TempDir::new().expect("tempdir");
    let mut child = Command::new(env!("CARGO_BIN_EXE_darkhorse"))
        .arg("--config-dir")
        .arg(temp.path().join("config"))
        .args(["chat", "--provider", "mock"])
        .arg("--workspace")
        .arg(temp.path())
        .env_remove("DARKHORSE_PROFILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn darkhorse");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"/resume no-such-thread\n/status\n/exit\n")
        .expect("write input");
    let output = child.wait_with_output().expect("chat output");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(stdout.contains("error: "), "{stdout}");
    assert!(!stdout.contains("Resumed thread"), "{stdout}");
    assert!(stdout.contains("thread="), "{stdout}");
}

#[test]
fn chat_with_no_tui_stays_on_the_line_prompt() {
    let temp = TempDir::new().expect("tempdir");
    let mut child = Command::new(env!("CARGO_BIN_EXE_darkhorse"))
        .arg("--config-dir")
        .arg(temp.path().join("config"))
        .args(["chat", "--provider", "mock", "--no-tui"])
        .arg("--workspace")
        .arg(temp.path())
        .env_remove("DARKHORSE_PROFILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn darkhorse");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(b"/help\n/exit\n")
        .expect("write input");
    let output = child.wait_with_output().expect("chat output");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{stdout}");
    assert!(!stdout.contains("\u{1b}[?1049h"), "{stdout}");
}
