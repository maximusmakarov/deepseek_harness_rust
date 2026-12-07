#![cfg(unix)]

use std::time::Duration;

use expectrl::{Expect, spawn};

/// A nested macOS agent sandbox denies the pty allocation `expectrl` needs.
fn nested_sandbox_unavailable() -> bool {
    #[cfg(target_os = "macos")]
    {
        !std::process::Command::new("/usr/bin/sandbox-exec")
            .args(["-p", "(version 1)(allow default)", "/usr/bin/true"])
            .status()
            .is_ok_and(|status| status.success())
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

fn write_cassette(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("cassette.json");
    std::fs::write(
        &path,
        r#"{"model":"deepseek-flash","calls":[[
            {"type":"start","model":"deepseek-flash"},
            {"type":"text_delta","text":"pong"},
            {"type":"done","stop_reason":"end_turn"}]]}"#,
    )
    .expect("write cassette");
    path
}

#[test]
fn tui_accepts_a_prompt_and_streams_the_reply() {
    if nested_sandbox_unavailable() {
        eprintln!("skip: nested sandbox-exec is unavailable in this environment");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = write_cassette(dir.path());
    let binary = env!("CARGO_BIN_EXE_dshr");

    let mut session = spawn(format!(
        "{binary} --home {} tui --cassette {}",
        dir.path().display(),
        cassette.display()
    ))
    .expect("spawn tui");
    session.set_expect_timeout(Some(Duration::from_secs(15)));

    session.expect("dshr").expect("header");
    session.send("hello").expect("type prompt");
    session.send("\r").expect("submit");
    session.expect("pong").expect("reply");
}

#[test]
fn tui_lists_commands_for_a_slash_input() {
    if nested_sandbox_unavailable() {
        eprintln!("skip: nested sandbox-exec is unavailable in this environment");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let cassette = write_cassette(dir.path());
    let binary = env!("CARGO_BIN_EXE_dshr");

    let mut session = spawn(format!(
        "{binary} --home {} tui --cassette {}",
        dir.path().display(),
        cassette.display()
    ))
    .expect("spawn tui");
    session.set_expect_timeout(Some(Duration::from_secs(15)));

    session.expect("dshr").expect("header");
    session.send("/help").expect("type command");
    session.send("\r").expect("submit");
    session.expect("commands:").expect("command list");
    session.expect("/help").expect("/help listed");
    session.expect("/quit").expect("/quit listed");
}
