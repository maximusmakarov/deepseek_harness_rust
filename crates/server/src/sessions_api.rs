//! Session API: CRUD, export and the live feeds.
//!
//! Extracted from the server root (W2). Only metadata leaves the server through
//! the internal snapshot (prompts and message content never do), and every
//! mutation publishes the updated summary to the shell and sidecar feeds.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use axum::response::sse::{Event, KeepAlive, Sse};
use dshr_agent::TurnPreset;
use dshr_llm::{ContentBlock, Role, Usage};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::broadcast;

use crate::{AppState, auth, authorize, not_found, read_user_config};

#[derive(Debug, Deserialize, Default)]
pub(crate) struct CreateSessionRequest {
    title: Option<String>,
    /// Project folder for the new session; defaults to the server workspace.
    #[serde(default)]
    cwd: Option<String>,
}

pub(crate) async fn create_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateSessionRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let cwd = match body
        .cwd
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
    {
        Some(path) => {
            let folder = std::path::PathBuf::from(path);
            if !folder.is_absolute() || !folder.is_dir() {
                return Err(StatusCode::BAD_REQUEST);
            }
            folder.display().to_string()
        }
        None => state.config.workspace.display().to_string(),
    };
    let provider = state.provider();
    let mut session = state
        .store
        .create(provider.name(), provider.model(), &cwd)
        .map_err(not_found)?;
    // New sessions inherit the home's default role even when the client is not
    // the web shell (the shell would apply it later through /permission).
    let default_preset = read_user_config(&state.config.home)["ui"]["default_preset"]
        .as_str()
        .and_then(TurnPreset::from_key)
        .unwrap_or(TurnPreset::Coding);
    session = state
        .store
        .set_permission(session.header.id.as_str(), Some(default_preset.key()), None)
        .map_err(not_found)?;
    if let Some(title) = &body.title {
        session = state
            .store
            .set_title(session.header.id.as_str(), title)
            .map_err(not_found)?;
    }
    let _ = state.runtime(session.header.id.as_str()).await;
    publish_session(&state, session.header.id.as_str()).await;
    Ok(Json(json!({"session": session.header})))
}

#[derive(Debug, Deserialize)]
pub(crate) struct RenameSessionRequest {
    title: String,
}

/// Renames a session; the title lives in the journal header and the sidebar
/// feed receives the updated summary.
pub(crate) async fn rename_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<RenameSessionRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let title = body.title.trim();
    if title.is_empty() || title.chars().count() > 200 || title.chars().any(char::is_control) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let session = state.store.set_title(&id, title).map_err(not_found)?;
    publish_session(&state, &id).await;
    Ok(Json(json!({ "session": session.header })))
}

pub(crate) fn clip_for_export(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(limit).collect();
    clipped.push_str("\n… (truncated)");
    clipped
}

/// Markdown transcript: readable text, reasoning in a disclosure, tool calls
/// and results as fenced blocks. Images are referenced, not inlined.
fn session_markdown(session: &dshr_session::Session) -> String {
    let title = session
        .header
        .title
        .as_deref()
        .filter(|title| !title.trim().is_empty())
        .unwrap_or("Session");
    let mut out = format!(
        "# {title}\n\n- **Session:** `{}`\n- **Created:** {}\n- **Model:** `{}` / `{}`\n- **Turns:** {}\n\n---\n\n",
        session.header.id,
        session.header.created_at,
        session.header.provider,
        session.header.model,
        session.turn_count(),
    );
    for message in session.derive_messages() {
        let who = match message.role {
            Role::System => "System",
            Role::User => "User",
            Role::Assistant => "Assistant",
            Role::Tool => "Tool",
        };
        out.push_str(&format!("## {who}\n\n"));
        for block in message.content {
            match block {
                ContentBlock::Text { text } => out.push_str(&format!("{text}\n\n")),
                ContentBlock::Thinking { text } => out.push_str(&format!(
                    "<details><summary>Reasoning</summary>\n\n{text}\n\n</details>\n\n"
                )),
                ContentBlock::ToolUse { name, input, .. } => {
                    let input =
                        serde_json::to_string_pretty(&input).unwrap_or_else(|_| input.to_string());
                    out.push_str(&format!("**Tool `{name}`**\n\n```json\n{input}\n```\n\n"));
                }
                ContentBlock::ToolResult {
                    content, is_error, ..
                } => {
                    let label = if is_error {
                        "Tool result (error)"
                    } else {
                        "Tool result"
                    };
                    out.push_str(&format!(
                        "**{label}**\n\n```\n{}\n```\n\n",
                        clip_for_export(&content, 4000)
                    ));
                }
                ContentBlock::Image { media_type, .. } => {
                    out.push_str(&format!("_[image: {media_type}]_\n\n"));
                }
                ContentBlock::Audio { media_type, .. } => {
                    out.push_str(&format!("_[audio: {media_type}]_\n\n"));
                }
            }
        }
    }
    out
}

pub(crate) async fn export_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, StatusCode> {
    authorize(&state, &headers, query.get("token").map(String::as_str))?;
    let session = state.store.open(&id).map_err(not_found)?;
    let markdown = session_markdown(&session);
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/markdown; charset=utf-8")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{id}.md\""),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(markdown))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

pub(crate) async fn delete_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    authorize(&state, &headers, None)?;
    let runtime = state.runtime(&id).await;
    if runtime.busy.load(Ordering::SeqCst) {
        return Err(StatusCode::CONFLICT);
    }
    state.store.delete(&id).map_err(not_found)?;
    state.forget_runtime(&id).await;
    state.forget_session_summary(&id).await;
    // Tell attached shells to drop the row without a full refresh.
    let _ = state.feed.send(json!({ "removed": id }));
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn list_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let sessions = state
        .session_summaries()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({"sessions": sessions})))
}

pub(crate) async fn get_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let session = state.store.open(&id).map_err(not_found)?;
    let mut usage = Usage::default();
    let mut last_input_tokens = 0;
    let mut steps = 0_u64;
    let mut llm_ms = 0_u64;
    for event in &session.events {
        if let dshr_session::SessionEvent::AssistantMessage {
            usage: event_usage,
            latency_ms,
            ..
        } = event
        {
            usage.merge(*event_usage);
            last_input_tokens = event_usage.input_tokens;
            steps += 1;
            llm_ms = llm_ms.saturating_add(latency_ms.unwrap_or(0));
        }
    }
    Ok(Json(json!({
        "session": session.header,
        "messages": session.derive_messages(),
        "usage": {
            "input_tokens": usage.input_tokens,
            "output_tokens": usage.output_tokens,
            "cache_creation_input_tokens": usage.cache_creation_input_tokens,
            "cache_read_input_tokens": usage.cache_read_input_tokens,
            "last_input_tokens": last_input_tokens,
            "steps": steps,
            "llm_ms": llm_ms,
        },
    })))
}

pub(crate) async fn internal_agents(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    auth::internal_token_matches(&state, &headers)?;
    let (agents, revision) = state.agents.snapshot();
    Ok(Json(json!({ "agents": agents, "revision": revision })))
}

/// C1.1: one snapshot of dshr sessions for a plugin host half.
///
/// The sidecar builds `sessions`/`sessionProjections` services from this
/// payload; only recent sessions and usage fields are sent — prompts and
/// message content stay on the server.
pub(crate) async fn internal_session_snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    auth::internal_token_matches(&state, &headers)?;
    let summaries = state
        .session_summaries()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let store = Arc::clone(&state.store);
    let sessions = tokio::task::spawn_blocking(move || {
        summaries
            .iter()
            .take(50)
            .filter_map(|summary| {
                store
                    .open(summary.id.as_str())
                    .ok()
                    .map(|session| session_summary_entry(&session))
            })
            .collect::<Vec<Value>>()
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "sessions": sessions })))
}

/// C5.3: one session entry in the internal snapshot shape.
fn session_summary_entry(session: &dshr_session::Session) -> Value {
    let mut usage_events = Vec::new();
    let mut llm_ms = 0_u64;
    let mut turns_detail: Vec<Value> = Vec::new();
    for event in &session.events {
        if let dshr_session::SessionEvent::AssistantMessage {
            seq,
            at,
            turn,
            usage,
            latency_ms,
            ..
        } = event
        {
            let latency = latency_ms.unwrap_or(0);
            llm_ms = llm_ms.saturating_add(latency);
            usage_events.push(json!({
                "seq": seq,
                "at": at,
                "turn": turn.as_str(),
                "input_tokens": usage.input_tokens,
                "output_tokens": usage.output_tokens,
                "cache_creation_input_tokens": usage.cache_creation_input_tokens,
                "cache_read_input_tokens": usage.cache_read_input_tokens,
                "latency_ms": latency,
            }));
            // C5.4b: per-turn history, so projections do not lose the turn
            // boundaries when several steps belong to one turn.
            let key = turn.as_str();
            match turns_detail
                .iter_mut()
                .find(|entry| entry["turn"].as_str() == Some(key))
            {
                Some(entry) => {
                    entry["steps"] = json!(entry["steps"].as_u64().unwrap_or(0) + 1);
                    entry["llm_ms"] = json!(entry["llm_ms"].as_u64().unwrap_or(0) + latency);
                    entry["input_tokens"] =
                        json!(entry["input_tokens"].as_u64().unwrap_or(0) + usage.input_tokens);
                    entry["output_tokens"] =
                        json!(entry["output_tokens"].as_u64().unwrap_or(0) + usage.output_tokens);
                }
                None => turns_detail.push(json!({
                    "turn": key,
                    "steps": 1,
                    "llm_ms": latency,
                    "input_tokens": usage.input_tokens,
                    "output_tokens": usage.output_tokens,
                })),
            }
        }
    }
    json!({
        "id": session.header.id.as_str(),
        "title": session.header.title,
        "created_at": session.header.created_at,
        "model": session.header.model,
        "turns": session.turn_count(),
        "steps": usage_events.len(),
        "llm_ms": llm_ms,
        "turns_detail": turns_detail,
        "usage_events": usage_events,
    })
}

/// C5.3: pushes the current summary of one session to every listener.
///
/// Called after a session is created, renamed or finishes a turn, so the
/// internal feed carries the same shape as the snapshot and the sidecar can
/// apply it incrementally.
pub(crate) async fn publish_session(state: &AppState, id: &str) {
    let store = Arc::clone(&state.store);
    let id = id.to_owned();
    let Ok(Some((summary, entry))) = tokio::task::spawn_blocking(move || {
        let session = store.open(&id).ok()?;
        Some((session.summary(), session_summary_entry(&session)))
    })
    .await
    else {
        return;
    };
    state.cache_session(summary).await;
    let _ = state
        .feed
        .send(json!({"type": "session", "session": entry}));
}

/// C5.5: service calls from a plugin host half carry the per-run internal token
/// instead of the user's bearer token.
/// C5.3: live internal session feed (SSE).
///
/// Same token as the snapshot; `resync` is emitted when a listener fell behind,
/// so it can hydrate again instead of losing updates silently.
pub(crate) async fn internal_session_events(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    auth::internal_token_matches(&state, &headers)?;
    Ok(Sse::new(session_feed_stream(state.feed.subscribe())).keep_alive(KeepAlive::default()))
}

/// C5.4: the same feed for the shell, under the ordinary bearer token.
pub(crate) async fn session_feed(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    authorize(&state, &headers, query.get("token").map(String::as_str))?;
    Ok(Sse::new(session_feed_stream(state.feed.subscribe())).keep_alive(KeepAlive::default()))
}

/// Models-page live feed: `providers` snapshots, `apply_error` diagnostics and
/// a `resync` marker when a slow listener missed events.
pub(crate) async fn provider_events_feed(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    authorize(&state, &headers, query.get("token").map(String::as_str))?;
    Ok(
        Sse::new(provider_feed_stream(state.provider_events.subscribe()))
            .keep_alive(KeepAlive::default()),
    )
}

fn provider_feed_stream(
    mut receiver: broadcast::Receiver<Value>,
) -> impl futures_util::Stream<Item = Result<Event, Infallible>> {
    async_stream::stream! {
        loop {
            match receiver.recv().await {
                Ok(value) => {
                    let name = value
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("providers");
                    yield Ok(Event::default().event(name).data(value.to_string()));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    yield Ok(Event::default().event("resync").data("{\"reason\":\"lagged\"}"));
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
}

/// One stream shape for both feeds: `session` frames plus a `resync` marker when
/// a slow listener missed events, so it can hydrate again.
fn session_feed_stream(
    mut receiver: broadcast::Receiver<Value>,
) -> impl futures_util::Stream<Item = Result<Event, Infallible>> {
    async_stream::stream! {
        loop {
            match receiver.recv().await {
                Ok(value) => {
                    yield Ok(Event::default().event("session").data(value.to_string()));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    yield Ok(Event::default().event("resync").data("{\"reason\":\"lagged\"}"));
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
}
