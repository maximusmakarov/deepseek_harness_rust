//! Live provider reload, the Models SSE feed and the external-edit poller.
//!
//! The reloader is a test closure: the CLI owns the real resolver, so these
//! tests pin the server contract — swap on success, keep the old provider and
//! report `apply_error` on failure, and push a snapshot to the feed.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use dshr_agent::PermissionMode;
use dshr_llm::LlmProvider;
use dshr_llm_mock::ScriptedProvider;
use dshr_server::{AppState, Reloader, ServerConfig, router};
use dshr_session_jsonl::SessionStore;
use dshr_tools::ToolRegistry;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const TOKEN: &str = "live-reload-token";

fn state(dir: &std::path::Path) -> AppState {
    let provider = Arc::new(ScriptedProvider::new("startup-model", Vec::new()));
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
        provider as Arc<dyn LlmProvider>,
        Arc::new(ToolRegistry::with_builtin()),
        Arc::new(SessionStore::new(dir.join("sessions"))),
    )
}

fn reloader(model: Arc<Mutex<String>>) -> Reloader {
    Arc::new(move || {
        let model = model.lock().expect("model lock").clone();
        Ok(Arc::new(ScriptedProvider::new(model, Vec::new())) as Arc<dyn LlmProvider>)
    })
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
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

/// One SSE frame as `(event, data)`.
async fn next_frame(stream: &mut axum::body::BodyDataStream) -> Option<(String, String)> {
    let chunk = tokio::time::timeout(Duration::from_secs(5), stream.next())
        .await
        .ok()?
        .and_then(Result::ok)?;
    let text = std::str::from_utf8(&chunk).ok()?;
    let mut event = "message".to_owned();
    let mut data = String::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("event:") {
            event = rest.trim().to_owned();
        } else if let Some(rest) = line.strip_prefix("data:") {
            if !data.is_empty() {
                data.push('\n');
            }
            data.push_str(rest.trim());
        }
    }
    (!data.is_empty()).then_some((event, data))
}

async fn open_feed(app: &axum::Router) -> axum::body::BodyDataStream {
    let request = Request::builder()
        .method("GET")
        .uri(format!("/v1/config/providers/events?token={TOKEN}"))
        .body(Body::empty())
        .expect("request");
    app.clone()
        .oneshot(request)
        .await
        .expect("feed response")
        .into_body()
        .into_data_stream()
}

#[tokio::test]
async fn a_model_write_swaps_the_provider_and_reports_applied() {
    let dir = tempfile::tempdir().expect("tempdir");
    let next = Arc::new(Mutex::new("reloaded-model".to_owned()));
    let mut state = state(dir.path());
    state.set_reloader(reloader(Arc::clone(&next)));
    let app = router(state);

    let (status, body) = call(
        &app,
        "POST",
        "/v1/config/model",
        Some(json!({
            "provider": "deepseek-official",
            "model": "reloaded-model",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["restart_required"], false, "{body}");
    assert_eq!(body["applied"], true, "{body}");
    assert!(body["apply_error"].is_null(), "{body}");

    let (status, body) = call(&app, "GET", "/v1/config/model", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["active_provider"], "scripted", "{body}");
    assert_eq!(body["model"], "reloaded-model", "{body}");
}

#[tokio::test]
async fn a_failed_reload_keeps_the_old_provider_and_reports_the_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state(dir.path());
    state.set_reloader(Arc::new(|| Err("no key for the selected route".to_owned())) as Reloader);
    let app = router(state);

    let (status, body) = call(
        &app,
        "POST",
        "/v1/config/model",
        Some(json!({
            "provider": "deepseek-official",
            "model": "another-model",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["applied"], false, "{body}");
    assert!(
        body["apply_error"]
            .as_str()
            .is_some_and(|error| error.contains("no key")),
        "{body}"
    );

    // The write is committed; only the runtime keeps the previous adapter.
    let (_, body) = call(&app, "GET", "/v1/config/model", None).await;
    assert_eq!(body["model"], "startup-model", "{body}");
}

#[tokio::test]
async fn the_feed_pushes_a_snapshot_after_an_applied_write() {
    let dir = tempfile::tempdir().expect("tempdir");
    let next = Arc::new(Mutex::new("feed-model".to_owned()));
    let mut state = state(dir.path());
    state.set_reloader(reloader(Arc::clone(&next)));
    let app = router(state);
    let mut feed = open_feed(&app).await;

    let (status, body) = call(
        &app,
        "POST",
        "/v1/config/model",
        Some(json!({
            "provider": "deepseek-official",
            "model": "feed-model",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (event, data) = next_frame(&mut feed).await.expect("providers frame");
    assert_eq!(event, "providers");
    let value: Value = serde_json::from_str(&data).expect("json");
    assert_eq!(
        value["snapshot"]["active"]["model"], "feed-model",
        "{value}"
    );
}

#[tokio::test]
async fn the_feed_reports_a_failed_reload() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state(dir.path());
    state.set_reloader(Arc::new(|| Err("credentials are missing".to_owned())) as Reloader);
    let app = router(state);
    let mut feed = open_feed(&app).await;

    let (status, body) = call(
        &app,
        "POST",
        "/v1/config/model",
        Some(json!({
            "provider": "deepseek-official",
            "model": "broken-model",
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (event, data) = next_frame(&mut feed).await.expect("apply_error frame");
    assert_eq!(event, "apply_error");
    assert!(data.contains("credentials are missing"), "{data}");
}

#[tokio::test]
async fn an_external_config_edit_reloads_and_pushes_a_snapshot() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = state(dir.path());
    state.set_reloader(reloader(Arc::new(Mutex::new("external-model".to_owned()))));
    state.spawn_settings_watch(Duration::from_millis(20));
    // Let the watcher capture its initial fingerprint before the edit.
    tokio::time::sleep(Duration::from_millis(60)).await;
    let app = router(state);
    let mut feed = open_feed(&app).await;

    std::fs::write(
        dir.path().join("config.yaml"),
        "version: 1\nmodel:\n  provider: deepseek-official\n  name: external-model\n",
    )
    .expect("write config");

    let (event, data) = next_frame(&mut feed).await.expect("providers frame");
    assert_eq!(event, "providers");
    let value: Value = serde_json::from_str(&data).expect("json");
    assert_eq!(
        value["snapshot"]["active"]["model"], "external-model",
        "{value}"
    );
}
