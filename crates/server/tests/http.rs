use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use dshr_agent::PermissionMode;
use dshr_llm::{StopReason, StreamChunk};
use dshr_llm_mock::ScriptedProvider;
use dshr_server::{AppState, ServerConfig, router};
use dshr_session_jsonl::SessionStore;
use dshr_tools::ToolRegistry;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tower::ServiceExt;

fn state(dir: &std::path::Path) -> AppState {
    state_with_bridge(dir, None)
}

fn state_with_bridge(dir: &std::path::Path, internal_token: Option<&str>) -> AppState {
    state_with_bind(dir, internal_token, 0)
}

fn state_with_bind(dir: &std::path::Path, internal_token: Option<&str>, port: u16) -> AppState {
    let provider = Arc::new(ScriptedProvider::new(
        "test-model",
        vec![vec![
            StreamChunk::Start {
                model: "test-model".into(),
            },
            StreamChunk::TextDelta {
                text: "pong".into(),
            },
            StreamChunk::Done {
                stop_reason: StopReason::EndTurn,
            },
        ]],
    ));
    AppState::new(
        ServerConfig {
            bind: format!("127.0.0.1:{port}").parse().expect("addr"),
            token: "test-token".into(),
            workspace: PathBuf::from(dir),
            mode: PermissionMode::DangerFull,
            system_prompt: "test".into(),
            max_steps: 4,
            max_tokens: 64,
            output_limit: 10_000,
            rate_limit_per_min: 0,
            auto_title: false,
            home: dir.to_path_buf(),
            profile: "default".into(),
            cordis_plugins: vec![("demo".into(), true)],
            plugins: None,
            allow_plugin_routes_lan: false,
            allow_unsafe_eval: false,
            internal_token: internal_token.map(str::to_owned),
            wasm: None,
            language: "ru".into(),
        },
        provider,
        Arc::new(ToolRegistry::with_builtin()),
        Arc::new(SessionStore::new(dir.join("sessions"))),
    )
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Body,
) -> (StatusCode, Value) {
    let mut request = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let request = request
        .header("content-type", "application/json")
        .body(body)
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

/// The shell page carries a CSP (defence in depth next to the plugin frames)
/// and cannot be framed by another origin.
/// CORS answers only opaque/loopback origins: a foreign website cannot read
/// the loopback API, while a sandboxed plugin frame (`Origin: null`) still can.
#[tokio::test]
async fn cors_allows_opaque_and_loopback_origins_only() {
    let app = router(state(tempfile::tempdir().expect("tempdir").path()));
    for (origin, allowed) in [
        ("null", true),
        ("http://127.0.0.1:4317", true),
        ("http://localhost:4317", true),
        ("https://evil.example", false),
        ("http://127.0.0.1.evil.example", false),
    ] {
        let request = Request::builder()
            .method("GET")
            .uri("/v1/health")
            .header("origin", origin)
            .body(Body::empty())
            .expect("request");
        let response = app.clone().oneshot(request).await.expect("response");
        let allow = response
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.to_owned());
        assert_eq!(allow.is_some(), allowed, "{origin}: {allow:?}");
    }
}

#[tokio::test]
async fn shell_page_has_a_content_security_policy() {
    let app = router(state(tempfile::tempdir().expect("tempdir").path()));
    let request = Request::builder()
        .method("GET")
        .uri("/")
        .body(Body::empty())
        .expect("request");
    let response = app.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let csp = response
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|value| value.to_str().ok())
        .expect("csp")
        .to_owned();
    assert!(csp.contains("default-src 'self'"), "{csp}");
    assert!(csp.contains("script-src 'self'"), "{csp}");
    assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
    assert!(csp.contains("object-src 'none'"), "{csp}");
    assert_eq!(
        response
            .headers()
            .get(header::X_CONTENT_TYPE_OPTIONS.as_str()),
        Some(&axum::http::HeaderValue::from_static("nosniff"))
    );
}

#[tokio::test]
async fn rejects_missing_token() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (status, _) = call(&app, "GET", "/v1/sessions", None, Body::empty()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn creates_session_runs_turn_and_lists_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));

    let (status, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["session"]["id"].as_str().expect("id").to_owned();

    let (status, accepted) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(json!({"prompt": "hi"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    assert_eq!(accepted["accepted"], true);

    tokio::time::sleep(Duration::from_millis(300)).await;

    let (status, session) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let messages = session["messages"].as_array().expect("messages");
    assert_eq!(messages.len(), 2, "{session}");
    assert!(session.to_string().contains("pong"), "{session}");

    let (status, listed) = call(
        &app,
        "GET",
        "/v1/sessions",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listed["sessions"].as_array().expect("sessions").len(), 1);
}

#[tokio::test]
async fn new_sessions_inherit_the_configured_default_preset() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("config.yaml"),
        "version: 1\nui:\n  default_preset: plan\n",
    )
    .expect("config");
    let app = router(state(dir.path()));
    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id");
    assert_eq!(created["session"]["preset"], "plan", "{created}");
    let (_, permission) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}/permission"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(permission["preset"], "plan", "{permission}");
}

#[tokio::test]
async fn a_drain_starts_the_queued_turn_through_the_self_endpoint() {
    let dir = tempfile::tempdir().expect("tempdir");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("listener");
    let port = listener.local_addr().expect("addr").port();
    let app = router(state_with_bind(dir.path(), None, port));
    let serving = app.clone();
    let server = tokio::spawn(async move {
        let _ = axum::serve(listener, serving).await;
    });

    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();
    let queue_path = dir.path().join("sessions").join(&id).join("queue.json");
    std::fs::write(
        &queue_path,
        json!([{"prompt": "queued via drain", "preset": "coding"}]).to_string(),
    )
    .expect("queue");

    let (status, drained) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/queue/drain"),
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{drained}");
    assert_eq!(drained["started"], true, "{drained}");

    let mut messages = Value::Null;
    for _ in 0..50 {
        let (_, session) = call(
            &app,
            "GET",
            &format!("/v1/sessions/{id}"),
            Some("test-token"),
            Body::empty(),
        )
        .await;
        messages = session["messages"].clone();
        if messages.to_string().contains("queued via drain")
            && messages.to_string().contains("pong")
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(
        messages.to_string().contains("queued via drain") && messages.to_string().contains("pong"),
        "{messages}"
    );
    let (_, queue) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}/queue"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(
        queue["turns"].as_array().expect("turns").len(),
        0,
        "{queue}"
    );
    server.abort();
}

#[tokio::test]
async fn session_exports_markdown() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();
    let (status, _) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(json!({"prompt": "hi", "preset": "coding"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(300)).await;

    // Query auth, so a plain browser download works without a bearer header.
    let request = Request::builder()
        .method("GET")
        .uri(format!("/v1/sessions/{id}/export?token=test-token"))
        .body(Body::empty())
        .expect("request");
    let response = app.clone().oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok()),
        Some("text/markdown; charset=utf-8")
    );
    assert!(
        response
            .headers()
            .get("content-disposition")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.contains(&format!("{id}.md"))),
        "attachment filename"
    );
    let body = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    let markdown = String::from_utf8(body.to_vec()).expect("utf8");
    assert!(markdown.starts_with("# "), "{markdown}");
    assert!(markdown.contains("## User"), "{markdown}");
    assert!(markdown.contains("hi"), "{markdown}");
    assert!(markdown.contains("## Assistant"), "{markdown}");
    assert!(markdown.contains("pong"), "{markdown}");
}

#[tokio::test]
async fn session_delete_removes_the_journal() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id");

    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/v1/sessions/{id}"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // The warm list cache must not keep the deleted row.
    let (_, listed) = call(
        &app,
        "GET",
        "/v1/sessions",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(listed["sessions"].as_array().expect("sessions").len(), 0);
    let restarted = router(state(dir.path()));
    let (_, listed) = call(
        &restarted,
        "GET",
        "/v1/sessions",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(listed["sessions"].as_array().expect("sessions").len(), 0);
    let (status, _) = call(
        &app,
        "DELETE",
        &format!("/v1/sessions/{id}"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn session_rename_persists_and_validates() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id");

    let (status, renamed) = call(
        &app,
        "PATCH",
        &format!("/v1/sessions/{id}"),
        Some("test-token"),
        Body::from(json!({"title": "Release checklist"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(
        renamed["session"]["title"], "Release checklist",
        "{renamed}"
    );

    let restarted = router(state(dir.path()));
    let (_, listed) = call(
        &restarted,
        "GET",
        "/v1/sessions",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(
        listed["sessions"][0]["title"], "Release checklist",
        "{listed}"
    );

    for bad in ["   ", "a\u{7}b"] {
        let (status, _) = call(
            &app,
            "PATCH",
            &format!("/v1/sessions/{id}"),
            Some("test-token"),
            Body::from(json!({"title": bad}).to_string()),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad:?}");
    }
}

#[tokio::test]
async fn session_queue_persists_and_validates() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id");

    let (status, stored) = call(
        &app,
        "PUT",
        &format!("/v1/sessions/{id}/queue"),
        Some("test-token"),
        Body::from(
            json!({"turns": [{"prompt": "queued follow-up", "preset": "coding"}]}).to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stored}");
    assert_eq!(stored["turns"], 1);
    let (_, listed) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}/queue"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(listed["turns"][0]["prompt"], "queued follow-up", "{listed}");

    // No self endpoint in tests (bind :0): the drain endpoint reports that it
    // did not start anything and must keep the turn queued.
    let (status, drained) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/queue/drain"),
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{drained}");
    assert_eq!(drained["started"], false, "{drained}");
    let (_, kept) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}/queue"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(kept["turns"].as_array().expect("turns").len(), 1, "{kept}");

    // A new AppState over the same home reads the same queue file.
    let restarted = router(state(dir.path()));
    let (_, reloaded) = call(
        &restarted,
        "GET",
        &format!("/v1/sessions/{id}/queue"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(
        reloaded["turns"][0]["prompt"], "queued follow-up",
        "{reloaded}"
    );

    let (status, _) = call(
        &app,
        "PUT",
        &format!("/v1/sessions/{id}/queue"),
        Some("test-token"),
        Body::from(json!({"turns": [{"prompt": "  "}]}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(
        &app,
        "PUT",
        &format!("/v1/sessions/{id}/queue"),
        Some("test-token"),
        Body::from(json!({"turns": vec![json!({"prompt": "x"}); 21]}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_large_text_attachment_passes_the_body_limit() {
    use base64::Engine as _;

    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id");
    // Above axum's 2 MB default: the turns route raises the cap to 64 MiB so
    // the documented 8 MiB attachments are actually reachable.
    let payload = "a".repeat(3 * 1024 * 1024);
    let data = base64::engine::general_purpose::STANDARD.encode(payload);
    let (status, accepted) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(
            json!({
                "prompt": "read this",
                "attachments": [{"name": "big.txt", "media_type": "text/plain", "data": data}],
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    assert_eq!(accepted["accepted"], true);
}

#[tokio::test]
async fn health_reports_the_configured_language() {
    // The Web bundle is a compiled-in static that cannot read config.yaml, so
    // the public health handshake is the only way it learns `ui.language`.
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (status, body) = call(&app, "GET", "/v1/health", None, Body::empty()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "ok", "{body}");
    assert_eq!(body["language"], "ru", "{body}");
    assert!(body["version"].is_string(), "{body}");
    assert_eq!(body["desktop"], false, "{body}");
    assert_eq!(body["credential_onboarding"], true, "{body}");
    assert_eq!(body["default_preset"], "coding", "{body}");
    assert_eq!(body["enter_to_send"], true, "{body}");
    assert_eq!(body["permission_mode"], "danger_full", "{body}");
    // Local identity (absolute paths) is withheld from an unauthenticated
    // caller; the public handshake still carries the language/UI switches.
    assert!(body.get("home").is_none(), "{body}");
    assert!(body.get("workspace").is_none(), "{body}");
    assert!(body.get("profile").is_none(), "{body}");
    assert!(body.get("license").is_none(), "{body}");

    let (_, identity) = call(&app, "GET", "/v1/health", Some("test-token"), Body::empty()).await;
    assert_eq!(identity["license"], "MIT OR Apache-2.0", "{identity}");
    assert!(
        identity["home"]
            .as_str()
            .is_some_and(|home| !home.is_empty()),
        "{identity}"
    );
    assert!(
        identity["workspace"]
            .as_str()
            .is_some_and(|workspace| !workspace.is_empty()),
        "{identity}"
    );
    assert_eq!(identity["profile"], "default", "{identity}");

    std::fs::write(
        dir.path().join("config.yaml"),
        "version: 1\nui:\n  language: en\n  credential_onboarding: false\n",
    )
    .expect("seed config");
    let (_, body) = call(&app, "GET", "/v1/health", None, Body::empty()).await;
    assert_eq!(body["credential_onboarding"], false, "{body}");
    // The user layer wins over the startup snapshot: Settings can change the
    // language without restarting the server.
    assert_eq!(body["language"], "en", "{body}");
}

#[tokio::test]
async fn desktop_update_reads_the_shell_state_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (status, empty) = call(
        &app,
        "GET",
        "/v1/desktop/update",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    assert_eq!(empty["available"], false, "{empty}");
    assert_eq!(empty["channel"], "stable", "{empty}");

    std::fs::write(dir.path().join("desktop-update-channel"), "beta\n").expect("channel");
    std::fs::write(
        dir.path().join("desktop-update-state.json"),
        r#"{"channel":"beta","phase":"ready","version":"1.2.3","detail":"Downloaded","errorKind":null}"#,
    )
    .expect("state");
    let (_, state_json) = call(
        &app,
        "GET",
        "/v1/desktop/update",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(state_json["available"], true, "{state_json}");
    assert_eq!(state_json["channel"], "beta", "{state_json}");
    assert_eq!(state_json["status"]["phase"], "ready", "{state_json}");
    assert_eq!(state_json["status"]["version"], "1.2.3", "{state_json}");
}

#[tokio::test]
async fn serves_embedded_ui() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let request = Request::builder()
        .uri("/")
        .body(Body::empty())
        .expect("request");
    let response = app.oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .expect("body");
    let html = String::from_utf8_lossy(&bytes);
    assert!(html.contains("dshr"), "{html}");
}

#[tokio::test]
async fn json_rpc_session_methods() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));

    let (status, created) = call(
        &app,
        "POST",
        "/v1/rpc",
        Some("test-token"),
        Body::from(
            json!({
                "jsonrpc": "2.0", "id": 1, "method": "session.create",
                "params": {"title": "rpc"}
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    assert_eq!(created["result"]["session"]["title"], "rpc");

    let (status, listed) = call(
        &app,
        "POST",
        "/v1/rpc",
        Some("test-token"),
        Body::from(
            json!({
                "jsonrpc": "2.0", "id": 2, "method": "session.list", "params": {}
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        listed["result"]["sessions"]
            .as_array()
            .expect("sessions")
            .len(),
        1
    );
}

#[tokio::test]
async fn serves_pwa_assets() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));

    let manifest = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/manifest.webmanifest")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("manifest");
    assert_eq!(manifest.status(), StatusCode::OK);
    assert!(
        manifest
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .contains("manifest")
    );
    let body = axum::body::to_bytes(manifest.into_body(), 64 * 1024)
        .await
        .expect("body");
    assert!(String::from_utf8_lossy(&body).contains("\"name\": \"dshr\""));

    let index = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("index");
    let body = axum::body::to_bytes(index.into_body(), 64 * 1024)
        .await
        .expect("body");
    assert!(String::from_utf8_lossy(&body).contains("/manifest.webmanifest"));
    let index = String::from_utf8_lossy(&body);
    assert!(index.contains("/tokens.css"), "{index}");
    assert!(index.contains("/layout.css"), "{index}");
    assert!(index.contains("/chat.css"), "{index}");
    assert!(index.contains("/composer.css"), "{index}");
    assert!(index.contains("/settings.css"), "{index}");

    for asset in [
        "/style.css",
        "/tokens.css",
        "/layout.css",
        "/chat.css",
        "/composer.css",
        "/settings.css",
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(asset)
                    .body(Body::empty())
                    .expect("request"),
            )
            .await
            .expect("css");
        assert_eq!(response.status(), StatusCode::OK, "{asset}");
        assert!(
            response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .contains("text/css"),
            "{asset}"
        );
        let body = axum::body::to_bytes(response.into_body(), 256 * 1024)
            .await
            .expect("body");
        assert!(!body.is_empty(), "{asset}");
    }
}

#[tokio::test]
async fn rate_limits_api_requests() {
    let dir = tempfile::tempdir().expect("tempdir");
    let config = ServerConfig {
        bind: "127.0.0.1:0".parse().expect("addr"),
        token: "test-token".into(),
        workspace: PathBuf::from(dir.path()),
        mode: PermissionMode::DangerFull,
        system_prompt: "test".into(),
        max_steps: 4,
        max_tokens: 64,
        output_limit: 10_000,
        rate_limit_per_min: 1,
        auto_title: false,
        home: PathBuf::from("."),
        profile: "default".into(),
        cordis_plugins: Vec::new(),
        plugins: None,
        allow_plugin_routes_lan: false,
        allow_unsafe_eval: false,
        internal_token: None,
        wasm: None,
        language: "ru".into(),
    };
    let app = router(AppState::new(
        config,
        Arc::new(ScriptedProvider::new("test-model", vec![])),
        Arc::new(ToolRegistry::with_builtin()),
        Arc::new(SessionStore::new(dir.path().join("sessions"))),
    ));

    let first = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/sessions")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("first");
    assert_eq!(first.status(), StatusCode::UNAUTHORIZED);

    let second = app
        .oneshot(
            Request::builder()
                .uri("/v1/sessions")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("second");
    assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        second
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok()),
        Some("60")
    );
}

#[tokio::test]
async fn serves_openapi() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let response = app
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("openapi");
    assert_eq!(response.status(), StatusCode::OK);
    let body = axum::body::to_bytes(response.into_body(), 256 * 1024)
        .await
        .expect("body");
    let value: Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(value["openapi"], "3.1.0");
    assert!(value["paths"]["/v1/sessions"].is_object());
}

#[tokio::test]
async fn serves_leptos_assets() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let wasm = app
        .oneshot(
            Request::builder()
                .uri("/dshr-web-ui_bg.wasm")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("wasm");
    assert_eq!(wasm.status(), StatusCode::OK);
    assert_eq!(
        wasm.headers().get(header::CONTENT_TYPE).expect("ctype"),
        "application/wasm"
    );
    let bytes = axum::body::to_bytes(wasm.into_body(), 4 * 1024 * 1024)
        .await
        .expect("body");
    assert!(bytes.len() > 10_000, "wasm is {} bytes", bytes.len());

    let app = router(state(dir.path()));
    let js = app
        .oneshot(
            Request::builder()
                .uri("/dshr-web-ui.js")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("js");
    assert_eq!(js.status(), StatusCode::OK);
}

#[tokio::test]
async fn stores_reviews_and_aggregates() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    for (rating, text) in [(5u8, "great"), (3u8, "ok")] {
        let (status, _) = call(
            &app,
            "POST",
            "/v1/plugins/review",
            Some("test-token"),
            Body::from(json!({"name": "cordis", "rating": rating, "text": text}).to_string()),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
    }
    let (status, body) = call(
        &app,
        "GET",
        "/v1/plugins/reviews?name=cordis",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["count"], 2);
    assert_eq!(body["average"], 4.0);
    assert_eq!(body["reviews"][0]["text"], "great");
}

#[tokio::test]
async fn rejects_invalid_plugin_ratings() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (status, _) = call(
        &app,
        "POST",
        "/v1/plugins/rate",
        Some("test-token"),
        Body::from(json!({"name": "cordis", "rating": 9}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn lists_the_featured_plugin_catalog() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (status, body) = call(
        &app,
        "GET",
        "/v1/plugins/catalog",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let packages = body["packages"].as_array().expect("packages");
    assert!(packages.iter().any(|package| package["name"] == "cordis"));
}

#[tokio::test]
async fn rejects_invalid_plugin_info_names() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (status, _) = call(
        &app,
        "GET",
        "/v1/plugins/info?name=bad%20name!",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn lists_installed_cordis_plugins() {
    let dir = tempfile::tempdir().expect("tempdir");
    let install = dir.path().join("cordis/packages/demo");
    std::fs::create_dir_all(install.join("node_modules/demo-plugin")).expect("dirs");
    std::fs::write(
        install.join("package.json"),
        r#"{"name":"demo","private":true,"dependencies":{"demo-plugin":"^1.0.0"}}"#,
    )
    .expect("wrapper");
    std::fs::write(
        install.join("node_modules/demo-plugin/package.json"),
        r#"{"name":"demo-plugin","version":"1.4.2"}"#,
    )
    .expect("package");
    let app = router(state(dir.path()));
    let (status, body) = call(
        &app,
        "GET",
        "/v1/plugins/installed",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["plugins"][0]["name"], "demo");
    assert_eq!(body["plugins"][0]["enabled"], true);
    assert_eq!(body["plugins"][0]["package"], "demo-plugin", "{body}");
    assert_eq!(body["plugins"][0]["version"], "1.4.2", "{body}");
}

#[tokio::test]
async fn plugin_manifest_ignores_escaping_dependency_keys() {
    let dir = tempfile::tempdir().expect("tempdir");
    let install = dir.path().join("cordis/packages/demo");
    std::fs::create_dir_all(install.join("node_modules/evil")).expect("dirs");
    std::fs::write(
        install.join("package.json"),
        r#"{"name":"demo","private":true,"dependencies":{"../../../../etc":"^1.0.0"}}"#,
    )
    .expect("wrapper");
    // A real package.json outside the expected node_modules tree must not be
    // accepted through a crafted dependency key.
    std::fs::write(
        dir.path().join("cordis/packages/package.json"),
        r#"{"name":"escape","version":"6.6.6"}"#,
    )
    .expect("escape");
    let app = router(state(dir.path()));
    let (_, body) = call(
        &app,
        "GET",
        "/v1/plugins/installed",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(body["plugins"][0]["version"], Value::Null, "{body}");
    assert_eq!(body["plugins"][0]["package"], Value::Null, "{body}");
}

#[tokio::test]
async fn plugin_update_rejects_unknown_and_unsafe_names() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (status, _) = call(
        &app,
        "POST",
        "/v1/plugins/update",
        Some("test-token"),
        Body::from(json!({"name": "ghost"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(
        &app,
        "POST",
        "/v1/plugins/update",
        Some("test-token"),
        Body::from(json!({"name": "../escape"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_invalid_plugin_toggle_names() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (status, _) = call(
        &app,
        "POST",
        "/v1/plugins/toggle",
        Some("test-token"),
        Body::from(json!({"name": "bad name!", "enabled": false}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rejects_invalid_plugin_names() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (status, _) = call(
        &app,
        "POST",
        "/v1/plugins/install",
        Some("test-token"),
        Body::from(json!({"name": "bad name!"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn lists_registered_tools() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (status, body) = call(&app, "GET", "/v1/tools", Some("test-token"), Body::empty()).await;
    assert_eq!(status, StatusCode::OK);
    let tools = body["tools"].as_array().expect("tools");
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert!(names.contains(&"ask_user"), "{names:?}");
    assert!(names.contains(&"apply_patch"), "{names:?}");
    assert!(names.contains(&"read"), "{names:?}");
}

async fn read_until(body: axum::body::Body, deadline: Duration, needle: &str) -> String {
    let mut stream = body.into_data_stream();
    let mut text = String::new();
    let end = tokio::time::Instant::now() + deadline;
    loop {
        let remaining = end.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, stream.next()).await {
            Ok(Some(Ok(chunk))) => {
                text.push_str(&String::from_utf8_lossy(&chunk));
                if text.contains(needle) {
                    break;
                }
            }
            _ => break,
        }
    }
    text
}

fn events_request(token: Option<&str>) -> Request<Body> {
    let mut request = Request::builder()
        .uri("/v1/internal/session-events")
        .header("accept", "text/event-stream");
    if let Some(token) = token {
        request = request.header("x-dshr-internal-token", token);
    }
    request.body(Body::empty()).expect("request")
}

#[tokio::test]
async fn internal_session_events_require_the_bridge_token() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state_with_bridge(dir.path(), Some("bridge-secret")));

    let response = app
        .clone()
        .oneshot(events_request(None))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = app
        .clone()
        .oneshot(events_request(Some("wrong")))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = app
        .clone()
        .oneshot(events_request(Some("bridge-secret")))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    assert!(content_type.contains("text/event-stream"), "{content_type}");

    // Without a bridge token the endpoint is disabled entirely (404).
    let no_bridge = router(state(dir.path()));
    let response = no_bridge
        .oneshot(events_request(Some("bridge-secret")))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn creating_a_session_pushes_it_to_the_internal_feed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state_with_bridge(dir.path(), Some("bridge-secret")));

    let response = app
        .clone()
        .oneshot(events_request(Some("bridge-secret")))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let stream = response.into_body();

    let (status, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["session"]["id"].as_str().expect("id").to_owned();

    let text = read_until(stream, Duration::from_secs(5), "event: session").await;
    assert!(text.contains("event: session"), "{text}");
    assert!(text.contains(&id), "feed did not carry {id}: {text}");
    assert!(text.contains("usage_events"), "{text}");
}

#[tokio::test]
async fn the_session_list_cache_updates_after_create_and_turn() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));

    let (status, first) = call(
        &app,
        "GET",
        "/v1/sessions",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["sessions"], json!([]));

    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();
    let (_, listed) = call(
        &app,
        "GET",
        "/v1/sessions",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(listed["sessions"].as_array().map(Vec::len), Some(1));
    assert_eq!(listed["sessions"][0]["id"], id);

    // A second create must be visible without waiting for the cache TTL.
    let (_, second) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let second_id = second["session"]["id"].as_str().expect("id").to_owned();
    let (_, listed) = call(
        &app,
        "GET",
        "/v1/sessions",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(listed["sessions"].as_array().map(Vec::len), Some(2));
    assert!(
        listed["sessions"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| row["id"] == second_id))
    );

    let (status, accepted) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(r#"{"prompt":"hi"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    // Let the turn task publish its summary; a fixed sleep races the scheduler
    // on slow CI runners, so poll for the update instead.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut turns = 0;
    while tokio::time::Instant::now() < deadline {
        let (_, listed) = call(
            &app,
            "GET",
            "/v1/sessions",
            Some("test-token"),
            Body::empty(),
        )
        .await;
        if let Some(row) = listed["sessions"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["id"] == id))
        {
            turns = row["turns"].as_u64().unwrap_or(0);
            if turns >= 1 {
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(turns, 1);
}

#[tokio::test]
async fn a_finished_turn_pushes_usage_to_the_internal_feed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state_with_bridge(dir.path(), Some("bridge-secret")));

    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();

    let response = app
        .clone()
        .oneshot(events_request(Some("bridge-secret")))
        .await
        .expect("response");
    let stream = response.into_body();

    let (status, accepted) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(r#"{"prompt":"hi"}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");

    let text = read_until(stream, Duration::from_secs(10), "\"usage_events\":[{").await;
    assert!(text.contains("\"usage_events\":[{"), "{text}");
    assert!(text.contains(&id), "{text}");
}

#[tokio::test]
async fn the_public_session_feed_requires_the_token_and_pushes_sessions() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/sessions/events")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/sessions/events?token=test-token")
                .header("accept", "text/event-stream")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let stream = response.into_body();

    let (status, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{created}");
    let id = created["session"]["id"].as_str().expect("id").to_owned();

    let text = read_until(stream, Duration::from_secs(5), "event: session").await;
    assert!(text.contains("event: session"), "{text}");
    assert!(text.contains(&id), "{text}");
}

#[tokio::test]
async fn plugin_endpoints_accept_the_internal_bridge_token() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state_with_bridge(dir.path(), Some("service-secret")));

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/plugins/installed")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/v1/plugins/installed")
                .header("x-dshr-internal-token", "service-secret")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(response.into_body(), 64 * 1024)
        .await
        .expect("body");
    let value: Value = serde_json::from_slice(&bytes).expect("json");
    assert!(value["plugins"].is_array(), "{value}");
}

#[tokio::test]
async fn config_forms_persist_with_a_revision_fence() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));

    let (status, initial) = call(
        &app,
        "GET",
        "/v1/config-forms/demo.card",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{initial}");
    assert_eq!(initial["revision"].as_u64(), Some(0));
    assert_eq!(initial["value"], json!({}));

    let (status, mutated) = call(
        &app,
        "POST",
        "/v1/config-forms/demo.card",
        Some("test-token"),
        Body::from(r#"{"ops":[{"op":"set","path":["temperature"],"value":0.7}]}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{mutated}");
    assert_eq!(mutated["revision"].as_u64(), Some(1));
    assert_eq!(mutated["value"]["temperature"], json!(0.7));
    assert_eq!(mutated["writable"], json!(true));

    // The document is on disk and survives a new request.
    let (status, reloaded) = call(
        &app,
        "GET",
        "/v1/config-forms/demo.card",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reloaded["revision"].as_u64(), Some(1));
    assert_eq!(reloaded["value"]["temperature"], json!(0.7));

    // A stale form cannot overwrite a newer one.
    let (status, _) = call(
        &app,
        "POST",
        "/v1/config-forms/demo.card",
        Some("test-token"),
        Body::from(
            r#"{"ops":[{"op":"set","path":["temperature"],"value":0.1}],"expected_revision":0}"#,
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let (status, removed) = call(
        &app,
        "POST",
        "/v1/config-forms/demo.card",
        Some("test-token"),
        Body::from(r#"{"ops":[{"op":"unset","path":["temperature"]}],"expected_revision":1}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{removed}");
    assert_eq!(removed["revision"].as_u64(), Some(2));
    assert!(removed["value"].get("temperature").is_none());
}

/// The server relay and the sidecar host half share one `<file>.lock`; a
/// mutation waits for a held lock instead of racing the other writer.
#[tokio::test]
async fn config_forms_wait_for_the_writer_lock() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let forms = dir.path().join("cordis").join("config-forms");
    std::fs::create_dir_all(&forms).expect("forms dir");
    let lock = forms.join("demo.card.json.lock");
    std::fs::write(&lock, "other writer").expect("lock");

    let waiting_app = app.clone();
    let task = tokio::spawn(async move {
        call(
            &waiting_app,
            "POST",
            "/v1/config-forms/demo.card",
            Some("test-token"),
            Body::from(r#"{"ops":[{"op":"set","path":["level"],"value":"debug"}]}"#),
        )
        .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    assert!(!task.is_finished(), "the mutation must wait for the lock");
    std::fs::remove_file(&lock).expect("release lock");
    let (status, body) = task.await.expect("join");
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["value"]["level"], json!("debug"));
}

/// Scoped plugin ids (`@scope/name`) address one percent-encoded document on
/// both sides: the web relay encodes the id, the server names the file with
/// the same `encodeURIComponent` rule the sidecar uses (C5.6b fix).
#[tokio::test]
async fn config_forms_address_scoped_entries() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));

    let (status, initial) = call(
        &app,
        "GET",
        "/v1/config-forms/%40scope%2Fname",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{initial}");

    let (status, mutated) = call(
        &app,
        "POST",
        "/v1/config-forms/%40scope%2Fname",
        Some("test-token"),
        Body::from(r#"{"ops":[{"op":"set","path":["level"],"value":"debug"}]}"#),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{mutated}");
    assert_eq!(mutated["value"]["level"], json!("debug"));

    let path = dir
        .path()
        .join("cordis")
        .join("config-forms")
        .join("%40scope%2Fname.json");
    assert!(path.exists(), "{}", path.display());
    let stored = std::fs::read_to_string(&path).expect("form document");
    assert!(stored.contains("debug"), "{stored}");
}

#[tokio::test]
async fn config_forms_reject_bad_entries_and_accept_the_internal_token() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state_with_bridge(dir.path(), Some("form-secret")));

    let (status, _) = call(
        &app,
        "GET",
        "/v1/config-forms/bad%20name",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let response = app
        .oneshot(
            Request::builder()
                .uri("/v1/config-forms/host.card")
                .header("x-dshr-internal-token", "form-secret")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn internal_agents_require_the_bridge_token() {
    let dir = tempfile::tempdir().expect("dir");
    let state = state_with_bridge(dir.path(), Some("service-secret"));

    let response = router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/v1/internal/agents")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

    let response = router(state)
        .oneshot(
            Request::builder()
                .uri("/v1/internal/agents")
                .header("x-dshr-internal-token", "service-secret")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("body"),
    )
    .expect("json");
    assert_eq!(body["agents"], json!([]));
}

#[tokio::test]
async fn internal_agents_publish_live_agents() {
    let dir = tempfile::tempdir().expect("dir");
    let state = state_with_bridge(dir.path(), Some("service-secret"));
    let guard = state
        .agents()
        .register(dshr_core::LiveAgent::root("s1", "2026-01-01T00:00:00Z"));

    let response = router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/v1/internal/agents")
                .header("x-dshr-internal-token", "service-secret")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("body"),
    )
    .expect("json");
    assert_eq!(body["agents"][0]["id"], json!("s1"));
    assert_eq!(body["agents"][0]["root_id"], json!("s1"));
    assert!(body["revision"].as_u64().unwrap_or_default() > 0);

    drop(guard);

    let response = router(state)
        .oneshot(
            Request::builder()
                .uri("/v1/internal/agents")
                .header("x-dshr-internal-token", "service-secret")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("body"),
    )
    .expect("json");
    assert_eq!(body["agents"], json!([]));
}

struct FakeCommand;

#[async_trait::async_trait]
impl dshr_tools::Tool for FakeCommand {
    fn name(&self) -> &'static str {
        "cmd__demo__hello"
    }

    fn description(&self) -> &'static str {
        "Say hello from a plugin"
    }

    fn schema(&self) -> Value {
        json!({"type": "object", "properties": {"args": {"type": "string"}}})
    }

    async fn execute(
        &self,
        _ctx: &dshr_tools::ToolCtx,
        args: Value,
    ) -> Result<dshr_tools::ToolOutcome, dshr_tools::ToolError> {
        Ok(dshr_tools::ToolOutcome::text(format!(
            "hello:{}",
            args["args"].as_str().unwrap_or("")
        )))
    }
}

#[tokio::test]
async fn plugin_commands_are_listed_and_run_over_http() {
    let dir = tempfile::tempdir().expect("dir");
    let state = state_with_bridge(dir.path(), None);
    state.tools().register_arc(std::sync::Arc::new(FakeCommand));

    let response = router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/v1/commands")
                .header("authorization", "Bearer test-token")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("body"),
    )
    .expect("json");
    assert_eq!(body["commands"][0]["name"], json!("cmd__demo__hello"));

    let response = router(state)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/v1/commands/cmd__demo__hello")
                .header("authorization", "Bearer test-token")
                .header("content-type", "application/json")
                .body(Body::from(json!({"args": "world"}).to_string()))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(response.into_body(), 64 * 1024)
            .await
            .expect("body"),
    )
    .expect("json");
    assert_eq!(body["output"], json!("hello:world"));
}

#[tokio::test]
async fn loopback_index_authenticates_the_shell_with_a_session_cookie() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));

    let index = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("index");
    assert_eq!(index.status(), StatusCode::OK);
    let cookie = index
        .headers()
        .get("set-cookie")
        .expect("loopback index must set a session cookie")
        .to_str()
        .expect("cookie")
        .to_owned();
    assert!(cookie.contains("HttpOnly"), "{cookie}");
    assert!(cookie.contains("SameSite=Strict"), "{cookie}");
    let pair = cookie.split(';').next().expect("pair").to_owned();

    let with_cookie = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/sessions")
                .header("cookie", &pair)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("with cookie");
    assert_eq!(with_cookie.status(), StatusCode::OK);

    let without = app
        .oneshot(
            Request::builder()
                .uri("/v1/sessions")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("without cookie");
    assert_eq!(without.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn turn_presets_are_validated_and_forwarded() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();

    let (status, _) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(json!({"prompt": "hi", "preset": "unknown"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, accepted) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(json!({"prompt": "plan this", "preset": "plan"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    assert_eq!(accepted["accepted"], true);
}

#[tokio::test]
async fn orchestration_mode_can_delegate_to_a_coding_subagent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let provider = Arc::new(ScriptedProvider::new(
        "test-model",
        vec![
            vec![
                StreamChunk::Start {
                    model: "test-model".into(),
                },
                StreamChunk::ToolUseStart {
                    index: 0,
                    id: "call-subagent".into(),
                    name: "subagent".into(),
                },
                StreamChunk::ToolInputDelta {
                    index: 0,
                    json: r#"{"prompt":"do the work"}"#.into(),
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
                    text: "child result".into(),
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
                    text: "parent done".into(),
                },
                StreamChunk::Done {
                    stop_reason: StopReason::EndTurn,
                },
            ],
        ],
    ));
    let app = router(AppState::new(
        ServerConfig {
            bind: "127.0.0.1:0".parse().expect("addr"),
            token: "test-token".into(),
            workspace: PathBuf::from(dir.path()),
            mode: PermissionMode::DangerFull,
            system_prompt: "test".into(),
            max_steps: 4,
            max_tokens: 64,
            output_limit: 10_000,
            rate_limit_per_min: 0,
            auto_title: false,
            home: dir.path().to_path_buf(),
            profile: "default".into(),
            cordis_plugins: Vec::new(),
            plugins: None,
            allow_plugin_routes_lan: false,
            allow_unsafe_eval: false,
            internal_token: None,
            wasm: None,
            language: "en".into(),
        },
        provider,
        Arc::new(ToolRegistry::with_builtin()),
        Arc::new(SessionStore::new(dir.path().join("sessions"))),
    ));

    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();
    let (status, accepted) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(json!({"prompt": "delegate this", "preset": "orchestration"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (_, session) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    let messages = session["messages"].to_string();
    assert!(messages.contains("child result"), "{messages}");
}

#[tokio::test]
async fn session_permission_round_trips_and_validates() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();

    let (status, empty) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}/permission"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // New sessions inherit the server-side default role; access stays unset
    // until the client picks a level (server mode applies meanwhile).
    assert_eq!(empty["preset"], "coding");
    assert_eq!(empty["access"], Value::Null);

    let (status, saved) = call(
        &app,
        "PUT",
        &format!("/v1/sessions/{id}/permission"),
        Some("test-token"),
        Body::from(json!({"preset": "plan", "access": "read_only"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved["preset"], "plan");
    assert_eq!(saved["access"], "read_only");

    let (_, loaded) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}/permission"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(loaded["preset"], "plan");
    assert_eq!(loaded["access"], "read_only");

    // A fresh AppState shares the on-disk session header; the choice survives
    // a server restart, not just the runtime cache.
    let restarted = router(state(dir.path()));
    let (status, reloaded) = call(
        &restarted,
        "GET",
        &format!("/v1/sessions/{id}/permission"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reloaded["preset"], "plan");
    assert_eq!(reloaded["access"], "read_only");

    // auto_review is a stored level too: the session remembers that a reviewer
    // owns its approvals.
    let (status, stored) = call(
        &app,
        "PUT",
        &format!("/v1/sessions/{id}/permission"),
        Some("test-token"),
        Body::from(json!({"access": "auto_review"}).to_string()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{stored}");
    let (_, loaded) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}/permission"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(loaded["access"], "auto_review", "{loaded}");
}

#[tokio::test]
async fn image_attachments_reach_the_session_and_are_validated() {
    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAusB9Y9Z1ioAAAAASUVORK5CYII=";

    let (status, accepted) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(
            json!({
                "prompt": "what is this?",
                "attachments": [{"media_type": "image/png", "data": png}],
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let (_, session) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert!(
        session["messages"].to_string().contains("\"image\""),
        "{session}"
    );

    // Text is a supported type now; binaries without a text layer are not.
    let (status, _) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(
            json!({
                "prompt": "bad",
                "attachments": [{"media_type": "application/x-msdownload", "data": "aGk="}],
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

/// A minimal single-page PDF with one text run; enough for lopdf to find the
/// content stream without shipping a binary fixture.
fn minimal_pdf() -> Vec<u8> {
    let content = "BT /F1 18 Tf 20 50 Td (Hello PDF) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>".to_owned(),
        format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let xref = pdf.len();
    pdf.push_str(&format!("xref\n0 {}\n", objects.len() + 1));
    pdf.push_str("0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    pdf.into_bytes()
}

#[tokio::test]
async fn text_and_pdf_attachments_reach_the_session() {
    use base64::Engine as _;

    let dir = tempfile::tempdir().expect("tempdir");
    let app = router(state(dir.path()));
    let (_, created) = call(
        &app,
        "POST",
        "/v1/sessions",
        Some("test-token"),
        Body::from("{}"),
    )
    .await;
    let id = created["session"]["id"].as_str().expect("id").to_owned();
    let engine = base64::engine::general_purpose::STANDARD;
    let notes = engine.encode("hello from notes");
    let pdf = engine.encode(minimal_pdf());

    let (status, accepted) = call(
        &app,
        "POST",
        &format!("/v1/sessions/{id}/turns"),
        Some("test-token"),
        Body::from(
            json!({
                "prompt": "read the files",
                "attachments": [
                    {"name": "notes.txt", "media_type": "text/plain", "data": notes},
                    {"name": "brief.pdf", "media_type": "application/pdf", "data": pdf},
                ],
            })
            .to_string(),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{accepted}");
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (_, session) = call(
        &app,
        "GET",
        &format!("/v1/sessions/{id}"),
        Some("test-token"),
        Body::empty(),
    )
    .await;
    let transcript = session["messages"].to_string();
    assert!(
        transcript.contains("Attached file: notes.txt") && transcript.contains("hello from notes"),
        "{transcript}"
    );
    assert!(
        transcript.contains("Attached file: brief.pdf") && transcript.contains("Hello PDF"),
        "{transcript}"
    );
}

#[tokio::test]
async fn fs_dirs_lists_only_directories() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join("sub")).expect("subdir");
    std::fs::write(dir.path().join("file.txt"), "x").expect("file");
    let app = router(state(dir.path()));
    let uri = format!("/v1/fs/dirs?path={}", dir.path().display());
    let (status, body) = call(&app, "GET", &uri, Some("test-token"), Body::empty()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let names: Vec<&str> = body["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|entry| entry["name"].as_str())
        .collect();
    assert!(names.contains(&"sub"), "{names:?}");
    assert!(!names.contains(&"file.txt"), "{names:?}");
}

#[tokio::test]
async fn workspace_file_rejects_a_path_outside_the_workspace() {
    let root = tempfile::tempdir().expect("root");
    let workspace = root.path().join("ws");
    std::fs::create_dir_all(&workspace).expect("workspace");
    std::fs::write(root.path().join("outside.txt"), "secret").expect("outside");
    let app = router(state(&workspace));
    let (status, _) = call(
        &app,
        "GET",
        "/v1/workspace/file?path=../outside.txt",
        Some("test-token"),
        Body::empty(),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
}
