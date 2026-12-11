//! Live check against a real `rust-analyzer`.
//!
//! The mock server pins the protocol edges; this test pins the contract with a
//! real language server (initialize → didOpen → hover/definition). It skips on
//! machines without `rust-analyzer` (install with
//! `rustup component add rust-analyzer`) instead of pretending to cover it.

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use dshr_lsp::{LspClient, LspManager, LspSpec};
use serde_json::Value;

const TEXT: &str = "pub fn answer() -> u32 { 42 }\n\npub fn caller() -> u32 {\n    answer()\n}\n";

fn require_live() -> bool {
    std::env::var("DSHR_REQUIRE_LIVE").is_ok_and(|value| value == "1")
}

fn real_server() -> Option<String> {
    let output = Command::new("rust-analyzer")
        .arg("--version")
        .output()
        .ok()?;
    let found = output.status.success().then(|| "rust-analyzer".to_owned());
    if found.is_none() && require_live() {
        panic!("DSHR_REQUIRE_LIVE=1 but rust-analyzer is not installed");
    }
    found
}

async fn poll(client: &LspClient, file: &Path, method: &str) -> Value {
    // rust-analyzer answers `null` until its workspace is loaded; poll instead
    // of sleeping for a guessed interval. Windows CI runners take noticeably
    // longer to index even this tiny crate (a 15s budget timed out there).
    for _ in 0..160 {
        let value = if method == "hover" {
            client.hover(file, 4, 5).await
        } else {
            client.definition(file, 4, 5).await
        };
        if let Ok(value) = value
            && !value.is_null()
        {
            return value;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    panic!("rust-analyzer did not answer {method} within the timeout");
}

#[tokio::test]
async fn rust_analyzer_answers_hover_and_definition() {
    let Some(command) = real_server() else {
        eprintln!("skip: rust-analyzer is not installed (rustup component add rust-analyzer)");
        return;
    };
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("src")).expect("src");
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"demo\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .expect("manifest");
    let file = dir.path().join("src/lib.rs");
    std::fs::write(&file, TEXT).expect("lib");

    let manager = LspManager::new(
        dir.path().to_path_buf(),
        vec![LspSpec {
            name: "rust-analyzer".into(),
            command,
            args: Vec::new(),
            extensions: vec!["rs".into()],
            root: dir.path().to_path_buf(),
        }],
    );
    let client: Arc<LspClient> = manager.client_for(&file).await.expect("connect");
    client.did_open(&file, TEXT).await.expect("open");

    let hover = poll(&client, &file, "hover").await;
    let hover_text = hover.to_string();
    assert!(hover_text.contains("answer"), "hover: {hover_text}");

    let definition = poll(&client, &file, "definition").await;
    let locations = definition.as_array().expect("definition array");
    assert!(!locations.is_empty(), "definition: {definition}");
    // `textDocument/definition` may answer with `Location` (`uri`/`range`) or
    // `LocationLink` (`targetUri`/`targetRange`); rust-analyzer versions differ.
    let target = locations[0]
        .get("uri")
        .or_else(|| locations[0].get("targetUri"))
        .and_then(|value| value.as_str())
        .expect("uri");
    assert!(target.ends_with("src/lib.rs"), "target: {target}");
    let start_line = locations[0]
        .get("range")
        .or_else(|| locations[0].get("targetRange"))
        .and_then(|range| range.get("start"))
        .and_then(|start| start.get("line"))
        .and_then(|line| line.as_u64())
        .expect("start line");
    assert_eq!(start_line, 0, "{definition}");
}
