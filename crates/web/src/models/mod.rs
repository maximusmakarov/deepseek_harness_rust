//! Models settings section (web UI).
//!
//! Native port of the React `ui-settings-models` section surface: the provider
//! directory (catalog + stored profiles), one editor card per provider, and a
//! model list with capacities and input types. Profiles are persisted by the
//! server in `<home>/models.yaml`; the revision returned with the snapshot is
//! sent back on every write so a stale card cannot overwrite a newer edit.

use gloo_net::http::Request;
use leptos::prelude::*;

use dshr_i18n::Lang;

use std::cell::RefCell;

use serde::Serialize;
use serde_json::{Value, json};
use wasm_bindgen::closure::Closure;
use web_sys::{EventSource, MessageEvent};

type FeedListener = Closure<dyn FnMut(MessageEvent)>;
type ProviderFeed = (EventSource, FeedListener, FeedListener, FeedListener);

thread_local! {
    /// One Models live feed per page; remounting the section replaces it.
    static MODELS_FEED: RefCell<Option<ProviderFeed>> = const { RefCell::new(None) };
}

mod draft;

pub(crate) use draft::*;

#[derive(Clone, Debug, Serialize)]
struct ActiveRequest {
    provider: String,
    model: String,
    /// Sent only when a level is selected, so an untouched selection keeps the
    /// provider default instead of pinning one.
    #[serde(skip_serializing_if = "Option::is_none")]
    reasoning_effort: Option<String>,
}

/// Levels the active model offers, in escalation order.
///
/// A model that declares nothing offers no control at all, and one that
/// declares a single level (`{off: off}`) has nothing to choose between.
fn offered_levels(levels: &[String]) -> Vec<String> {
    REASONING_LEVELS
        .iter()
        .filter(|level| levels.iter().any(|declared| declared == *level))
        .map(|level| (*level).to_owned())
        .collect()
}

/// A failed request with its HTTP status, so the page can tell a revision
/// conflict (`409`) from an ordinary validation or transport failure.
pub(crate) struct HttpFailure {
    pub status: u16,
    pub message: String,
}

pub(crate) async fn send_with_status(
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> Result<Value, HttpFailure> {
    let request = match method {
        "GET" => Request::get(path),
        "PUT" => Request::put(path),
        "DELETE" => Request::delete(path),
        "POST" => Request::post(path),
        _ => {
            return Err(HttpFailure {
                status: 0,
                message: format!("unsupported method {method}"),
            });
        }
    };
    let request = crate::with_auth(request, token);
    let response = match body {
        Some(body) => {
            request
                .header("Content-Type", "application/json")
                .json(body)
                .map_err(|error| HttpFailure {
                    status: 0,
                    message: error.to_string(),
                })?
                .send()
                .await
        }
        None => request.send().await,
    }
    .map_err(|error| HttpFailure {
        status: 0,
        message: error.to_string(),
    })?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if !(200..300).contains(&status) {
        let message = value["error"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("HTTP {status}"));
        return Err(HttpFailure { status, message });
    }
    Ok(value)
}

pub(crate) async fn send(
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> Result<Value, String> {
    send_with_status(method, path, token, body)
        .await
        .map_err(|failure| failure.message)
}

/// Surfaces `applied: false` from a write response without treating the saved
/// settings as lost.
fn set_apply_error(signal: &RwSignal<String>, answer: &Value) {
    if answer["applied"].as_bool() == Some(false) {
        signal.set(
            answer["apply_error"]
                .as_str()
                .filter(|message| !message.is_empty())
                .unwrap_or("the saved settings could not be applied")
                .to_owned(),
        );
    } else {
        signal.set(String::new());
    }
}

/// Owner props for `settings.models.provider-card`.
///
/// `settingsNs` is the route and `settingsPath` is empty for a row owned by
/// the configurable-provider directory; `entryKey` uses the same route, so one
/// registration receives every card of the routes it names.
fn provider_card_owner(row: &ProviderRow) -> Value {
    json!({
        "provider": {
            "id": row.id,
            "displayName": row.display_name,
            "protocol": row.protocol,
            "settingsNs": row.id,
            "settingsPath": [],
            "active": row.active,
            "declared": row.declared,
            "defaultBaseURL": row.effective_base_url,
            "baseURLEnv": row.base_url_env,
        },
        "configured": row.configured,
        "keyConfigured": row.credential_configured.unwrap_or(false),
    })
}

fn credential_dot(row: &ProviderRow, lang: Lang) -> (&'static str, &'static str) {
    let labels = lang.models_labels();
    match row.credential_configured {
        Some(true) => ("models-dot ok", labels.key_configured),
        Some(false) => ("models-dot missing", labels.no_key_in_environment),
        None => ("models-dot unknown", labels.no_key_for_route),
    }
}

fn protocol_label(protocol: &str, lang: Lang) -> &'static str {
    let labels = lang.models_labels();
    match protocol {
        "anthropic-messages" => labels.anthropic_messages,
        "openai-chat" => labels.openai_chat_completions,
        _ => labels.custom_protocol,
    }
}

/// Variables the runtime falls back to after the effective key reference.
///
/// Mirrors `provider_router::read_secret`: the hint only promises variables the
/// adapter actually reads, and hides the reference already shown above it.
fn fallback_env(protocol: &str, reference: &str) -> Vec<&'static str> {
    let candidates: &[&'static str] = match protocol {
        "anthropic-messages" => &["DEEPSEEK_API_KEY", "DSH_DEEPSEEK_TOKEN"],
        "openai-chat" => &["OPENAI_API_KEY", "ROUTERAI_API_KEY"],
        _ => &[],
    };
    candidates
        .iter()
        .copied()
        .filter(|name| *name != reference)
        .collect()
}

/// Applies a live snapshot without moving the revision backwards.
///
/// The model document and the credentials document have separate revisions, so
/// a newer credentials state must be accepted even when the profile revision is
/// unchanged. The open editor draft lives in another signal and is untouched.
fn merge_snapshot(
    current: Option<ModelsSnapshot>,
    incoming: ModelsSnapshot,
) -> Option<ModelsSnapshot> {
    match current {
        Some(current)
            if (incoming.revision, incoming.credentials_revision)
                < (current.revision, current.credentials_revision) =>
        {
            Some(current)
        }
        _ => Some(incoming),
    }
}

/// One `providers` feed frame: `{"type":"providers","snapshot":{...}}`.
fn parse_provider_snapshot(data: &str) -> Option<ModelsSnapshot> {
    let value: Value = serde_json::from_str(data).ok()?;
    if value["type"].as_str() != Some("providers") {
        return None;
    }
    serde_json::from_value(value["snapshot"].clone()).ok()
}

/// The conventional key reference for a route: `<ROUTE>_API_KEY`.
fn derive_key_ref(route: &str) -> String {
    let mut name: String = route
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_uppercase()
            } else {
                '_'
            }
        })
        .collect();
    name.push_str("_API_KEY");
    name
}

fn event_target_open(event: &web_sys::Event) -> bool {
    use wasm_bindgen::JsCast;
    event
        .target()
        .and_then(|target| target.dyn_into::<web_sys::HtmlDetailsElement>().ok())
        .is_some_and(|details| details.open())
}

/// Moves one model row, keeping every draft field with it.
fn move_model(models: &mut Vec<ModelDraft>, from: usize, to: usize) {
    if from >= models.len() || to >= models.len() || from == to {
        return;
    }
    let model = models.remove(from);
    models.insert(to, model);
}

fn valid_route(route: &str) -> bool {
    !route.is_empty()
        && route.len() <= 64
        && route.starts_with(|ch: char| ch.is_ascii_lowercase())
        && route
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        && !route.ends_with('-')
}

/// Mirrors `credentials::valid_api_key` on the server: printable ASCII, and
/// not a pasted `NAME=value` line or a quote-wrapped value.
pub(crate) fn valid_api_key(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 4096 {
        return false;
    }
    if !value.chars().all(|ch| ('!'..='~').contains(&ch)) {
        return false;
    }
    let env_assignment = value.split_once('=').is_some_and(|(name, _)| {
        let mut chars = name.chars();
        chars
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
            && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
    });
    if env_assignment {
        return false;
    }
    let count = value.chars().count();
    let first = value.chars().next().unwrap_or_default();
    let last = value.chars().next_back().unwrap_or_default();
    !(count >= 2 && matches!(first, '"' | '\'') && first == last)
}

mod editor_panel;
mod retry_editor;
mod view;

pub use view::ModelsSettings;

#[cfg(test)]
mod tests;
