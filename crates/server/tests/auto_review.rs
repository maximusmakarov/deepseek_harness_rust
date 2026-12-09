//! Auto review: the `auto_review` access level hands would-be approvals to a
//! reviewer, records each decision in `<home>/review-audit.jsonl` and never
//! asks the human.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use dshr_agent::PermissionMode;
use dshr_llm::{LlmProvider, StopReason, StreamChunk};
use dshr_llm_mock::ScriptedProvider;
use dshr_server::{AppState, ServerConfig, router};
use dshr_session_jsonl::SessionStore;
use dshr_tools::ToolRegistry;
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "review-token";

fn state(dir: &std::path::Path, mode: PermissionMode) -> AppState {
    let provider = Arc::new(ScriptedProvider::new(
        "test-model",
        vec![
            vec![
                StreamChunk::Start {
                    model: "test-model".into(),
                },
                StreamChunk::ToolUseStart {
                    index: 0,
                    id: "call-review".into(),
                    name: "bash".into(),
                },
                StreamChunk::ToolInputDelta {
                    index: 0,
                    json: json!({"command": "echo reviewed"}).to_string(),
                },
                StreamChunk::Done {
                    stop_reason: StopReason::ToolUse,
                },
            ],
            vec![
                StreamChunk::Start {
                    model: "test-model".into(),
                },
                StreamChunk::TextDelta {
                    text: json!({
                        "decision": "allow",
                        "reason": "echo stays inside the workspace"
                    })
                    .to_string(),
                },
                StreamChunk::Done {
                    stop_reason: StopReason::EndTurn,
                },
            ],
            vec![
                StreamChunk::Start {
                    model: "test-model".into(),
                },
                StreamChunk::TextDelta {
                    text: "done".into(),
                },
                StreamChunk::Done {
                    stop_reason: StopReason::EndTurn,
                },
            ],
        ],
    ));
    AppState::new(
        ServerConfig {
            bind: "127.0.0.1:0".parse().expect("addr"),
            token: TOKEN.into(),
            workspace: PathBuf::from(dir),
            mode,
            system_prompt: "test".into(),
            max_steps: 4,
            max_tokens: 256,
            output_limit: 10_000,
            rate_limit_per_min: 0,
            auto_title: false,
            home: dir.to_path_buf(),
            profile: "default".into(),
            cordis_plugins: Vec::new(),
            plugins: None,
            allow_plugin_routes_lan: false,
            allow_unsafe_eval: false,
            internal_token: None,
            wasm: None,
            language: "en".into(),
        },
        provider as Arc<dyn LlmProvider>,
        Arc::new(ToolRegistry::with_builtin()),
        Arc::new(SessionStore::new(dir.join("sessions"))),
    )
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", format!("Bearer {TOKEN}"))
        .header("content-type", "application/json")
        .body(body.map_or_else(Body::empty, |value| Body::from(value.to_string())))
        .expect("request");
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    let value = if bytes.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| json!({}))
    };
    (status, value)
}

#[tokio::test]
async fn the_reviewer_decides_and_the_decision_is_audited() {
    let dir = tempfile::tempdir().expect("dir");
    let app = router(state(dir.path(), PermissionMode::WorkspaceWrite));
    let (_, created) = call(&app, "POST", "/v1/sessions", Some(json!({}))).await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();

    let (status, accepted) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some(json!({"prompt": "run echo", "access": "auto_review"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");

    tokio::time::sleep(Duration::from_millis(500)).await;

    let audit = std::fs::read_to_string(dir.path().join("review-audit.jsonl")).expect("audit file");
    let line: Value = serde_json::from_str(audit.lines().next().expect("line")).expect("json");
    assert_eq!(line["tool"], "bash", "{line}");
    assert_eq!(line["allow"], true, "{line}");
    assert_eq!(line["session"], id, "{line}");
    assert!(
        line["reason"]
            .as_str()
            .unwrap_or_default()
            .contains("workspace"),
        "{line}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(dir.path().join("review-audit.jsonl"))
            .expect("audit metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "audit file must stay private");
    }

    let (_, session) = call(&app, "GET", &format!("/v1/sessions/{id}"), None).await;
    assert!(session.to_string().contains("done"), "{session}");
}

#[tokio::test]
async fn a_read_only_server_refuses_auto_review() {
    let dir = tempfile::tempdir().expect("dir");
    let app = router(state(dir.path(), PermissionMode::ReadOnly));
    let (_, created) = call(&app, "POST", "/v1/sessions", Some(json!({}))).await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();
    let (status, _) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some(json!({"prompt": "hi", "access": "auto_review"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
#[tokio::test]
async fn a_stored_auto_review_level_is_refused_on_a_read_only_restart() {
    let dir = tempfile::tempdir().expect("dir");
    let app = router(state(dir.path(), PermissionMode::WorkspaceWrite));
    let (_, created) = call(&app, "POST", "/v1/sessions", Some(json!({}))).await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();
    let (status, stored) = call(
        &app,
        "PUT",
        &format!("/v1/sessions/{id}/permission"),
        Some(json!({"access": "auto_review"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stored}");

    // Same home, read-only server: the persisted level must not bypass 403.
    let restarted = router(state(dir.path(), PermissionMode::ReadOnly));
    let (status, _) = call(
        &restarted,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some(json!({"prompt": "hi"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
