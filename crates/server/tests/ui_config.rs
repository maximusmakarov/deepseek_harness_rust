//! General settings: `ui.language` and `ui.credential_onboarding` live in the
//! user config layer, and the health handshake reads the language back live.

use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use dshr_agent::PermissionMode;
use dshr_llm::{LlmProvider, StreamChunk};
use dshr_llm_mock::ScriptedProvider;
use dshr_server::{AppState, ServerConfig, router};
use dshr_session_jsonl::SessionStore;
use dshr_tools::ToolRegistry;
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "settings-token";

fn state(dir: &std::path::Path) -> AppState {
    let provider = Arc::new(ScriptedProvider::new(
        "test-model",
        vec![vec![StreamChunk::Done {
            stop_reason: dshr_llm::StopReason::EndTurn,
        }]],
    ));
    AppState::new(
        ServerConfig {
            bind: "127.0.0.1:0".parse().expect("addr"),
            token: TOKEN.into(),
            workspace: PathBuf::from(dir),
            mode: PermissionMode::DangerFull,
            system_prompt: "test".into(),
            max_steps: 2,
            max_tokens: 64,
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
            language: "ru".into(),
        },
        provider.clone() as Arc<dyn LlmProvider>,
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
async fn reads_defaults_and_writes_ui_settings() {
    let dir = tempfile::tempdir().expect("dir");
    let app = router(state(dir.path()));

    let (status, value) = call(&app, "GET", "/v1/config/ui", None).await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["language"], "ru", "{value}");
    assert_eq!(value["credential_onboarding"], true, "{value}");
    assert_eq!(value["default_preset"], "coding", "{value}");
    assert_eq!(value["enter_to_send"], true, "{value}");

    let (status, value) = call(
        &app,
        "POST",
        "/v1/config/ui",
        Some(json!({"language": "en"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["language"], "en", "{value}");
    assert_eq!(value["default_preset"], "coding", "{value}");

    let written = std::fs::read_to_string(dir.path().join("config.yaml")).expect("config");
    assert!(written.contains("language: en"), "{written}");
    // The health handshake reads the user layer, so the new language applies
    // without a server restart.
    let (_, health) = call(&app, "GET", "/v1/health", None).await;
    assert_eq!(health["language"], "en", "{health}");

    let (status, value) = call(
        &app,
        "POST",
        "/v1/config/ui",
        Some(json!({"default_preset": "plan"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    assert_eq!(value["default_preset"], "plan", "{value}");
    let (_, value) = call(&app, "GET", "/v1/config/ui", None).await;
    assert_eq!(value["default_preset"], "plan", "{value}");
    let (_, health) = call(&app, "GET", "/v1/health", None).await;
    assert_eq!(health["default_preset"], "plan", "{health}");
    let written = std::fs::read_to_string(dir.path().join("config.yaml")).expect("config");
    assert!(written.contains("default_preset: plan"), "{written}");

    let (status, value) = call(
        &app,
        "POST",
        "/v1/config/ui",
        Some(json!({"credential_onboarding": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let (_, value) = call(&app, "GET", "/v1/config/ui", None).await;
    assert_eq!(value["credential_onboarding"], false, "{value}");
    assert_eq!(value["language"], "en", "{value}");
    assert_eq!(value["default_preset"], "plan", "{value}");
    let (_, health) = call(&app, "GET", "/v1/health", None).await;
    assert_eq!(health["credential_onboarding"], false, "{health}");
    assert_eq!(health["enter_to_send"], true, "{health}");

    let (status, value) = call(
        &app,
        "POST",
        "/v1/config/ui",
        Some(json!({"enter_to_send": false})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{value}");
    let (_, value) = call(&app, "GET", "/v1/config/ui", None).await;
    assert_eq!(value["enter_to_send"], false, "{value}");
    let (_, health) = call(&app, "GET", "/v1/health", None).await;
    assert_eq!(health["enter_to_send"], false, "{health}");
}

#[tokio::test]
async fn rejects_bad_ui_settings() {
    let dir = tempfile::tempdir().expect("dir");
    let app = router(state(dir.path()));

    let (status, _) = call(
        &app,
        "POST",
        "/v1/config/ui",
        Some(json!({"language": "fr"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = call(&app, "POST", "/v1/config/ui", Some(json!({}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = call(
        &app,
        "POST",
        "/v1/config/ui",
        Some(json!({"default_preset": "reviewer"})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = call(
        &app,
        "POST",
        "/v1/config/ui",
        Some(json!({"language": "  EN  "})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, value) = call(&app, "GET", "/v1/config/ui", None).await;
    assert_eq!(value["language"], "en", "{value}");
}

#[tokio::test]
async fn ui_settings_require_auth() {
    let dir = tempfile::tempdir().expect("dir");
    let app = router(state(dir.path()));
    let request = Request::builder()
        .method("GET")
        .uri("/v1/config/ui")
        .body(Body::empty())
        .expect("request");
    let response = app.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
