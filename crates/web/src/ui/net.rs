//! Shell networking and local storage: the SSE feeds, the token/draft storage
//! and the small HTTP helpers every request goes through.

use std::cell::RefCell;

use gloo_net::http::{Request, RequestBuilder};
use leptos::prelude::*;
use serde::de::DeserializeOwned;
use serde_json::Value;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use wasm_bindgen_futures::spawn_local;
use web_sys::{EventSource, MessageEvent};

use crate::ui::api::{SessionSummary, SessionsResponse};

pub(crate) type FeedListener = Closure<dyn FnMut(MessageEvent)>;
pub(crate) type EventSourceListener = (EventSource, FeedListener);

thread_local! {
    pub(crate) static SOURCE: RefCell<Option<EventSourceListener>> = const { RefCell::new(None) };
    /// Window listener that mediates between the shell and the plugin iframe.
    /// Kept alive for the whole page, because the frame is recreated per panel.
    pub(crate) static PANEL_LISTENER: RefCell<Option<FeedListener>> = const { RefCell::new(None) };
    /// Sidebar session feed (C5.4): one SSE connection per page, with its
    /// listeners kept alive next to the `EventSource`.
    static SESSION_FEED: RefCell<Option<(EventSource, FeedListener, FeedListener)>> =
        const { RefCell::new(None) };
}

pub(crate) fn close_events() {
    SOURCE.with(|slot| {
        if let Some((source, _)) = slot.borrow_mut().take() {
            source.close();
        }
    });
}

pub(crate) fn initial_panel() -> Option<String> {
    web_sys::window()
        .and_then(|window| window.location().search().ok())
        .and_then(|search| web_sys::UrlSearchParams::new_with_str(&search).ok())
        .and_then(|params| params.get("plugin"))
        .filter(|name| !name.trim().is_empty())
}

pub(crate) fn initial_token() -> String {
    if let Some(window) = web_sys::window()
        && let Ok(search) = window.location().search()
        && let Ok(params) = web_sys::UrlSearchParams::new_with_str(&search)
        && let Some(token) = params.get("token")
    {
        let token = token.trim().to_owned();
        store_token(&token);
        return token;
    }
    stored_token()
}

/// Merges one live session summary into the sidebar list.
///
/// A known id is replaced in place (title/turns/usage change over time); a new
/// one is inserted newest-first so the list follows the journal, not the poll.
pub(crate) fn merge_session_summary(sessions: &mut Vec<SessionSummary>, incoming: SessionSummary) {
    if let Some(existing) = sessions
        .iter_mut()
        .find(|session| session.id == incoming.id)
    {
        *existing = incoming;
        return;
    }
    let index = sessions
        .iter()
        .position(|session| session.created_at < incoming.created_at)
        .unwrap_or(sessions.len());
    sessions.insert(index, incoming);
}

/// One `session` feed frame (`{"type":"session","session":{...}}`).
pub(crate) fn parse_session_feed(data: &str) -> Option<SessionSummary> {
    let value: Value = serde_json::from_str(data).ok()?;
    if value["type"].as_str() != Some("session") {
        return None;
    }
    serde_json::from_value(value["session"].clone()).ok()
}

/// Add the token query only when the shell has an explicit token. Loopback
/// shells authenticate their EventSource with the same-origin session cookie.
pub(crate) fn events_url(path: &str, token: &str) -> String {
    if token.trim().is_empty() {
        path.to_owned()
    } else {
        format!(
            "{path}?token={}",
            js_sys::encode_uri_component(token)
        )
    }
}

/// Live sidebar: the server pushes one `session` frame per created, renamed or
/// finished session, and `resync` when the shell fell behind.
pub(crate) fn connect_session_feed(token: String, sessions: RwSignal<Vec<SessionSummary>>) {
    let url = events_url("/v1/sessions/events", &token);
    let Ok(source) = EventSource::new(&url) else {
        return;
    };
    let on_session = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let Some(data) = event.data().as_string() else {
            return;
        };
        if let Ok(value) = serde_json::from_str::<Value>(&data)
            && let Some(removed) = value["removed"].as_str()
        {
            sessions.update(|list| list.retain(|session| session.id != removed));
            return;
        }
        if let Some(summary) = parse_session_feed(&data) {
            sessions.update(|list| merge_session_summary(list, summary));
        }
    });
    let token_resync = token.clone();
    let on_resync = Closure::<dyn FnMut(MessageEvent)>::new(move |_event: MessageEvent| {
        let token = token_resync.clone();
        spawn_local(async move {
            if let Ok(data) = get_json::<SessionsResponse>("/v1/sessions", &token).await {
                sessions.set(data.sessions);
            }
        });
    });
    let _ = source.add_event_listener_with_callback("session", on_session.as_ref().unchecked_ref());
    let _ = source.add_event_listener_with_callback("resync", on_resync.as_ref().unchecked_ref());
    SESSION_FEED.with(|slot| {
        *slot.borrow_mut() = Some((source, on_session, on_resync));
    });
}

pub(crate) const DRAFT_PREFIX: &str = "dshr-draft:";

pub(crate) fn draft_key(session: &str) -> String {
    format!("{DRAFT_PREFIX}{session}")
}

pub(crate) fn load_draft(session: &str) -> String {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(&draft_key(session)).ok().flatten())
        .unwrap_or_default()
}

pub(crate) fn save_draft(session: &str, text: &str) {
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return;
    };
    let key = draft_key(session);
    if text.is_empty() {
        let _ = storage.remove_item(&key);
    } else {
        let _ = storage.set_item(&key, text);
    }
}

pub(crate) fn clear_draft(session: &str) {
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.remove_item(&draft_key(session));
    }
}

pub(crate) fn stored_token() -> String {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item("dshr-token").ok().flatten())
        .unwrap_or_default()
}

pub(crate) fn store_token(token: &str) {
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.set_item("dshr-token", token);
    }
}

/// Add the bearer header only for an explicit token. A loopback server
/// authenticates the same-origin shell with its HttpOnly cookie instead.
pub(crate) fn with_auth(request: RequestBuilder, token: &str) -> RequestBuilder {
    if token.trim().is_empty() {
        request
    } else {
        request.header("Authorization", &format!("Bearer {token}"))
    }
}

pub(crate) async fn get_json<T: DeserializeOwned>(path: &str, token: &str) -> Result<T, String> {
    let response = with_auth(Request::get(path), token)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!(
            "HTTP {}: {}",
            response.status(),
            response.status_text()
        ));
    }
    response
        .json::<T>()
        .await
        .map_err(|error| error.to_string())
}

pub(crate) async fn post_json<T: DeserializeOwned>(
    path: &str,
    token: &str,
    body: &Value,
) -> Result<T, String> {
    let response = with_auth(Request::post(path), token)
        .header("Content-Type", "application/json")
        .json(body)
        .map_err(|error| error.to_string())?
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!(
            "HTTP {}: {}",
            response.status(),
            response.status_text()
        ));
    }
    response
        .json::<T>()
        .await
        .map_err(|error| error.to_string())
}

pub(crate) async fn put_json<T: DeserializeOwned>(
    path: &str,
    token: &str,
    body: &Value,
) -> Result<T, String> {
    let response = with_auth(Request::put(path), token)
        .header("Content-Type", "application/json")
        .json(body)
        .map_err(|error| error.to_string())?
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!(
            "HTTP {}: {}",
            response.status(),
            response.status_text()
        ));
    }
    response
        .json::<T>()
        .await
        .map_err(|error| error.to_string())
}

pub(crate) async fn patch_json<T: DeserializeOwned>(
    path: &str,
    token: &str,
    body: &Value,
) -> Result<T, String> {
    let response = with_auth(Request::patch(path), token)
        .header("Content-Type", "application/json")
        .json(body)
        .map_err(|error| error.to_string())?
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!(
            "HTTP {}: {}",
            response.status(),
            response.status_text()
        ));
    }
    response
        .json::<T>()
        .await
        .map_err(|error| error.to_string())
}

pub(crate) async fn delete_request(path: &str, token: &str) -> Result<(), String> {
    let response = with_auth(Request::delete(path), token)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!(
            "HTTP {}: {}",
            response.status(),
            response.status_text()
        ));
    }
    Ok(())
}


const WORKSPACES_KEY: &str = "dshr.workspaces";
const ACTIVE_WORKSPACE_KEY: &str = "dshr.workspace";

pub(crate) fn load_workspaces() -> Vec<String> {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(WORKSPACES_KEY).ok().flatten())
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
}

pub(crate) fn store_workspaces(paths: &[String]) {
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return;
    };
    if let Ok(raw) = serde_json::to_string(paths) {
        let _ = storage.set_item(WORKSPACES_KEY, &raw);
    }
}

pub(crate) fn load_active_workspace() -> String {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(ACTIVE_WORKSPACE_KEY).ok().flatten())
        .unwrap_or_default()
}

pub(crate) fn store_active_workspace(path: &str) {
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        if path.is_empty() {
            let _ = storage.remove_item(ACTIVE_WORKSPACE_KEY);
        } else {
            let _ = storage.set_item(ACTIVE_WORKSPACE_KEY, path);
        }
    }
}

const CHAT_WIDTH_KEY: &str = "dshr.chat-width";

pub(crate) fn load_chat_width() -> i32 {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(CHAT_WIDTH_KEY).ok().flatten())
        .and_then(|value| value.parse().ok())
        .unwrap_or(920)
}

pub(crate) fn store_chat_width(width: i32) {
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.set_item(CHAT_WIDTH_KEY, &width.to_string());
    }
}
