//! Lifecycle and error-path coverage driven by the in-repo `mock_lsp` binary.
//! No real language server or network access is involved.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use dshr_core::SessionId;
use dshr_lsp::{
    LspClient, LspDefinitionTool, LspDiagnosticsTool, LspError, LspHoverTool, LspManager,
    LspReferencesTool, LspSpec,
};
use dshr_tools::{Tool, ToolCtx, ToolError};
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

fn spec(dir: &Path) -> LspSpec {
    LspSpec {
        name: "mock".into(),
        command: env!("CARGO_BIN_EXE_mock_lsp").into(),
        args: Vec::new(),
        extensions: vec!["rs".into()],
        root: dir.to_path_buf(),
    }
}

fn manager(dir: &Path) -> Arc<LspManager> {
    Arc::new(LspManager::new(dir.to_path_buf(), vec![spec(dir)]))
}

fn ctx(dir: &Path) -> ToolCtx {
    ToolCtx {
        cwd: dir.to_path_buf(),
        session_id: SessionId::new(),
        output_limit: 10_000,
        spill_dir: dir.join("spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    }
}

/// Languages server notifications are asynchronous; poll briefly instead of sleeping.
async fn wait_for_diagnostics(client: &LspClient, path: &Path) -> Vec<Value> {
    for _ in 0..50 {
        let diagnostics = client.diagnostics(path).await.expect("diagnostics");
        if !diagnostics.is_empty() {
            return diagnostics;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("mock LSP did not publish diagnostics");
}

#[tokio::test]
async fn connects_caches_clients_and_surfaces_rpc_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("main.rs");
    std::fs::write(&path, "fn main() {}\n").expect("write");
    let manager = manager(dir.path());

    let first = manager.client_for(&path).await.expect("first client");
    let second = manager.client_for(&path).await.expect("cached client");
    assert!(
        Arc::ptr_eq(&first, &second),
        "client must be cached by name"
    );
    assert_eq!(first.name(), "mock");

    let error = first
        .request("workspace/unsupported", json!({}))
        .await
        .expect_err("unknown method");
    assert!(
        matches!(
            error,
            LspError::Rpc { code: -32601, ref message } if message == "method not found"
        ),
        "{error}"
    );

    // The pending-request map must stay usable after an RPC error.
    let hover = first.hover(&path, 1, 1).await.expect("hover after error");
    assert_eq!(hover["contents"]["value"], "mock hover");
}

#[tokio::test]
async fn spawn_failure_is_reported_as_spawn_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("main.rs");
    std::fs::write(&path, "fn main() {}\n").expect("write");
    let manager = LspManager::new(
        dir.path().to_path_buf(),
        vec![LspSpec {
            name: "missing".into(),
            command: "/definitely/not/a/real-lsp-binary".into(),
            args: Vec::new(),
            extensions: vec!["rs".into()],
            root: dir.path().to_path_buf(),
        }],
    );

    let error = match manager.client_for(&path).await {
        Ok(_) => panic!("missing binary must not connect"),
        Err(error) => error,
    };
    assert!(
        matches!(error, LspError::Spawn(ref message) if !message.is_empty()),
        "{error}"
    );
}

#[tokio::test]
async fn diagnostics_are_tracked_per_document_uri() {
    let dir = tempfile::tempdir().expect("tempdir");
    let first_path = dir.path().join("main.rs");
    let second_path = dir.path().join("lib.rs");
    std::fs::write(&first_path, "fn main() {}\n").expect("write");
    std::fs::write(&second_path, "pub fn f() {}\n").expect("write");
    let manager = manager(dir.path());
    let client = manager.client_for(&first_path).await.expect("client");

    assert!(
        client
            .diagnostics(&first_path)
            .await
            .expect("diagnostics")
            .is_empty(),
        "no diagnostics before didOpen"
    );

    client
        .did_open(&first_path, "fn main() {}\n")
        .await
        .expect("didOpen");
    let diagnostics = wait_for_diagnostics(&client, &first_path).await;
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0]["message"], "mock diagnostic");

    assert!(
        client
            .diagnostics(&second_path)
            .await
            .expect("diagnostics")
            .is_empty(),
        "diagnostics must not leak across URIs"
    );
}

#[tokio::test]
async fn tools_format_hover_definition_and_references() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("main.rs");
    std::fs::write(&path, "fn main() {}\n").expect("write");
    let manager = manager(dir.path());
    let context = ctx(dir.path());

    let hover = LspHoverTool::new(Arc::clone(&manager))
        .execute(&context, json!({"path": "main.rs", "line": 1, "column": 1}))
        .await
        .expect("hover");
    assert_eq!(hover.content, "mock hover");

    let definition = LspDefinitionTool::new(Arc::clone(&manager))
        .execute(&context, json!({"path": "main.rs", "line": 1, "column": 1}))
        .await
        .expect("definition");
    assert!(
        definition.content.starts_with("file://"),
        "{}",
        definition.content
    );
    assert!(
        definition.content.ends_with("main.rs:2:3"),
        "{}",
        definition.content
    );

    let references = LspReferencesTool::new(manager)
        .execute(&context, json!({"path": "main.rs", "line": 1, "column": 1}))
        .await
        .expect("references");
    assert!(
        references.content.ends_with("main.rs:2:3"),
        "{}",
        references.content
    );
}

#[tokio::test]
async fn diagnostics_tool_formats_severity_and_position() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("main.rs");
    std::fs::write(&path, "fn main() {}\n").expect("write");
    let manager = manager(dir.path());

    let outcome = LspDiagnosticsTool::new(manager)
        .execute(&ctx(dir.path()), json!({"path": "main.rs"}))
        .await
        .expect("diagnostics tool");
    assert_eq!(
        outcome.content,
        format!("error {}:1 mock diagnostic", path.display())
    );
}

#[tokio::test]
async fn tools_report_read_and_unsupported_errors() {
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = manager(dir.path());
    let context = ctx(dir.path());

    let error = LspHoverTool::new(Arc::clone(&manager))
        .execute(&context, json!({"path": "missing.rs"}))
        .await
        .expect_err("missing file");
    assert!(
        matches!(error, ToolError::Failed(ref message) if message.contains("read")),
        "{error}"
    );

    std::fs::write(dir.path().join("notes.py"), "print('hi')\n").expect("write");
    let error = LspHoverTool::new(manager)
        .execute(&context, json!({"path": "notes.py"}))
        .await
        .expect_err("unsupported extension");
    assert!(
        matches!(
            error,
            ToolError::Failed(ref message)
                if message.contains("no LSP server configured for this file")
        ),
        "{error}"
    );
}

#[tokio::test]
async fn tool_schemas_require_a_path() {
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = manager(dir.path());
    let context = ctx(dir.path());

    let error = LspHoverTool::new(Arc::clone(&manager))
        .execute(&context, json!({}))
        .await
        .expect_err("missing path");
    assert!(matches!(error, ToolError::InvalidArgs(ref m) if m == "path is required"));

    assert_eq!(
        LspReferencesTool::new(manager).schema()["required"],
        json!(["path"])
    );
}
