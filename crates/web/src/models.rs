//! Models settings section (web UI).
//!
//! Native port of the React `ui-settings-models` section surface: the provider
//! directory (catalog + stored profiles), one editor card per provider, and a
//! model list with capacities and input types. Profiles are persisted by the
//! server in `<home>/models.yaml`; the revision returned with the snapshot is
//! sent back on every write so a stale card cannot overwrite a newer edit.

use gloo_net::http::Request;
use leptos::prelude::*;

use dshr_i18n::{Lang, ModelsLabels};

use crate::SlotRegion;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use wasm_bindgen_futures::spawn_local;
use web_sys::{EventSource, MessageEvent};

type FeedListener = Closure<dyn FnMut(MessageEvent)>;
type ProviderFeed = (EventSource, FeedListener, FeedListener, FeedListener);

thread_local! {
    /// One Models live feed per page; remounting the section replaces it.
    static MODELS_FEED: RefCell<Option<ProviderFeed>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct ActiveSelection {
    #[serde(default)]
    provider: String,
    #[serde(default)]
    model: String,
    /// The stored level; absent means the provider's own default.
    #[serde(default)]
    reasoning_effort: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct CatalogModel {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    input: Vec<String>,
    /// Levels the catalog offers for this model, in escalation order.
    #[serde(default)]
    reasoning_levels: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct CatalogEntry {
    #[serde(default)]
    id: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    protocol: String,
    #[serde(default)]
    default_base_url: Option<String>,
    #[serde(default)]
    api_key_env: Option<String>,
    #[serde(default)]
    account: bool,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    models: Vec<CatalogModel>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct ModelInfo {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    context_window: Option<u64>,
    #[serde(default)]
    max_tokens: Option<u32>,
    #[serde(default)]
    input: Vec<String>,
    /// Input types the catalog declares for a model whose profile leaves the
    /// field empty; the editor shows these as the inherited checkboxes.
    #[serde(default)]
    input_default: Vec<String>,
    #[serde(default)]
    reasoning_efforts: Option<Value>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct ProviderRow {
    #[serde(default)]
    id: String,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    protocol: String,
    #[serde(default)]
    configured: bool,
    #[serde(default)]
    removable: bool,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    effective_base_url: Option<String>,
    #[serde(default)]
    base_url_env: Vec<String>,
    #[serde(default)]
    api_key_env: Option<String>,
    /// Reference the row's key would be written to, with its provenance.
    #[serde(default)]
    key_reference: String,
    #[serde(default)]
    key_reference_source: String,
    /// Variables the runtime tries after the effective key reference.
    #[serde(default)]
    key_env_fallbacks: Vec<String>,
    /// The variable a missing key names, when the reference is confirmed absent.
    #[serde(default)]
    missing_variable: Option<String>,
    #[serde(default)]
    credential_configured: Option<bool>,
    #[serde(default)]
    credential_masked: Option<String>,
    #[serde(default)]
    credential_source: Option<String>,
    #[serde(default)]
    account: bool,
    #[serde(default)]
    signed_in: bool,
    #[serde(default)]
    usable: bool,
    #[serde(default)]
    declared: bool,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    models: Vec<ModelInfo>,
    #[serde(default)]
    models_from_profile: bool,
    #[serde(default)]
    retry: Option<Value>,
    #[serde(default)]
    editable: bool,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct ModelsSnapshot {
    #[serde(default)]
    revision: u64,
    #[serde(default)]
    writable: bool,
    #[serde(default)]
    active: ActiveSelection,
    #[serde(default)]
    catalog: Vec<CatalogEntry>,
    #[serde(default)]
    providers: Vec<ProviderRow>,
    #[serde(default)]
    note: String,
    #[serde(default)]
    credentials_revision: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct DiscoveredModel {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    context_window: Option<u64>,
    #[serde(default)]
    max_tokens: Option<u64>,
    #[serde(default)]
    input: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct DiscoverResponse {
    #[serde(default)]
    models: Vec<DiscoveredModel>,
}

/// A destructive action waiting for the modal confirmation.
#[derive(Clone, Debug, PartialEq)]
enum ConfirmAction {
    Provider {
        route: String,
        name: String,
    },
    Model {
        name: String,
        index: usize,
        model_id: String,
    },
}

/// Input types a profile can declare; `ModelDraft.input: None` means the
/// catalog's default applies.
#[derive(Clone, Copy, Debug, PartialEq)]
struct InputTypes {
    text: bool,
    image: bool,
}

impl InputTypes {
    fn from_names(names: &[String]) -> Self {
        Self {
            text: names.iter().any(|name| name == "text"),
            image: names.iter().any(|name| name == "image"),
        }
    }

    fn names(self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.text {
            names.push("text");
        }
        if self.image {
            names.push("image");
        }
        names
    }

    fn empty(self) -> bool {
        !self.text && !self.image
    }
}

/// Stable local identity for a model row, so reordering and delete keep the
/// row's expanded state without relying on its (editable) id.
static NEXT_MODEL_KEY: AtomicU64 = AtomicU64::new(1);

fn next_model_key() -> u64 {
    NEXT_MODEL_KEY.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Debug, PartialEq)]
struct ModelDraft {
    key: u64,
    id: String,
    name: String,
    context_window: String,
    max_tokens: String,
    input: Option<InputTypes>,
    input_default: Vec<String>,
    reasoning_efforts: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
struct ProviderDraft {
    id: String,
    display_name: String,
    protocol: String,
    base_url: String,
    api_key_env: String,
    /// Where the effective key reference came from (`profile`/`catalog`/`derived`).
    key_reference_source: String,
    models: Vec<ModelDraft>,
    retry: Option<RetryDraft>,
    api_key: String,
    api_key_saved: bool,
    /// Backspace/Delete on a saved key stages removal until Save.
    api_key_removal: bool,
    api_key_mask: Option<String>,
    api_key_source: Option<String>,
    /// The variable a confirmed-missing reference names, if any.
    missing_variable: Option<String>,
    configured: bool,
    /// A brand-new draft the user is creating (id editable, required fields).
    custom: bool,
    /// A route outside the catalog (display name/protocol editable, no catalog
    /// defaults to restore).
    declared: bool,
    account: bool,
    default_base_url: Option<String>,
    default_api_key_env: Option<String>,
}

impl ProviderDraft {
    fn from_row(row: &ProviderRow, catalog: Option<&CatalogEntry>) -> Self {
        Self {
            id: row.id.clone(),
            display_name: row.display_name.clone(),
            protocol: row.protocol.clone(),
            base_url: row.base_url.clone().unwrap_or_default(),
            api_key_env: row.api_key_env.clone().unwrap_or_default(),
            key_reference_source: row.key_reference_source.clone(),
            models: row.models.iter().map(model_draft).collect(),
            retry: row.retry.as_ref().and_then(RetryDraft::from_value),
            api_key: String::new(),
            api_key_saved: row.credential_configured == Some(true),
            api_key_removal: false,
            api_key_mask: row.credential_masked.clone(),
            api_key_source: row.credential_source.clone(),
            missing_variable: row.missing_variable.clone(),
            configured: row.configured,
            custom: false,
            declared: row.declared,
            account: row.account,
            default_base_url: catalog
                .and_then(|entry| entry.default_base_url.clone())
                .or_else(|| row.effective_base_url.clone()),
            default_api_key_env: catalog
                .and_then(|entry| entry.api_key_env.clone())
                .or_else(|| row.api_key_env.clone()),
        }
    }

    fn from_catalog(entry: &CatalogEntry) -> Self {
        Self {
            id: entry.id.clone(),
            display_name: entry.display_name.clone(),
            protocol: entry.protocol.clone(),
            base_url: String::new(),
            api_key_env: entry.api_key_env.clone().unwrap_or_default(),
            key_reference_source: "catalog".into(),
            retry: None,
            api_key: String::new(),
            api_key_saved: false,
            api_key_removal: false,
            api_key_mask: None,
            api_key_source: None,
            missing_variable: None,
            models: entry
                .models
                .iter()
                .map(|model| ModelDraft {
                    key: next_model_key(),
                    id: model.id.clone(),
                    name: model.name.clone(),
                    context_window: String::new(),
                    max_tokens: String::new(),
                    input: None,
                    input_default: model.input.clone(),
                    reasoning_efforts: catalog_efforts(&model.reasoning_levels),
                })
                .collect(),
            configured: false,
            custom: false,
            declared: false,
            account: entry.account,
            default_base_url: entry.default_base_url.clone(),
            default_api_key_env: entry.api_key_env.clone(),
        }
    }

    fn new_custom() -> Self {
        Self {
            id: String::new(),
            display_name: String::new(),
            protocol: "openai-chat".into(),
            base_url: String::new(),
            api_key_env: String::new(),
            key_reference_source: "derived".into(),
            models: Vec::new(),
            retry: None,
            api_key: String::new(),
            api_key_saved: false,
            api_key_removal: false,
            api_key_mask: None,
            api_key_source: None,
            missing_variable: None,
            configured: false,
            custom: true,
            declared: true,
            account: false,
            default_base_url: None,
            default_api_key_env: None,
        }
    }
}

/// Levels the adapters accept, in escalation order.
const REASONING_LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

/// A catalog model's levels as a declaration: absent when it lists none.
///
/// The levels the catalog does not list are written as `null`, otherwise the
/// standard levels the config layer supports by default would widen the
/// choice (the DeepSeek endpoint takes `off`/`low`/`high`/`max` only).
fn catalog_efforts(levels: &[String]) -> Option<Value> {
    (!levels.is_empty()).then(|| {
        Value::Object(
            REASONING_LEVELS
                .iter()
                .map(|level| {
                    let value = levels
                        .iter()
                        .any(|declared| declared == level)
                        .then(|| Value::String((*level).to_owned()));
                    ((*level).to_owned(), value.unwrap_or(Value::Null))
                })
                .collect(),
        )
    })
}

/// The level -> value rows of a model's reasoning declaration.
fn reasoning_entries(value: &Option<Value>) -> Vec<(String, String)> {
    match value {
        Some(Value::Object(map)) => map
            .iter()
            .filter_map(|(level, value)| {
                value
                    .as_str()
                    .map(|value| (level.clone(), value.to_owned()))
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn reasoning_object(entries: &[(String, String)]) -> Value {
    reasoning_object_with(entries, &None)
}

/// Rebuilds the declaration from the editor rows, keeping the levels the
/// profile marks unsupported (`null`): the editor does not render them, so
/// rewriting the map from its rows alone would silently re-enable them.
fn reasoning_object_with(entries: &[(String, String)], original: &Option<Value>) -> Value {
    let mut map = serde_json::Map::new();
    if let Some(Value::Object(existing)) = original {
        for (level, value) in existing {
            if value.is_null() {
                map.insert(level.clone(), Value::Null);
            }
        }
    }
    for (level, value) in entries {
        map.insert(level.clone(), Value::String(value.clone()));
    }
    Value::Object(map)
}

/// Reasoning rows in escalation order; the stored map is sorted by key, so the
/// editor imposes the order the model picker uses.
fn ordered_reasoning_entries(value: &Option<Value>) -> Vec<(String, String)> {
    let mut rows = reasoning_entries(value);
    rows.sort_by_key(|(level, _)| {
        REASONING_LEVELS
            .iter()
            .position(|candidate| candidate == level)
            .unwrap_or(REASONING_LEVELS.len())
    });
    rows
}

/// The value a reasoning row keeps after its level changed.
///
/// A value still spelled as the old level follows the new level; a custom
/// value survives only between two thinking levels (not to or from `off`).
fn reasoning_value_after_change(old_level: &str, old_value: &str, new_level: &str) -> String {
    if old_level == "off" || new_level == "off" || old_value == old_level {
        new_level.to_owned()
    } else {
        old_value.to_owned()
    }
}

/// The input types a row shows, falling back to the catalog declaration and
/// then to text.
fn display_input(model: &ModelDraft) -> InputTypes {
    model.input.unwrap_or_else(|| {
        if model.input_default.is_empty() {
            InputTypes {
                text: true,
                image: false,
            }
        } else {
            InputTypes::from_names(&model.input_default)
        }
    })
}

fn reasoning_enabled(value: &Option<Value>) -> bool {
    matches!(value, Some(Value::Object(_)))
}

/// Levels to declare when reasoning is switched on.
///
/// The catalog knows which levels a model accepts; the generic default would
/// offer `medium` for a DeepSeek model, which its endpoint rejects, and hide
/// `max`, which it accepts. A model the catalog does not describe keeps the
/// generic default, because its vocabulary is unknown.
fn reasoning_seed(snapshot: Option<&ModelsSnapshot>, route: &str, model: &str) -> Value {
    snapshot
        .and_then(|snapshot| snapshot.catalog.iter().find(|entry| entry.id == route))
        .and_then(|entry| entry.models.iter().find(|entry| entry.id == model))
        .and_then(|entry| catalog_efforts(&entry.reasoning_levels))
        .unwrap_or_else(reasoning_default)
}

/// The upstream starting point when the switch turns on.
fn reasoning_default() -> Value {
    reasoning_object(&[
        ("off".into(), "off".into()),
        ("low".into(), "low".into()),
        ("medium".into(), "medium".into()),
        ("high".into(), "high".into()),
    ])
}

/// First-run notice version this UI asks the server to acknowledge.
pub(crate) const WELCOME_VERSION: u32 = 1;

/// Failure-code choices, in DSH's order; the wire value stays here and the
/// display label comes from the shared string table.
const RETRY_CODE_CHOICES: [&str; 8] = [
    "EMPTY_RESPONSE",
    "RATE_LIMIT",
    "SERVER",
    "TIMEOUT",
    "TRANSPORT",
    "STREAM_CLOSED",
    "MALFORMED_RESPONSE",
    "QUOTA",
];

fn retry_code_label(code: &str, labels: &ModelsLabels) -> &'static str {
    match code {
        "EMPTY_RESPONSE" => labels.err_empty_response,
        "RATE_LIMIT" => labels.err_rate_limited,
        "SERVER" => labels.err_server_error,
        "TIMEOUT" => labels.err_timeout,
        "TRANSPORT" => labels.err_transport,
        "STREAM_CLOSED" => labels.err_stream_closed,
        "MALFORMED_RESPONSE" => labels.err_malformed_response,
        _ => labels.err_quota,
    }
}

const RETRY_DEFAULT_CODES: [&str; 5] = [
    "EMPTY_RESPONSE",
    "RATE_LIMIT",
    "SERVER",
    "TIMEOUT",
    "TRANSPORT",
];

/// The editor's retry draft; every numeric field is text so an empty field can
/// keep the inherited default.
#[derive(Clone, Debug, PartialEq)]
struct RetryDraft {
    mode: String,
    /// `None` keeps the adapter's inherited value; an empty string is invalid
    /// text the user is still typing and is judged when saving.
    max_retries: Option<String>,
    /// `None` inherits the five transient codes.
    codes: Option<Vec<String>>,
    initial_delay: Option<String>,
    max_delay: Option<String>,
    jitter: Option<String>,
}

/// The adapter defaults the page shows as placeholders and keeps inherited.
const RETRY_INHERITED_MODE: &str = "normal";
const RETRY_INHERITED_MAX_RETRIES: u32 = 5;
const RETRY_INHERITED_INITIAL_DELAY: u64 = 500;
const RETRY_INHERITED_MAX_DELAY: u64 = 10_000;
const RETRY_INHERITED_JITTER: f64 = 0.1;

impl RetryDraft {
    fn new(mode: &str) -> Self {
        Self {
            mode: mode.to_owned(),
            max_retries: None,
            codes: None,
            initial_delay: None,
            max_delay: None,
            jitter: None,
        }
    }

    fn from_value(value: &Value) -> Option<Self> {
        let mode = value["mode"].as_str().unwrap_or(RETRY_INHERITED_MODE);
        if mode != "normal" && mode != "always" {
            return None;
        }
        let backoff = &value["backoff"];
        Some(Self {
            mode: mode.to_owned(),
            max_retries: number_text(&value["max_retries"]),
            codes: value["retryable_codes"].as_array().map(|codes| {
                codes
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            }),
            initial_delay: number_text(&backoff["initial_delay_ms"]),
            max_delay: number_text(&backoff["max_delay_ms"]),
            jitter: backoff["jitter_ratio"]
                .as_f64()
                .map(|value| value.to_string()),
        })
    }

    /// Whether the draft would write the inherited policy back unchanged.
    fn is_inherited(&self) -> bool {
        self.mode == RETRY_INHERITED_MODE
            && self.max_retries.is_none()
            && self.codes.is_none()
            && self.initial_delay.is_none()
            && self.max_delay.is_none()
            && self.jitter.is_none()
    }

    /// The codes the picker shows checked, inherited ones included.
    fn effective_codes(&self) -> Vec<String> {
        self.codes.clone().unwrap_or_else(|| {
            RETRY_DEFAULT_CODES
                .iter()
                .map(|code| (*code).to_owned())
                .collect()
        })
    }

    /// The values the placeholders show and validation falls back to.
    fn effective(&self) -> RetryEffective {
        RetryEffective {
            max_retries: self
                .max_retries
                .as_deref()
                .and_then(parse_optional_u32)
                .unwrap_or(RETRY_INHERITED_MAX_RETRIES),
            initial_delay: self
                .initial_delay
                .as_deref()
                .and_then(parse_optional_u64)
                .unwrap_or(RETRY_INHERITED_INITIAL_DELAY),
            max_delay: self
                .max_delay
                .as_deref()
                .and_then(parse_optional_u64)
                .unwrap_or(RETRY_INHERITED_MAX_DELAY),
            jitter: self
                .jitter
                .as_deref()
                .and_then(parse_optional_f64)
                .unwrap_or(RETRY_INHERITED_JITTER),
            codes: self.effective_codes(),
        }
    }
}

struct RetryEffective {
    max_retries: u32,
    initial_delay: u64,
    max_delay: u64,
    jitter: f64,
    codes: Vec<String>,
}

fn number_text(value: &Value) -> Option<String> {
    value.as_u64().map(|value| value.to_string())
}

fn parse_optional_u64(value: &str) -> Option<u64> {
    value.trim().parse().ok()
}

fn parse_optional_u32(value: &str) -> Option<u32> {
    value.trim().parse().ok()
}

fn parse_optional_f64(value: &str) -> Option<f64> {
    value.trim().parse().ok()
}

/// Checks the retry draft against the bounds the adapter enforces. Empty fields
/// are inherited, not invalid.
fn retry_validation(draft: &RetryDraft, lang: Lang) -> Result<(), String> {
    let labels = lang.models_labels();
    if draft.mode != "normal" && draft.mode != "always" {
        return Err(labels.choose_retry_mode.into());
    }
    let effective = draft.effective();
    if effective.initial_delay == 0 || effective.max_delay == 0 {
        return Err(labels.retry_delays_positive.into());
    }
    if effective.initial_delay > effective.max_delay {
        return Err(labels.retry_initial_exceeds_max.into());
    }
    if !(0.0..=1.0).contains(&effective.jitter) {
        return Err(labels.retry_jitter_out_of_range.into());
    }
    if draft.mode == "normal" {
        if effective.codes.is_empty() {
            return Err(labels.select_retryable_code.into());
        }
        if let Some(value) = draft.max_retries.as_deref()
            && parse_optional_u32(value).is_none()
        {
            return Err(lang.models_whole_number(labels.maximum_retries));
        }
    }
    if let Some(field) = draft.initial_delay.as_deref()
        && parse_optional_u64(field).is_none()
    {
        return Err(lang.models_whole_number(labels.retry_initial_delay));
    }
    if let Some(field) = draft.max_delay.as_deref()
        && parse_optional_u64(field).is_none()
    {
        return Err(lang.models_whole_number(labels.retry_maximum_delay));
    }
    if let Some(value) = draft.jitter.as_deref()
        && parse_optional_f64(value).is_none()
    {
        return Err(labels.retry_jitter_not_number.into());
    }
    Ok(())
}

fn retry_body(draft: &RetryDraft, lang: Lang) -> Result<Value, String> {
    retry_validation(draft, lang)?;
    if draft.is_inherited() {
        return Ok(Value::Null);
    }
    let effective = draft.effective();
    let mut backoff = serde_json::Map::new();
    if draft.initial_delay.is_some() {
        backoff.insert("initial_delay_ms".into(), json!(effective.initial_delay));
    }
    if draft.max_delay.is_some() {
        backoff.insert("max_delay_ms".into(), json!(effective.max_delay));
    }
    if draft.jitter.is_some() {
        backoff.insert("jitter_ratio".into(), json!(effective.jitter));
    }
    let backoff = if backoff.is_empty() {
        Value::Null
    } else {
        Value::Object(backoff)
    };
    if draft.mode == "always" {
        return Ok(json!({
            "mode": "always",
            "max_retries": Value::Null,
            "retryable_codes": Value::Null,
            "backoff": backoff,
        }));
    }
    let mut body = serde_json::Map::new();
    body.insert("mode".into(), json!("normal"));
    if let Some(value) = draft.max_retries.as_deref() {
        body.insert(
            "max_retries".into(),
            json!(parse_optional_u32(value).unwrap_or(RETRY_INHERITED_MAX_RETRIES)),
        );
    }
    if let Some(codes) = &draft.codes {
        body.insert("retryable_codes".into(), json!(codes));
    }
    body.insert("backoff".into(), backoff);
    Ok(Value::Object(body))
}

/// Merge a discovery reply into the drafted model list: checked candidates are
/// appended when missing, unchecked candidates listed by the reply are removed,
/// and configured rows the reply does not list stay. A merge that would empty a
/// non-empty list is refused, since an empty list serves the whole catalog.
fn merge_discovered(
    models: &[ModelDraft],
    candidates: &[DiscoveredModel],
    selected: &std::collections::BTreeSet<String>,
    lang: Lang,
) -> Result<Vec<ModelDraft>, String> {
    let had_rows = !models.is_empty();
    let mut next = models.to_vec();
    for candidate in candidates {
        let present = next.iter().any(|model| model.id == candidate.id);
        if selected.contains(&candidate.id) {
            if !present {
                next.push(ModelDraft {
                    key: next_model_key(),
                    id: candidate.id.clone(),
                    name: candidate.name.clone(),
                    context_window: candidate
                        .context_window
                        .map(|value| value.to_string())
                        .unwrap_or_default(),
                    max_tokens: candidate
                        .max_tokens
                        .map(|value| value.to_string())
                        .unwrap_or_default(),
                    input: (!candidate.input.is_empty())
                        .then(|| InputTypes::from_names(&candidate.input)),
                    input_default: Vec::new(),
                    reasoning_efforts: None,
                });
            }
        } else if present {
            next.retain(|model| model.id != candidate.id);
        }
    }
    if next.is_empty() && had_rows {
        return Err(lang.models_labels().selection_empties_list.into());
    }
    Ok(next)
}

fn model_draft(model: &ModelInfo) -> ModelDraft {
    ModelDraft {
        key: next_model_key(),
        id: model.id.clone(),
        name: model.name.clone().unwrap_or_default(),
        context_window: model
            .context_window
            .map(|value| value.to_string())
            .unwrap_or_default(),
        max_tokens: model
            .max_tokens
            .map(|value| value.to_string())
            .unwrap_or_default(),
        input: (!model.input.is_empty()).then(|| InputTypes::from_names(&model.input)),
        input_default: model.input_default.clone(),
        reasoning_efforts: model.reasoning_efforts.clone(),
    }
}

fn draft_body(draft: &ProviderDraft, lang: Lang) -> Result<Value, String> {
    let labels = lang.models_labels();
    let base_url = draft.base_url.trim();
    if !base_url.is_empty()
        && !(base_url.starts_with("https://") || base_url.starts_with("http://"))
    {
        return Err(labels.base_url_scheme.into());
    }
    let reference = draft.api_key_env.trim();
    if !reference.is_empty()
        && (!reference
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
            || !reference
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_'))
    {
        return Err(labels.api_key_upper_snake.into());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut models = Vec::with_capacity(draft.models.len());
    for model in &draft.models {
        let id = model.id.trim();
        if id.is_empty() {
            return Err(labels.every_model_needs_id.into());
        }
        if id.chars().any(char::is_whitespace) {
            return Err(lang.models_id_whitespace(id));
        }
        if !seen.insert(id.to_owned()) {
            return Err(lang.models_id_listed_twice(id));
        }
        let context_window = parse_capacity(&model.context_window, labels.context_window, lang)?;
        let max_tokens = parse_capacity(&model.max_tokens, labels.max_output_tokens, lang)?;
        if let Some(efforts) = &model.reasoning_efforts {
            match efforts {
                Value::Bool(false) => {}
                Value::Object(levels) => {
                    if levels.is_empty() {
                        return Err(lang.models_reasoning_without_level(id));
                    }
                    for (level, value) in levels {
                        if !REASONING_LEVELS.contains(&level.as_str()) {
                            return Err(lang.models_unknown_level(id, level));
                        }
                        // `null` is how a profile marks a level unsupported.
                        if !value.is_null()
                            && !value.as_str().is_some_and(|value| !value.trim().is_empty())
                        {
                            return Err(lang.models_empty_level_value(id, level));
                        }
                    }
                }
                _ => return Err(lang.models_invalid_reasoning(id)),
            }
        }
        let input = match model.input {
            None => Vec::new(),
            Some(types) if types.empty() => {
                return Err(labels.at_least_one_input.into());
            }
            Some(types) => types.names(),
        };
        models.push(json!({
            "id": id,
            "name": (!model.name.trim().is_empty()).then(|| model.name.trim()),
            "context_window": context_window,
            "max_tokens": max_tokens,
            "input": input,
            "reasoning_efforts": model.reasoning_efforts,
        }));
    }
    let retry = match &draft.retry {
        Some(retry) => retry_body(retry, lang)?,
        None => Value::Null,
    };
    let display_name = draft
        .declared
        .then(|| draft.display_name.trim())
        .filter(|name| !name.is_empty())
        .map(str::to_owned);
    if let Some(name) = display_name.as_deref()
        && (name.chars().count() > 80 || name.chars().any(char::is_control))
    {
        return Err(labels.provider_display_name.into());
    }
    Ok(json!({
        "protocol": draft.protocol,
        "display_name": display_name,
        "base_url": (!base_url.is_empty()).then_some(base_url),
        "api_key_env": (!reference.is_empty()).then_some(reference),
        "models": models,
        "retry": retry,
    }))
}

fn parse_capacity(value: &str, label: &str, lang: Lang) -> Result<Option<u64>, String> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    let parsed: u64 = value.parse().map_err(|_| lang.models_whole_number(label))?;
    if parsed == 0 {
        return Err(lang.models_greater_than_zero(label));
    }
    Ok(Some(parsed))
}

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
    let request = request.header("Authorization", &format!("Bearer {token}"));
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

#[component]
pub fn ModelsSettings(token: RwSignal<String>, lang: RwSignal<Lang>) -> impl IntoView {
    // Read the labels through the signal so a late `ui.language` reply re-renders
    // the tab instead of freezing the initial guess.
    let labels = Signal::derive(move || lang.get().models_labels());
    let snapshot = RwSignal::new(None::<ModelsSnapshot>);
    let error = RwSignal::new(String::new());
    // A failed live reload: the saved settings stay on disk and the old
    // provider keeps serving.
    let apply_error = RwSignal::new(String::new());
    let status = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let editing = RwSignal::new(None::<ProviderDraft>);
    let confirm = RwSignal::new(None::<ConfirmAction>);
    let add_choice = RwSignal::new(String::new());
    let add_mode = RwSignal::new("catalog".to_owned());
    let add_open = RwSignal::new(false);
    let catalog_mounted = RwSignal::new(false);
    let custom_mounted = RwSignal::new(false);
    let candidates = RwSignal::new(None::<Vec<DiscoveredModel>>);
    let candidate_checked = RwSignal::new(std::collections::BTreeSet::<String>::new());
    let candidate_filter = RwSignal::new(String::new());
    let discovering = RwSignal::new(false);
    let api_key_visible = RwSignal::new(false);
    let card_error = RwSignal::new(String::new());
    let retry_code_input = RwSignal::new(String::new());
    let retry_backoff_open = RwSignal::new(false);
    let expanded_models = RwSignal::new(std::collections::BTreeSet::<u64>::new());
    let drag_index = RwSignal::new(None::<usize>);

    let open_draft = move |mut draft: ProviderDraft| {
        // The retry editor always works on a draft; all-empty fields still
        // serialize as `null`, so an untouched policy stays inherited.
        draft
            .retry
            .get_or_insert_with(|| RetryDraft::new(RETRY_INHERITED_MODE));
        retry_backoff_open.set(draft.retry.as_ref().is_some_and(|retry| {
            retry.initial_delay.is_some() || retry.max_delay.is_some() || retry.jitter.is_some()
        }));
        retry_code_input.set(String::new());
        expanded_models.set(std::collections::BTreeSet::new());
        drag_index.set(None);
        card_error.set(String::new());
        editing.set(Some(draft));
        candidates.set(None);
        candidate_checked.set(std::collections::BTreeSet::new());
        error.set(String::new());
    };

    let add_retry_code = move || {
        let code = retry_code_input.get_untracked().trim().to_owned();
        if code.is_empty() {
            return;
        }
        retry_code_input.set(String::new());
        editing.update(|draft| {
            if let Some(draft) = draft {
                let retry = draft
                    .retry
                    .get_or_insert_with(|| RetryDraft::new(RETRY_INHERITED_MODE));
                let mut codes = retry.effective_codes();
                if !codes.contains(&code) {
                    codes.push(code);
                }
                retry.codes = Some(codes);
            }
        });
    };

    let load = move || {
        let value = token.get_untracked();
        busy.set(true);
        spawn_local(async move {
            match send("GET", "/v1/config/providers", &value, None).await {
                Ok(answer) => match serde_json::from_value::<ModelsSnapshot>(answer) {
                    Ok(parsed) => {
                        snapshot.update(|current| {
                            *current = merge_snapshot(current.take(), parsed);
                        });
                        error.set(String::new());
                    }
                    Err(problem) => {
                        error.set(
                            lang.get_untracked()
                                .models_snapshot_error(&problem.to_string()),
                        );
                    }
                },
                Err(message) => error.set(message),
            }
            busy.set(false);
        });
    };
    Effect::new(move |_| load());

    // Live Models refresh: the server pushes a snapshot after every applied
    // write and after an external edit was reloaded. The open editor draft is
    // a separate signal, so a push never discards typed changes.
    MODELS_FEED.with(|slot| {
        if let Some((source, ..)) = slot.borrow_mut().take() {
            source.close();
        }
    });
    on_cleanup(|| {
        MODELS_FEED.with(|slot| {
            if let Some((source, ..)) = slot.borrow_mut().take() {
                source.close();
            }
        });
    });
    let feed_token = token.get_untracked();
    if !feed_token.is_empty() {
        let url = format!(
            "/v1/config/providers/events?token={}",
            js_sys::encode_uri_component(&feed_token)
        );
        if let Ok(source) = EventSource::new(&url) {
            let on_providers = Closure::<dyn FnMut(MessageEvent)>::new(
                move |event: MessageEvent| {
                    let Some(data) = event.data().as_string() else {
                        return;
                    };
                    let Some(parsed) = parse_provider_snapshot(&data) else {
                        return;
                    };
                    snapshot.update(|current| {
                        *current = merge_snapshot(current.take(), parsed);
                    });
                    apply_error.set(String::new());
                },
            );
            let on_apply_error = Closure::<dyn FnMut(MessageEvent)>::new(
                move |event: MessageEvent| {
                    let data = event.data().as_string().unwrap_or_default();
                    let message = serde_json::from_str::<Value>(&data)
                        .ok()
                        .and_then(|value| value["error"].as_str().map(str::to_owned))
                        .unwrap_or_else(|| labels.get().apply_failed.to_owned());
                    apply_error.set(message);
                },
            );
            let on_resync = Closure::<dyn FnMut(MessageEvent)>::new(move |_event: MessageEvent| {
                load();
            });
            let _ = source.add_event_listener_with_callback(
                "providers",
                on_providers.as_ref().unchecked_ref(),
            );
            let _ = source.add_event_listener_with_callback(
                "apply_error",
                on_apply_error.as_ref().unchecked_ref(),
            );
            let _ = source.add_event_listener_with_callback(
                "resync",
                on_resync.as_ref().unchecked_ref(),
            );
            MODELS_FEED.with(|slot| {
                *slot.borrow_mut() = Some((source, on_providers, on_apply_error, on_resync));
            });
        }
    }

    let save = move || {
        let Some(mut draft) = editing.get_untracked() else {
            return;
        };
        card_error.set(String::new());
        let revision = snapshot
            .get_untracked()
            .map(|value| value.revision)
            .unwrap_or_default();
        if draft.custom {
            if !valid_route(&draft.id) {
                card_error.set(
                    lang.get_untracked()
                        .models_labels()
                        .provider_id_format
                        .into(),
                );
                return;
            }
            let taken = snapshot
                .get_untracked()
                .is_some_and(|value| value.providers.iter().any(|row| row.id == draft.id));
            if taken {
                card_error.set(lang.get_untracked().models_provider_exists(&draft.id));
                return;
            }
        }
        if draft.declared {
            if draft.base_url.trim().is_empty() {
                card_error.set(
                    lang.get_untracked()
                        .models_labels()
                        .custom_needs_base_url
                        .into(),
                );
                return;
            }
            if draft.models.is_empty() {
                card_error.set(
                    lang.get_untracked()
                        .models_labels()
                        .custom_needs_model
                        .into(),
                );
                return;
            }
            if draft.models.iter().any(|model| model.id.trim().is_empty()) {
                card_error.set(
                    lang.get_untracked()
                        .models_labels()
                        .every_model_needs_id
                        .into(),
                );
                return;
            }
        }
        let typed_key = draft.api_key.trim().to_owned();
        if !typed_key.is_empty() && !valid_api_key(&typed_key) {
            card_error.set(
                lang.get_untracked()
                    .models_labels()
                    .key_invalid_format
                    .to_owned(),
            );
            return;
        }
        if !typed_key.is_empty() && draft.api_key_env.trim().is_empty() {
            draft.api_key_env = derive_key_ref(&draft.id);
        }
        let key_reference = draft.api_key_env.trim().to_owned();
        let removal = draft.api_key_removal && draft.api_key_saved;
        let mut body = match draft_body(&draft, lang.get_untracked()) {
            Ok(body) => body,
            Err(message) => {
                card_error.set(message);
                return;
            }
        };
        body["expected_revision"] = json!(revision);
        let value = token.get_untracked();
        let route = draft.id.clone();
        let credentials_revision = snapshot
            .get_untracked()
            .map(|value| value.credentials_revision)
            .unwrap_or_default();
        busy.set(true);
        spawn_local(async move {
            // The page-owned credential goes first on removal, mirroring the
            // provider delete: a failed settings write leaves a retryable gap,
            // not a key the page can no longer prove it owns.
            if removal {
                let path = format!(
                    "/v1/credentials/{key_reference}?expected_revision={credentials_revision}"
                );
                if let Err(failure) = send_with_status("DELETE", &path, &value, None).await {
                    if failure.status == 409 {
                        load();
                        card_error.set(
                            lang.get_untracked().models_conflict_reloaded(&failure.message),
                        );
                    } else {
                        card_error.set(failure.message);
                    }
                    busy.set(false);
                    return;
                }
                editing.update(|draft| {
                    if let Some(draft) = draft {
                        draft.api_key_saved = false;
                        draft.api_key_removal = false;
                        draft.api_key_mask = None;
                        draft.api_key_source = None;
                    }
                });
            }
            match send_with_status(
                "PUT",
                &format!("/v1/config/providers/{route}"),
                &value,
                Some(&body),
            )
            .await
            {
                Ok(answer) => {
                    if !removal && !typed_key.is_empty() {
                        let key_body = json!({
                            "value": typed_key,
                            "expected_revision": credentials_revision,
                        });
                        match send_with_status(
                            "PUT",
                            &format!("/v1/credentials/{key_reference}"),
                            &value,
                            Some(&key_body),
                        )
                        .await
                        {
                            Ok(answer) => set_apply_error(&apply_error, &answer),
                            Err(failure) => {
                                if failure.status == 409 {
                                    load();
                                    card_error.set(
                                        lang.get_untracked()
                                            .models_conflict_reloaded(&failure.message),
                                    );
                                } else {
                                    card_error.set(
                                        lang.get_untracked()
                                            .models_profile_saved_key_failed(&failure.message),
                                    );
                                }
                                load();
                                busy.set(false);
                                return;
                            }
                        }
                    } else {
                        set_apply_error(&apply_error, &answer);
                    }
                    busy.set(false);
                    status.set(lang.get_untracked().models_saved_route(&route));
                    // A `409` never reaches this branch: it keeps the draft
                    // open after reloading the newer revision.
                    editing.set(None);
                    candidates.set(None);
                    candidate_checked.set(std::collections::BTreeSet::new());
                    confirm.set(None);
                    error.set(String::new());
                    load();
                }
                Err(failure) => {
                    // A conflict means another tab (or an external edit) moved
                    // the revision: reload the snapshot and keep this draft so
                    // the user can save again against the new revision.
                    if failure.status == 409 {
                        load();
                        card_error.set(
                            lang.get_untracked().models_conflict_reloaded(&failure.message),
                        );
                    } else if removal {
                        card_error.set(
                            lang.get_untracked()
                                .models_key_removed_profile_failed(&failure.message),
                        );
                    } else {
                        card_error.set(failure.message);
                    }
                }
            }
            busy.set(false);
        });
    };

    let delete = move |route: String| {
        let revision = snapshot
            .get_untracked()
            .map(|value| value.revision)
            .unwrap_or_default();
        let value = token.get_untracked();
        busy.set(true);
        spawn_local(async move {
            let path = format!("/v1/config/providers/{route}?expected_revision={revision}");
            match send_with_status("DELETE", &path, &value, None).await {
                Ok(answer) => {
                    busy.set(false);
                    set_apply_error(&apply_error, &answer);
                    status.set(lang.get_untracked().models_route_removed(&route));
                    confirm.set(None);
                    error.set(String::new());
                    load();
                }
                Err(failure) => {
                    if failure.status == 409 {
                        load();
                        error.set(
                            lang.get_untracked().models_conflict_reloaded(&failure.message),
                        );
                    } else {
                        error.set(failure.message);
                    }
                }
            }
            busy.set(false);
        });
    };

    let activate = move |provider: String, model: String, reasoning_effort: Option<String>| {
        if model.is_empty() {
            error.set(lang.get_untracked().models_labels().no_models_yet.into());
            return;
        }
        let value = token.get_untracked();
        let body = ActiveRequest {
            provider: provider.clone(),
            model: model.clone(),
            reasoning_effort: reasoning_effort.clone(),
        };
        busy.set(true);
        spawn_local(async move {
            let body = serde_json::to_value(body).unwrap_or(Value::Null);
            match send_with_status("POST", "/v1/config/model", &value, Some(&body)).await {
                Ok(answer) => {
                    let current = lang.get_untracked();
                    set_apply_error(&apply_error, &answer);
                    let effort = reasoning_effort
                        .map(|level| current.models_reasoning_suffix(&level))
                        .unwrap_or_default();
                    busy.set(false);
                    status.set(current.models_active_route(&provider, &model, &effort));
                    error.set(String::new());
                    load();
                }
                Err(failure) => {
                    if failure.status == 409 {
                        load();
                        error.set(
                            lang.get_untracked().models_conflict_reloaded(&failure.message),
                        );
                    } else {
                        error.set(failure.message);
                    }
                }
            }
            busy.set(false);
        });
    };

    let discover = move || {
        let Some(draft) = editing.get_untracked() else {
            return;
        };
        let explicit = draft.base_url.trim().to_owned();
        let base_url = if explicit.is_empty() {
            draft.default_base_url.clone().unwrap_or_default()
        } else {
            explicit
        };
        if base_url.is_empty() {
            error.set(lang.get_untracked().models_labels().enter_base_url.into());
            return;
        }
        let reference = draft.api_key_env.trim().to_owned();
        let body = json!({
            "protocol": draft.protocol,
            "base_url": base_url,
            "api_key_env": (!reference.is_empty()).then_some(reference),
        });
        let value = token.get_untracked();
        discovering.set(true);
        spawn_local(async move {
            match send("POST", "/v1/config/providers/discover", &value, Some(&body)).await {
                Ok(answer) => match serde_json::from_value::<DiscoverResponse>(answer) {
                    Ok(response) => {
                        let configured: Vec<String> = editing
                            .get_untracked()
                            .map(|draft| {
                                draft
                                    .models
                                    .iter()
                                    .map(|model| model.id.clone())
                                    .filter(|id| !id.is_empty())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let available: std::collections::BTreeSet<String> = response
                            .models
                            .iter()
                            .map(|model| model.id.clone())
                            .collect();
                        candidate_checked.set(if configured.is_empty() {
                            available
                        } else {
                            configured
                                .into_iter()
                                .filter(|id| available.contains(id))
                                .collect()
                        });
                        candidate_filter.set(String::new());
                        candidates.set(Some(response.models));
                        error.set(String::new());
                    }
                    Err(problem) => {
                        error.set(
                            lang.get_untracked()
                                .models_listing_error(&problem.to_string()),
                        );
                    }
                },
                Err(message) => error.set(message),
            }
            discovering.set(false);
        });
    };

    let apply_candidates = move || {
        let Some(list) = candidates.get_untracked() else {
            return;
        };
        let Some(mut draft) = editing.get_untracked() else {
            return;
        };
        let selected = candidate_checked.get_untracked();
        match merge_discovered(&draft.models, &list, &selected, lang.get_untracked()) {
            Ok(models) => draft.models = models,
            Err(message) => {
                error.set(message);
                return;
            }
        }
        editing.set(Some(draft));
        candidates.set(None);
        candidate_checked.set(std::collections::BTreeSet::new());
        candidate_filter.set(String::new());
    };

    // Catalog entries that are not configured yet; the add card offers only
    // those (a configured one opens through its row).
    let addable = move || -> Vec<CatalogEntry> {
        let Some(snapshot_value) = snapshot.get() else {
            return Vec::new();
        };
        let configured: std::collections::BTreeSet<String> = snapshot_value
            .providers
            .iter()
            .filter(|row| row.configured)
            .map(|row| row.id.clone())
            .collect();
        snapshot_value
            .catalog
            .into_iter()
            .filter(|entry| !configured.contains(&entry.id))
            .collect()
    };

    let add_catalog = move || {
        let choice = add_choice.get_untracked();
        let Some(entry) = snapshot
            .get_untracked()
            .and_then(|value| value.catalog.into_iter().find(|entry| entry.id == choice))
        else {
            return;
        };
        open_draft(ProviderDraft::from_catalog(&entry));
        add_open.set(false);
    };
    let add_custom = move || {
        open_draft(ProviderDraft::new_custom());
        add_open.set(false);
    };

    view! {
        <div class="models-section">
            <p class="tool">
                {move || snapshot.get().map(|value| {
                    let labels = labels.get();
                    if value.active.provider.is_empty() {
                        labels.no_active_provider.to_owned()
                    } else {
                        lang.get_untracked().models_active_route_line(
                            &value.active.provider,
                            &value.active.model,
                            &value.note,
                        )
                    }
                }).unwrap_or_default()}
            </p>
            {move || (!error.get().is_empty()).then(|| view! {
                <p class="models-error" role="alert">{move || error.get()}</p>
            })}
            {move || (!apply_error.get().is_empty()).then(|| view! {
                <p class="models-error" role="status">
                    <strong>{move || labels.get().apply_failed}</strong>
                    " · "
                    {move || apply_error.get()}
                </p>
            })}
            {move || {
                // The control belongs to the active model only: it edits the
                // stored selection in config.yaml, which the running server
                // resolves live.
                let selected = snapshot.get()?;
                let route = selected.active.provider.clone();
                let model = selected.active.model.clone();
                let row = selected.providers.iter().find(|row| row.id == route)?;
                let entry = row.models.iter().find(|entry| entry.id == model)?;
                let levels = offered_levels(
                    &reasoning_entries(&entry.reasoning_efforts)
                        .into_iter()
                        .map(|(level, _)| level)
                        .collect::<Vec<_>>(),
                );
                if levels.len() < 2 {
                    return None;
                }
                let current = selected.active.reasoning_effort.clone().unwrap_or_default();
                let label = entry.name.clone().unwrap_or_else(|| entry.id.clone());
                Some(view! {
                    <div class="models-field models-reasoning">
                        <label>{lang.get_untracked().models_effort_heading(&label)}</label>
                        <select
                            prop:value=current
                            on:change=move |event| {
                                let level = event_target_value(&event);
                                activate(
                                    route.clone(),
                                    model.clone(),
                                    Some(level).filter(|level| !level.is_empty()),
                                );
                            }
                            disabled=move || busy.get()
                        >
                            <option value="">{move || labels.get().provider_default}</option>
                            {levels.into_iter().map(|level| view! {
                                <option value=level.clone()>{level.clone()}</option>
                            }).collect_view()}
                        </select>
                    </div>
                })
            }}
            <ul class="models-rows">
                {move || {
                    let Some(snapshot_value) = snapshot.get() else {
                        return view! { <li class="tool">{move || labels.get().loading}</li> }.into_any();
                    };
                    let active_snapshot = snapshot_value.active.clone();
                    let active_model = active_snapshot.model.clone();
                    snapshot_value
                        .providers
                        .into_iter()
                        .map(|row| {
                            let card_id = row.id.clone();
                            let (dot_class, dot_label) = credential_dot(&row, lang.get_untracked());
                            let active = row.active;
                            let editable = row.editable;
                            let configured = row.configured;
                            let name = row.display_name.clone();
                            let route = row.id.clone();
                            let protocol = protocol_label(&row.protocol, lang.get_untracked());
                            let models_count = row.models.len();
                            let catalog_entry = snapshot_value
                                .catalog
                                .iter()
                                .find(|entry| entry.id == row.id)
                                .cloned();
                            let draft_for_edit = ProviderDraft::from_row(&row, catalog_entry.as_ref());
                            let first_model = row
                                .models
                                .first()
                                .map(|model| model.id.clone())
                                .unwrap_or_default();
                            let use_route = row.id.clone();
                            let use_model = if row.active {
                                active_model.clone()
                            } else {
                                first_model
                            };
                            let account = row.account;
                            let signed_in = row.signed_in;
                            let declared = row.declared;
                            let account_route = use_route.clone();
                            let account_model = use_model.clone();
                            let delete_id = row.id.clone();
                            let error_text = row.error.clone().unwrap_or_default();
                            // `entryKey = settingsNs = route`: a provider-card
                            // registration receives every row of the route it
                            // names, and the key domain stays the route id.
                            let slot_key = row.id.clone();
                            let slot_occurrence = row.id.clone();
                            let slot_context = json!({"provider": row.id.clone()}).to_string();
                            let slot_owner = provider_card_owner(&row).to_string();
                            view! {
                                <li class="models-row" data-provider=card_id.clone()>
                                    <div class="models-row-head">
                                        <span class=dot_class title=dot_label></span>
                                        <span class="models-name">{name.clone()}</span>
                                        <span class="models-tag">{route.clone()}</span>
                                        {active.then(|| view! { <span class="models-tag active">{move || labels.get().active_tag}</span> })}
                                        {(!configured).then(|| view! { <span class="models-tag">{move || labels.get().defaults_tag}</span> })}
                                        <span class="models-tag">{protocol}</span>
                                        {declared.then(|| view! { <span class="models-tag">{move || labels.get().declared_tag}</span> })}
                                        {row.models_from_profile.then(|| view! { <span class="models-tag">{move || labels.get().custom_list}</span> })}
                                        {account.then(|| view! {
                                            <span class="models-tag ok">
                                                {move || if signed_in { labels.get().signed_in } else { labels.get().not_configured }}
                                            </span>
                                        })}
                                        <span class="models-actions">
                                            {account.then(|| view! {
                                                <button
                                                    on:click=move |_| activate(account_route.clone(), account_model.clone(), None)
                                                    disabled=move || busy.get()
                                                >{move || labels.get().use_route}</button>
                                            })}
                                            {editable.then(|| view! {
                                                <button
                                                    on:click=move |_| open_draft(draft_for_edit.clone())
                                                    disabled=move || busy.get()
                                                >{move || labels.get().edit}</button>
                                                <button
                                                    on:click=move |_| activate(use_route.clone(), use_model.clone(), None)
                                                    disabled=move || busy.get()
                                                >{move || labels.get().use_route}</button>
                                            })}
                                            {row.removable.then(|| view! {
                                                <button
                                                    on:click=move |_| {
                                                        confirm.set(Some(ConfirmAction::Provider {
                                                            route: delete_id.clone(),
                                                            name: name.clone(),
                                                        }));
                                                    }
                                                    disabled=move || busy.get()
                                                >{move || labels.get().delete}</button>
                                            })}
                                        </span>
                                    </div>
                                    {(!error_text.is_empty()).then(|| view! {
                                        <p class="models-error">{error_text.clone()}</p>
                                    })}
                                    <p class="tool">
                                        {row.summary.clone()}
                                        {row.effective_base_url.as_ref().map(|url| format!(" · {url}"))}
                                        {lang.get_untracked().models_model_count(models_count)}
                                    </p>
                                    <SlotRegion
                                        region="settings.models.card"
                                        occurrence=slot_occurrence
                                        entry_key=slot_key
                                        context=slot_context
                                        owner_props=slot_owner
                                    />
                                </li>
                            }
                        })
                        .collect_view()
                        .into_any()
                }}
            </ul>

            {move || {
                let Some(draft) = editing.get() else {
                    return view! { <span></span> }.into_any();
                };
                let custom = draft.custom;
                let declared = draft.declared;
                let editor_id = draft.id.clone();
                let header_name = if custom {
                    if draft.display_name.trim().is_empty() {
                        labels.get().new_custom_provider.to_owned()
                    } else {
                        draft.display_name.clone()
                    }
                } else {
                    draft.display_name.clone()
                };
                let header_tag = if declared { "custom".to_owned() } else { draft.id.clone() };
                let protocol = draft.protocol.clone();
                let default_base = if declared {
                    if protocol == "anthropic-messages" {
                        "https://gateway.example".to_owned()
                    } else {
                        "https://gateway.example/v1".to_owned()
                    }
                } else {
                    draft.default_base_url.clone().unwrap_or_default()
                };
                let default_key = draft.default_api_key_env.clone().unwrap_or_default();
                let fallback_key = default_key.clone();
                view! {
                    <div class="models-row models-editor-card" data-provider=editor_id.clone()>
                        <div class="models-row-head">
                            <span class="models-name">{header_name}</span>
                            <span class="models-tag">{header_tag}</span>
                            <span class="models-tag">{protocol_label(&protocol, lang.get_untracked())}</span>
                            <span class="models-actions">
                                <button on:click=move |_| {
                                editing.set(None);
                                card_error.set(String::new());
                                candidates.set(None);
                                candidate_checked.set(std::collections::BTreeSet::new());
                                confirm.set(None);
                                load();
                            }>{move || labels.get().cancel}</button>
                            </span>
                        </div>
                        {move || (!card_error.get().is_empty()).then(|| view! {
                            <p class="models-error" role="alert">{move || card_error.get()}</p>
                        })}
                        {custom.then(|| view! {
                            <div class="models-field">
                                <label>{move || labels.get().provider_id}</label>
                                <input
                                    placeholder="acme-gateway"
                                    prop:value=move || editing.get().map(|draft| draft.id).unwrap_or_default()
                                    on:input=move |event| {
                                        let value = event_target_value(&event);
                                        editing.update(|draft| { if let Some(draft) = draft { draft.id = value; } });
                                    }
                                />
                                <span class="tool">{move || labels.get().fixed_after_creation}</span>
                            </div>
                        })}
                        {declared.then(|| view! {
                            <div class="models-field">
                                <label>{move || labels.get().display_name}</label>
                                <input
                                    placeholder=move || labels.get().optional
                                    prop:value=move || editing.get().map(|draft| draft.display_name).unwrap_or_default()
                                    on:input=move |event| {
                                        let value = event_target_value(&event);
                                        editing.update(|draft| { if let Some(draft) = draft { draft.display_name = value; } });
                                    }
                                />
                            </div>
                            <div class="models-field">
                                <label>{move || labels.get().protocol}</label>
                                <select
                                    prop:value=move || editing.get().map(|draft| draft.protocol).unwrap_or_default()
                                    on:change=move |event| {
                                        let value = event_target_value(&event);
                                        editing.update(|draft| { if let Some(draft) = draft { draft.protocol = value; } });
                                    }
                                >
                                    <option value="openai-chat">{move || labels.get().openai_chat_completions}</option>
                                    <option value="anthropic-messages">{move || labels.get().anthropic_messages}</option>
                                </select>
                            </div>
                        })}
                        <details class="models-advanced" open>
                            <summary>{move || labels.get().customized_settings}</summary>
                        <div class="models-field">
                            <label>{move || labels.get().base_url}</label>
                            <input
                                placeholder=default_base
                                prop:value=move || editing.get().map(|draft| draft.base_url).unwrap_or_default()
                                on:input=move |event| {
                                    let value = event_target_value(&event);
                                    editing.update(|draft| { if let Some(draft) = draft { draft.base_url = value; } });
                                }
                            />
                        </div>
                        <div class="models-field">
                            <label>{move || labels.get().key_reference}</label>
                            <p class="tool">{move || {
                                let Some(draft) = editing.get() else {
                                    return String::new();
                                };
                                let reference = if !draft.api_key_env.trim().is_empty() {
                                    draft.api_key_env.clone()
                                } else if !default_key.trim().is_empty() {
                                    default_key.clone()
                                } else {
                                    derive_key_ref(&draft.id)
                                };
                                lang.get_untracked().models_key_reference(
                                    &reference,
                                    &draft.key_reference_source,
                                )
                            }}</p>
                            <p class="tool">{move || {
                                let Some(draft) = editing.get() else {
                                    return String::new();
                                };
                                let reference = if !draft.api_key_env.trim().is_empty() {
                                    draft.api_key_env.clone()
                                } else if !fallback_key.trim().is_empty() {
                                    fallback_key.clone()
                                } else {
                                    derive_key_ref(&draft.id)
                                };
                                let fallbacks = fallback_env(&draft.protocol, &reference);
                                if fallbacks.is_empty() {
                                    String::new()
                                } else {
                                    lang.get_untracked().models_key_fallbacks(&fallbacks.join(", "))
                                }
                            }}</p>
                            <span class="tool">{move || labels.get().value_lives_in_credentials}</span>
                        </div>
                        {move || {
                            let Some(draft) = editing.get() else {
                                return view! { <span></span> }.into_any();
                            };
                            let current = lang.get_untracked();
                            let placeholder = if draft.api_key_saved {
                                current.models_saved_bare(&draft.api_key_mask.clone().unwrap_or_default())
                            } else {
                                current.models_labels().not_configured.to_owned()
                            };
                            let status = if draft.api_key_removal {
                                current.models_labels().key_will_remove.to_owned()
                            } else if draft.api_key_saved {
                                current.models_saved_env_wins(
                                    &draft.api_key_mask.clone().unwrap_or_default(),
                                    &draft.api_key_source.clone().unwrap_or_default(),
                                )
                            } else if draft.api_key.trim().is_empty() {
                                current.models_labels().no_saved_key.to_owned()
                            } else {
                                String::new()
                            };
                            let typed = !draft.api_key.is_empty();
                            view! {
                                <div class="models-field">
                                    <label>{move || labels.get().api_key}</label>
                                    <input
                                        type=move || if api_key_visible.get() { "text" } else { "password" }
                                        placeholder=placeholder
                                        autocomplete="new-password"
                                        prop:value=move || editing.get().map(|draft| draft.api_key).unwrap_or_default()
                                        on:input=move |event| {
                                            let value = event_target_value(&event);
                                            editing.update(|draft| {
                                                if let Some(draft) = draft {
                                                    draft.api_key = value.clone();
                                                    if value.is_empty() {
                                                        if draft.api_key_saved {
                                                            draft.api_key_removal = true;
                                                        }
                                                    } else {
                                                        draft.api_key_removal = false;
                                                    }
                                                }
                                            });
                                        }
                                        on:keydown=move |event| {
                                            let stage_removal = matches!(event.key().as_str(), "Backspace" | "Delete");
                                            if stage_removal {
                                                let saved = editing
                                                    .get_untracked()
                                                    .is_some_and(|draft| draft.api_key_saved && draft.api_key.is_empty());
                                                if saved {
                                                    event.prevent_default();
                                                    editing.update(|draft| {
                                                        if let Some(draft) = draft {
                                                            draft.api_key_removal = true;
                                                        }
                                                    });
                                                }
                                            }
                                        }
                                        on:copy=move |event| {
                                            let saved = editing
                                                .get_untracked()
                                                .is_some_and(|draft| draft.api_key_saved && draft.api_key.is_empty());
                                            if saved {
                                                event.prevent_default();
                                            }
                                        }
                                        on:cut=move |event| {
                                            let saved = editing
                                                .get_untracked()
                                                .is_some_and(|draft| draft.api_key_saved && draft.api_key.is_empty());
                                            if saved {
                                                event.prevent_default();
                                            }
                                        }
                                    />
                                    {typed.then(|| view! {
                                        <button
                                            type="button"
                                            on:click=move |_| api_key_visible.update(|visible| *visible = !*visible)
                                        >
                                            {move || if api_key_visible.get() { labels.get().hide } else { labels.get().show }}
                                        </button>
                                    })}
                                </div>
                                <p class="tool">{status}</p>
                                {draft.api_key_saved.then(|| view! {
                                    <p class="tool">{move || current.models_labels().key_remove_hint}</p>
                                })}
                                {draft.missing_variable.clone().map(|reference| view! {
                                    <p class="tool warning">{current.models_key_missing(&reference)}</p>
                                })}
                            }.into_any()
                        }}
                        <div class="models-retry">
                            <details>
                                <summary>
                                    <span>{move || labels.get().retry_policy}</span>
                                    <span class="models-tag">
                                        {move || editing.get()
                                            .and_then(|draft| draft.retry)
                                            .map(|retry| retry.mode)
                                            .unwrap_or_else(|| RETRY_INHERITED_MODE.to_owned())}
                                    </span>
                                </summary>
                                <p class="tool">{move || labels.get().retry_inherit_hint}</p>
                                {move || {
                                    let Some(draft) = editing.get() else {
                                        return view! { <span></span> }.into_any();
                                    };
                                    let retry = draft
                                        .retry
                                        .clone()
                                        .unwrap_or_else(|| RetryDraft::new(RETRY_INHERITED_MODE));
                                    let effective = retry.effective();
                                    let mut codes = effective.codes.clone();
                                    for code in RETRY_CODE_CHOICES {
                                        if !codes.iter().any(|used| used == code) {
                                            codes.push(code.to_owned());
                                        }
                                    }
                                    let current_lang = lang.get_untracked();
                                    let validation = draft
                                        .retry
                                        .as_ref()
                                        .and_then(|retry| retry_validation(retry, current_lang).err());
                                    view! {
                                        <div class="models-field">
                                            <label>{move || labels.get().mode}</label>
                                            <select
                                                prop:value=retry.mode.clone()
                                                on:change=move |event| {
                                                    let selected = event_target_value(&event);
                                                    editing.update(|draft| {
                                                        if let Some(draft) = draft {
                                                            match draft.retry.as_mut() {
                                                                Some(retry) => {
                                                                    retry.mode = selected.clone();
                                                                    if selected == "always" {
                                                                        retry.max_retries = None;
                                                                        retry.codes = None;
                                                                    }
                                                                }
                                                                None => {
                                                                    if selected != RETRY_INHERITED_MODE {
                                                                        draft.retry = Some(RetryDraft::new(&selected));
                                                                    }
                                                                }
                                                            }
                                                        }
                                                    });
                                                }
                                            >
                                                <option value="normal">{move || labels.get().transient_only}</option>
                                                <option value="always">{move || labels.get().always_retry}</option>
                                            </select>
                                        </div>
                                        {(retry.mode == "normal").then(|| view! {
                                            <div class="models-field">
                                                <label>{move || labels.get().max_retries}</label>
                                                <input
                                                    placeholder=effective.max_retries.to_string()
                                                    prop:value=retry.max_retries.clone().unwrap_or_default()
                                                    on:input=move |event| {
                                                        let value = event_target_value(&event);
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft
                                                                && let Some(retry) = draft.retry.as_mut()
                                                            {
                                                                retry.max_retries = (!value.trim().is_empty()).then_some(value);
                                                            }
                                                        });
                                                    }
                                                />
                                            </div>
                                            <div class="models-codes">
                                                {codes.into_iter().map(|code| {
                                                    let code_value = code.clone();
                                                    let checked = effective.codes.iter().any(|selected| selected == &code);
                                                    let label = if RETRY_CODE_CHOICES.contains(&code.as_str()) {
                                                        retry_code_label(&code, &labels.get()).to_owned()
                                                    } else {
                                                        code.clone()
                                                    };
                                                    view! {
                                                        <label class="models-check">
                                                            <input
                                                                type="checkbox"
                                                                prop:checked=checked
                                                                on:change=move |event| {
                                                                    let checked = event_target_checked(&event);
                                                                    let code = code_value.clone();
                                                                    editing.update(|draft| {
                                                                        if let Some(draft) = draft
                                                                            && let Some(retry) = draft.retry.as_mut()
                                                                        {
                                                                            let mut codes = retry.effective_codes();
                                                                            if checked {
                                                                                if !codes.contains(&code) {
                                                                                    codes.push(code.clone());
                                                                                }
                                                                            } else {
                                                                                // The last ticked code cannot be cleared.
                                                                                if codes.len() <= 1 {
                                                                                    return;
                                                                                }
                                                                                codes.retain(|selected| selected != &code);
                                                                            }
                                                                            let inherited: Vec<String> = RETRY_DEFAULT_CODES.iter().map(|code| (*code).to_owned()).collect();
                                                                            retry.codes = (codes != inherited).then_some(codes);
                                                                        }
                                                                    });
                                                                }
                                                            />
                                                            {label}
                                                        </label>
                                                    }
                                                }).collect_view()}
                                                <div class="row">
                                                    <input
                                                        placeholder=move || labels.get().retry_custom_code
                                                        prop:value=move || retry_code_input.get()
                                                        on:input=move |event| retry_code_input.set(event_target_value(&event))
                                                        on:keydown=move |event| {
                                                            if event.key() == "Enter" {
                                                                event.prevent_default();
                                                                add_retry_code();
                                                            }
                                                        }
                                                    />
                                                    <button
                                                        type="button"
                                                        on:click=move |_| add_retry_code()
                                                    >{move || labels.get().add_code}</button>
                                                </div>
                                            </div>
                                        })}
                                        <details
                                            class="models-backoff"
                                            open=move || retry_backoff_open.get()
                                            on:toggle=move |event| {
                                                retry_backoff_open.set(event_target_open(&event));
                                            }
                                        >
                                            <summary>{move || labels.get().retry_backoff}</summary>
                                            <div class="models-field">
                                                <label>{move || labels.get().initial_delay_ms}</label>
                                                <input
                                                    placeholder=effective.initial_delay.to_string()
                                                    prop:value=retry.initial_delay.clone().unwrap_or_default()
                                                    on:input=move |event| {
                                                        let value = event_target_value(&event);
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft
                                                                && let Some(retry) = draft.retry.as_mut()
                                                            {
                                                                retry.initial_delay = (!value.trim().is_empty()).then_some(value);
                                                            }
                                                        });
                                                    }
                                                />
                                            </div>
                                            <div class="models-field">
                                                <label>{move || labels.get().max_delay_ms}</label>
                                                <input
                                                    placeholder=effective.max_delay.to_string()
                                                    prop:value=retry.max_delay.clone().unwrap_or_default()
                                                    on:input=move |event| {
                                                        let value = event_target_value(&event);
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft
                                                                && let Some(retry) = draft.retry.as_mut()
                                                            {
                                                                retry.max_delay = (!value.trim().is_empty()).then_some(value);
                                                            }
                                                        });
                                                    }
                                                />
                                            </div>
                                            <div class="models-field">
                                                <label>{move || labels.get().jitter_ratio}</label>
                                                <input
                                                    placeholder=effective.jitter.to_string()
                                                    prop:value=retry.jitter.clone().unwrap_or_default()
                                                    on:input=move |event| {
                                                        let value = event_target_value(&event);
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft
                                                                && let Some(retry) = draft.retry.as_mut()
                                                            {
                                                                retry.jitter = (!value.trim().is_empty()).then_some(value);
                                                            }
                                                        });
                                                    }
                                                />
                                            </div>
                                        </details>
                                        {validation.map(|message| view! {
                                            <p class="models-error" role="alert">{message}</p>
                                        })}
                                    }.into_any()
                                }}
                            </details>
                        </div>
                        </details>
                        <details class="models-options" open>
                            <summary>{move || labels.get().model_options}</summary>
                        <div class="models-models-head">
                            <strong>{move || labels.get().models}</strong>
                            <button
                                on:click=move |_| discover()
                                disabled=move || busy.get() || discovering.get() || editing.get().is_some_and(|draft| draft.api_key_removal)
                            >
                                {move || if discovering.get() { labels.get().fetching } else { labels.get().fetch_available }}
                            </button>
                            <span class="tool">
                                {if declared {
                                    labels.get().custom_needs_one_model
                                } else {
                                    labels.get().empty_list_inherits
                                }}
                            </span>
                        </div>
                        {move || {
                            let Some(list) = candidates.get() else {
                                return view! { <span></span> }.into_any();
                            };
                            let filter = candidate_filter.get().to_lowercase();
                            let visible: Vec<DiscoveredModel> = list
                                .into_iter()
                                .filter(|model| {
                                    filter.is_empty()
                                        || model.id.to_lowercase().contains(&filter)
                                        || model.name.to_lowercase().contains(&filter)
                                })
                                .collect();
                            let checked_set = candidate_checked.get();
                            view! {
                                <div class="models-picker">
                                    <div class="models-picker-head">
                                        <strong>{lang.get_untracked().models_available_count(visible.len())}</strong>
                                        <input
                                            placeholder=move || labels.get().filter_models
                                            prop:value=move || candidate_filter.get()
                                            on:input=move |event| candidate_filter.set(event_target_value(&event))
                                        />
                                        <button on:click=move |_| {
                                            let ids = candidates.get_untracked().unwrap_or_default()
                                                .into_iter().map(|model| model.id).collect();
                                            candidate_checked.set(ids);
                                        }>{move || labels.get().select_all}</button>
                                        <button on:click=move |_| candidate_checked.set(std::collections::BTreeSet::new())>{move || labels.get().deselect_all}</button>
                                    </div>
                                    <div class="models-candidates">
                                        {visible.into_iter().map(|candidate| {
                                            let id = candidate.id.clone();
                                            let label = id.clone();
                                            let checked = checked_set.contains(&id);
                                            view! {
                                                <label class="models-check models-candidate">
                                                    <input
                                                        type="checkbox"
                                                        prop:checked=checked
                                                        on:change=move |event| {
                                                            let checked = event_target_checked(&event);
                                                            let id = id.clone();
                                                            candidate_checked.update(|set| {
                                                                if checked {
                                                                    set.insert(id.clone());
                                                                } else {
                                                                    set.remove(&id);
                                                                }
                                                            });
                                                        }
                                                    />
                                                    <span class="model-id">{label}</span>
                                                    <span class="tool">{candidate.name}</span>
                                                </label>
                                            }
                                        }).collect_view()}
                                    </div>
                                    <div class="row">
                                        <button on:click=move |_| apply_candidates()>{move || labels.get().update_list}</button>
                                        <button on:click=move |_| {
                                            candidates.set(None);
                                            candidate_checked.set(std::collections::BTreeSet::new());
                                        }>{move || labels.get().cancel}</button>
                                    </div>
                                </div>
                            }.into_any()
                        }}
                        <div class="models-model-list">
                            {move || {
                                let Some(draft) = editing.get() else {
                                    return view! { <span></span> }.into_any();
                                };
                                let custom = draft.custom;
                                let provider_name = if draft.display_name.trim().is_empty() {
                                    draft.id.clone()
                                } else {
                                    draft.display_name.clone()
                                };
                                let expanded_set = expanded_models.get();
                                // Duplicate ids are called out on the row before
                                // the user presses Save.
                                let mut counts = std::collections::BTreeMap::<String, usize>::new();
                                for model in &draft.models {
                                    let id = model.id.trim();
                                    if !id.is_empty() {
                                        *counts.entry(id.to_owned()).or_default() += 1;
                                    }
                                }
                                draft.models.iter().enumerate().map(|(index, model)| {
                                    let model_key = model.key;
                                    let expanded = expanded_set.contains(&model_key);
                                    let id_value = model.id.clone();
                                    let name_value = model.name.clone();
                                    let context_value = model.context_window.clone();
                                    let output_value = model.max_tokens.clone();
                                    let types = display_input(model);
                                    let text = types.text;
                                    let image = types.image;
                                    let model_id_for_use = model.id.clone();
                                    let provider_for_use = draft.id.clone();
                                    let provider_name = provider_name.clone();
                                    let model_for_remove = model_id_for_use.clone();
                                    let can_use = !custom && !model_id_for_use.trim().is_empty();
                                    let duplicate = counts
                                        .get(model.id.trim())
                                        .is_some_and(|count| *count > 1);
                                    let reasoning_on = reasoning_enabled(&model.reasoning_efforts);
                                    let level_rows = ordered_reasoning_entries(&model.reasoning_efforts);
                                    let toggle = move |_| {
                                        expanded_models.update(|set| {
                                            if !set.remove(&model_key) {
                                                set.insert(model_key);
                                            }
                                        });
                                    };
                                    view! {
                                        <div class="models-model-block" data-model-key=model_key.to_string()>
                                        <div class="models-model-row">
                                            <button
                                                class="models-drag"
                                                title=move || labels.get().reorder_model
                                                aria-label=move || labels.get().reorder_model
                                                draggable="true"
                                                on:dragstart=move |_| drag_index.set(Some(index))
                                                on:dragover=move |event| event.prevent_default()
                                                on:drop=move |event| {
                                                    event.prevent_default();
                                                    if let Some(from) = drag_index.get_untracked() {
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft {
                                                                move_model(&mut draft.models, from, index);
                                                            }
                                                        });
                                                    }
                                                    drag_index.set(None);
                                                }
                                                on:dragend=move |_| drag_index.set(None)
                                                on:keydown=move |event| {
                                                    let target = match event.key().as_str() {
                                                        "ArrowUp" if index > 0 => Some(index - 1),
                                                        "ArrowDown" => Some(index + 1),
                                                        _ => None,
                                                    };
                                                    if let Some(target) = target {
                                                        event.prevent_default();
                                                        editing.update(|draft| {
                                                            if let Some(draft) = draft
                                                                && target < draft.models.len()
                                                            {
                                                                move_model(&mut draft.models, index, target);
                                                            }
                                                        });
                                                    }
                                                }
                                            >"⋮⋮"</button>
                                            <button
                                                class="models-expand"
                                                aria-expanded=expanded
                                                title=move || if expanded { labels.get().collapse } else { labels.get().expand }
                                                on:click=toggle
                                            >{if expanded { "▾" } else { "▸" }}</button>
                                            <input
                                                class="model-id"
                                                placeholder=move || labels.get().model_id
                                                prop:value=id_value
                                                on:input=move |event| {
                                                    let value = event_target_value(&event);
                                                    editing.update(|draft| {
                                                        if let Some(draft) = draft
                                                            && let Some(model) = draft.models.get_mut(index)
                                                        {
                                                            model.id = value;
                                                        }
                                                    });
                                                }
                                            />
                                            <button
                                                title=move || labels.get().make_active
                                                disabled=move || busy.get() || !can_use
                                                on:click=move |_| {
                                                    // A level is declared per model, so switching
                                                    // resets it to the provider default.
                                                    activate(
                                                        provider_for_use.clone(),
                                                        model_id_for_use.clone(),
                                                        None,
                                                    );
                                                }
                                            >{move || labels.get().use_route}</button>
                                            <button
                                                title=move || labels.get().remove_row
                                                on:click=move |_| {
                                                    confirm.set(Some(ConfirmAction::Model {
                                                        name: provider_name.clone(),
                                                        index,
                                                        model_id: model_for_remove.clone(),
                                                    }));
                                                }
                                            >"×"</button>
                                        </div>
                                        {duplicate.then(|| view! {
                                            <p class="models-error">{labels.get().model_id_duplicate}</p>
                                        })}
                                        {expanded.then(|| view! {
                                            <div class="models-model-options">
                                                <div class="models-field">
                                                    <label>{move || labels.get().display_name}</label>
                                                    <input
                                                        class="model-name"
                                                        placeholder=move || labels.get().optional
                                                        prop:value=name_value
                                                        on:input=move |event| {
                                                            let value = event_target_value(&event);
                                                            editing.update(|draft| {
                                                                if let Some(draft) = draft
                                                                    && let Some(model) = draft.models.get_mut(index)
                                                                {
                                                                    model.name = value;
                                                                }
                                                            });
                                                        }
                                                    />
                                                </div>
                                                <div class="models-row-capacities">
                                                    <div class="models-field">
                                                        <label>{move || labels.get().context}</label>
                                                        <input
                                                            class="model-number"
                                                            placeholder="1M"
                                                            prop:value=context_value
                                                            on:input=move |event| {
                                                                let value = event_target_value(&event);
                                                                editing.update(|draft| {
                                                                    if let Some(draft) = draft
                                                                        && let Some(model) = draft.models.get_mut(index)
                                                                    {
                                                                        model.context_window = value;
                                                                    }
                                                                });
                                                            }
                                                        />
                                                    </div>
                                                    <div class="models-field">
                                                        <label>{move || labels.get().max_out}</label>
                                                        <input
                                                            class="model-number"
                                                            placeholder="128K"
                                                            prop:value=output_value
                                                            on:input=move |event| {
                                                                let value = event_target_value(&event);
                                                                editing.update(|draft| {
                                                                    if let Some(draft) = draft
                                                                        && let Some(model) = draft.models.get_mut(index)
                                                                    {
                                                                        model.max_tokens = value;
                                                                    }
                                                                });
                                                            }
                                                        />
                                                    </div>
                                                </div>
                                                <div class="models-field">
                                                    <label>{move || labels.get().input_types}</label>
                                                    <div class="models-inputs">
                                                        <label class="models-check">
                                                            <input
                                                                type="checkbox"
                                                                prop:checked=text
                                                                on:change=move |event| {
                                                                    let checked = event_target_checked(&event);
                                                                    let mut next = types;
                                                                    next.text = checked;
                                                                    if !next.empty() {
                                                                        editing.update(|draft| {
                                                                            if let Some(draft) = draft
                                                                                && let Some(model) = draft.models.get_mut(index)
                                                                            {
                                                                                model.input = Some(next);
                                                                            }
                                                                        });
                                                                    }
                                                                }
                                                            />
                                                            "text"
                                                        </label>
                                                        <label class="models-check">
                                                            <input
                                                                type="checkbox"
                                                                prop:checked=image
                                                                on:change=move |event| {
                                                                    let checked = event_target_checked(&event);
                                                                    let mut next = types;
                                                                    next.image = checked;
                                                                    if !next.empty() {
                                                                        editing.update(|draft| {
                                                                            if let Some(draft) = draft
                                                                                && let Some(model) = draft.models.get_mut(index)
                                                                            {
                                                                                model.input = Some(next);
                                                                            }
                                                                        });
                                                                    }
                                                                }
                                                            />
                                                            "image"
                                                        </label>
                                                        <span class="tool">{move || labels.get().input_inherited}</span>
                                                    </div>
                                                </div>
                                                <div class="models-reasoning">
                                                    <label class="models-check">
                                                        <input
                                                            type="checkbox"
                                                            prop:checked=reasoning_on
                                                            on:change=move |event| {
                                                                let checked = event_target_checked(&event);
                                                                let seed = snapshot.get_untracked();
                                                                editing.update(|draft| {
                                                                    if let Some(draft) = draft
                                                                        && let Some(model) = draft.models.get_mut(index)
                                                                    {
                                                                        let route = draft.id.clone();
                                                                        model.reasoning_efforts = Some(if checked {
                                                                            reasoning_seed(
                                                                                seed.as_ref(),
                                                                                &route,
                                                                                &model.id,
                                                                            )
                                                                        } else {
                                                                            json!(false)
                                                                        });
                                                                    }
                                                                });
                                                            }
                                                        />
                                                        {move || labels.get().reasoning_levels}
                                                    </label>
                                                    {reasoning_on.then(|| view! {
                                                        <div class="models-levels">
                                                            {level_rows.iter().enumerate().map(|(level_index, (level, value))| {
                                                                let level_value = level.clone();
                                                                let api_value = value.clone();
                                                                let old_level = level.clone();
                                                                let old_value = value.clone();
                                                                let off = level == "off";
                                                                view! {
                                                                    <div class="models-level-row">
                                                                        <select
                                                                            prop:value=level_value
                                                                            on:change=move |event| {
                                                                                let selected = event_target_value(&event);
                                                                                editing.update(|draft| {
                                                                                    if let Some(draft) = draft
                                                                                        && let Some(model) = draft.models.get_mut(index)
                                                                                    {
                                                                                        let mut rows = ordered_reasoning_entries(&model.reasoning_efforts);
                                                                                        let duplicate = rows.iter().enumerate().any(|(position, (used, _))| position != level_index && *used == selected);
                                                                                        if !duplicate && let Some(row) = rows.get_mut(level_index) {
                                                                                            let value = reasoning_value_after_change(&old_level, &old_value, &selected);
                                                                                            row.0 = selected;
                                                                                            row.1 = value;
                                                                                        }
                                                                                        let original = model.reasoning_efforts.clone();
                                                                                        model.reasoning_efforts = Some(reasoning_object_with(&rows, &original));
                                                                                    }
                                                                                });
                                                                            }
                                                                        >
                                                                            {REASONING_LEVELS.iter().map(|choice| view! { <option value=*choice>{*choice}</option> }).collect_view()}
                                                                        </select>
                                                                        <input
                                                                            placeholder=move || labels.get().api_value
                                                                            disabled=off
                                                                            prop:value=api_value
                                                                            on:input=move |event| {
                                                                                let value = event_target_value(&event);
                                                                                editing.update(|draft| {
                                                                                    if let Some(draft) = draft
                                                                                        && let Some(model) = draft.models.get_mut(index)
                                                                                    {
                                                                                        let mut rows = ordered_reasoning_entries(&model.reasoning_efforts);
                                                                                        if let Some(row) = rows.get_mut(level_index) {
                                                                                            row.1 = value;
                                                                                        }
                                                                                        let original = model.reasoning_efforts.clone();
                                                                                        model.reasoning_efforts = Some(reasoning_object_with(&rows, &original));
                                                                                    }
                                                                                });
                                                                            }
                                                                        />
                                                                        <button on:click=move |_| {
                                                                            editing.update(|draft| {
                                                                                if let Some(draft) = draft
                                                                                    && let Some(model) = draft.models.get_mut(index)
                                                                                {
                                                                                    let mut rows = ordered_reasoning_entries(&model.reasoning_efforts);
                                                                                    if level_index < rows.len() {
                                                                                        let _ = rows.remove(level_index);
                                                                                    }
                                                                                    let original = model.reasoning_efforts.clone();
                                                                                    model.reasoning_efforts = Some(reasoning_object_with(&rows, &original));
                                                                                }
                                                                            });
                                                                        }>"×"</button>
                                                                    </div>
                                                                }
                                                            }).collect_view()}
                                                            <div class="row">
                                                                <button on:click=move |_| {
                                                                    editing.update(|draft| {
                                                                        if let Some(draft) = draft
                                                                            && let Some(model) = draft.models.get_mut(index)
                                                                        {
                                                                            let mut rows = ordered_reasoning_entries(&model.reasoning_efforts);
                                                                            if let Some(level) = REASONING_LEVELS.iter().find(|candidate| !rows.iter().any(|(used, _)| used == *candidate)) {
                                                                                rows.push(((*level).to_owned(), (*level).to_owned()));
                                                                            }
                                                                            let original = model.reasoning_efforts.clone();
                                                                            model.reasoning_efforts = Some(reasoning_object_with(&rows, &original));
                                                                        }
                                                                    });
                                                                }>{move || labels.get().add_level}</button>
                                                                {level_rows.is_empty().then(|| view! { <span class="tool">{move || labels.get().at_least_one_level}</span> })}
                                                            </div>
                                                        </div>
                                                    })}
                                                </div>
                                            </div>
                                        })}
                                        </div>
                                    }
                                }).collect_view().into_any()
                            }}
                        </div>
                        <div class="row">
                            <button on:click=move |_| {
                                editing.update(|draft| {
                                    if let Some(draft) = draft {
                                        draft.models.push(ModelDraft {
                                            key: next_model_key(),
                                            id: String::new(),
                                            name: String::new(),
                                            context_window: String::new(),
                                            max_tokens: String::new(),
                                            input: None,
                                            input_default: Vec::new(),
                                            reasoning_efforts: None,
                                        });
                                    }
                                });
                            }>{move || labels.get().add_model}</button>
                            {move || (!editing.get().is_some_and(|draft| draft.declared)).then(|| view! {
                                <button on:click=move |_| {
                                    editing.update(|draft| { if let Some(draft) = draft { draft.models.clear(); } });
                                }>{move || labels.get().restore_catalog}</button>
                            })}
                        </div>
                        </details>
                        <div class="row">
                            <button
                                class="primary"
                                on:click=move |_| save()
                                disabled=move || busy.get() || editing.get().is_some_and(|draft| {
                                    draft.retry.as_ref().is_some_and(|retry| {
                                        retry_validation(retry, lang.get_untracked()).is_err()
                                    })
                                })
                            >{move || labels.get().save}</button>
                            <button on:click=move |_| {
                                editing.set(None);
                                candidates.set(None);
                                candidate_checked.set(std::collections::BTreeSet::new());
                                confirm.set(None);
                                load();
                            }>{move || labels.get().cancel}</button>
                        </div>
                    </div>
                }.into_any()
            }}

            <div class="row models-add">
                <button
                    class="primary"
                    on:click=move |_| {
                        add_open.set(true);
                        catalog_mounted.set(true);
                        let has_catalog = !addable().is_empty();
                        if !has_catalog {
                            custom_mounted.set(true);
                        }
                        add_mode.set(if has_catalog { "catalog".into() } else { "custom".into() });
                    }
                >{move || labels.get().add_provider}</button>
            </div>
            {move || add_open.get().then(|| {
                let catalog_available = !addable().is_empty();
                let locked = busy.get() || discovering.get();
                let mode = add_mode.get();
                view! {
                    <div class="models-add-card">
                        <div class="models-mode" role="tablist">
                            <button
                                role="tab"
                                class:active=move || add_mode.get() == "catalog"
                                disabled=locked || !catalog_available
                                title=move || if catalog_available { String::new() } else { labels.get().all_catalog_added.to_owned() }
                                on:click=move |_| {
                                    catalog_mounted.set(true);
                                    add_mode.set("catalog".into());
                                }
                            >{move || labels.get().catalog_provider}</button>
                            <button
                                role="tab"
                                class:active=move || add_mode.get() == "custom"
                                disabled=locked
                                on:click=move |_| {
                                    custom_mounted.set(true);
                                    add_mode.set("custom".into());
                                }
                            >{move || labels.get().custom_model_api}</button>
                        </div>
                        <p class="tool">
                            {if mode == "catalog" {
                                labels.get().catalog_purpose
                            } else {
                                labels.get().custom_purpose
                            }}
                        </p>
                        {catalog_mounted.get().then(|| view! {
                            <div class="models-add-panel" hidden=move || add_mode.get() != "catalog">
                                {(!catalog_available).then(|| view! {
                                    <p class="tool">{move || labels.get().all_catalog_added}</p>
                                })}
                                {catalog_available.then(|| view! {
                                    <div class="row">
                                        <select
                                            prop:value=move || add_choice.get()
                                            on:change=move |event| add_choice.set(event_target_value(&event))
                                        >
                                            <option value="">{move || labels.get().choose_catalog_provider}</option>
                                            {addable().into_iter().map(|entry| {
                                                let id = entry.id.clone();
                                                let label = format!("{} · {}", entry.display_name, entry.id);
                                                view! { <option value=id>{label}</option> }
                                            }).collect_view()}
                                        </select>
                                        <button
                                            on:click=move |_| add_catalog()
                                            disabled=move || busy.get() || add_choice.get().is_empty()
                                        >{move || labels.get().add}</button>
                                    </div>
                                })}
                            </div>
                        })}
                        {custom_mounted.get().then(|| view! {
                            <div class="models-add-panel" hidden=move || add_mode.get() != "custom">
                                <p class="tool">{move || labels.get().custom_purpose}</p>
                                <button on:click=move |_| add_custom() disabled=move || busy.get()>
                                    {move || labels.get().new_custom_provider}
                                </button>
                            </div>
                        })}
                        <div class="row">
                            <button on:click=move |_| {
                                add_open.set(false);
                                add_choice.set(String::new());
                            }>{move || labels.get().cancel}</button>
                        </div>
                    </div>
                }.into_any()
            })}
            {move || confirm.get().map(|action| {
                let (title, body) = match &action {
                    ConfirmAction::Provider { name, .. } => (
                        labels.get().delete_provider.to_owned(),
                        lang.get_untracked().models_delete_provider_confirm(name),
                    ),
                    ConfirmAction::Model { name, model_id, .. } => (
                        labels.get().delete_model.to_owned(),
                        lang.get_untracked().models_delete_model_confirm(model_id, name),
                    ),
                };
                let action_for_delete = action.clone();
                let aria_label = title.clone();
                view! {
                    <div class="models-modal" role="presentation">
                        <div class="models-modal-card" role="dialog" aria-modal="true" aria-label=aria_label>
                            <h4>{title}</h4>
                            <p>{body}</p>
                            <div class="row">
                                <button
                                    class="danger"
                                    disabled=move || busy.get()
                                    on:click=move |_| {
                                        match &action_for_delete {
                                            ConfirmAction::Provider { route, .. } => delete(route.clone()),
                                            ConfirmAction::Model { index, .. } => {
                                                editing.update(|draft| {
                                                    if let Some(draft) = draft
                                                        && *index < draft.models.len()
                                                    {
                                                        let _ = draft.models.remove(*index);
                                                    }
                                                });
                                            }
                                        }
                                        confirm.set(None);
                                    }
                                >{move || labels.get().delete}</button>
                                <button on:click=move |_| confirm.set(None)>{move || labels.get().cancel}</button>
                            </div>
                        </div>
                    </div>
                }
            })}
            <SlotRegion region="settings.models.footer" />
            <p class="tool models-status">{move || status.get()}</p>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> ProviderDraft {
        ProviderDraft {
            id: "deepseek-official".into(),
            display_name: "DeepSeek API".into(),
            protocol: "anthropic-messages".into(),
            base_url: String::new(),
            api_key_env: "DEEPSEEK_API_KEY".into(),
            key_reference_source: "catalog".into(),
            models: vec![ModelDraft {
                key: next_model_key(),
                id: "deepseek-flash".into(),
                name: "Flash".into(),
                context_window: "1000000".into(),
                max_tokens: String::new(),
                input: Some(InputTypes {
                    text: true,
                    image: true,
                }),
                input_default: Vec::new(),
                reasoning_efforts: Some(json!({"high": "high"})),
            }],
            retry: None,
            api_key: String::new(),
            api_key_saved: false,
            api_key_removal: false,
            api_key_mask: None,
            api_key_source: None,
            missing_variable: None,
            configured: false,
            custom: false,
            declared: false,
            account: false,
            default_base_url: Some("https://api.deepseek.com/anthropic".into()),
            default_api_key_env: Some("DEEPSEEK_API_KEY".into()),
        }
    }

    #[test]
    fn draft_body_rejects_bad_endpoints_keys_and_models() {
        let mut value = draft();
        value.base_url = "ftp://example".into();
        assert!(draft_body(&value, Lang::En).is_err());

        let mut value = draft();
        value.api_key_env = "lower-case".into();
        assert!(draft_body(&value, Lang::En).is_err());

        let mut value = draft();
        value.models[0].context_window = "1.5".into();
        assert!(draft_body(&value, Lang::En).is_err());

        let mut value = draft();
        value.models.push(value.models[0].clone());
        assert!(draft_body(&value, Lang::En).is_err());
    }

    #[test]
    fn draft_body_preserves_reasoning_levels_and_input_types() {
        let body = draft_body(&draft(), Lang::En).expect("valid draft");
        assert_eq!(body["protocol"], "anthropic-messages");
        assert_eq!(body["api_key_env"], "DEEPSEEK_API_KEY");
        assert!(body["base_url"].is_null());
        assert_eq!(body["models"][0]["context_window"], 1_000_000);
        assert_eq!(body["models"][0]["input"], json!(["text", "image"]));
        assert_eq!(body["models"][0]["reasoning_efforts"]["high"], "high");
    }

    #[test]
    fn a_catalog_draft_starts_from_its_default_models() {
        let entry = CatalogEntry {
            id: "openai".into(),
            display_name: "OpenAI".into(),
            protocol: "openai-chat".into(),
            default_base_url: Some("https://api.openai.com/v1".into()),
            api_key_env: Some("OPENAI_API_KEY".into()),
            models: vec![
                CatalogModel {
                    id: "gpt-4o-mini".into(),
                    name: "GPT-4o mini".into(),
                    ..CatalogModel::default()
                },
                CatalogModel {
                    id: "gpt-4o".into(),
                    name: "GPT-4o".into(),
                    ..CatalogModel::default()
                },
            ],
            ..CatalogEntry::default()
        };
        let draft = ProviderDraft::from_catalog(&entry);
        assert_eq!(draft.models.len(), 2);
        assert_eq!(draft.models[1].id, "gpt-4o");
        assert_eq!(draft.api_key_env, "OPENAI_API_KEY");
        assert!(
            draft
                .models
                .iter()
                .all(|model| model.input.is_none() && display_input(model).text)
        );
        // The OpenAI routes declare no levels, so the draft keeps the field
        // absent rather than inventing a declaration.
        assert!(
            draft
                .models
                .iter()
                .all(|model| model.reasoning_efforts.is_none())
        );
    }

    #[test]
    fn a_catalog_draft_carries_the_levels_the_catalog_declares() {
        let levels = ["off", "low", "high", "max"];
        let entry = CatalogEntry {
            id: "deepseek-official".into(),
            display_name: "DeepSeek API".into(),
            protocol: "anthropic-messages".into(),
            models: vec![CatalogModel {
                id: "deepseek-flash".into(),
                name: "DeepSeek Flash".into(),
                input: vec!["text".into()],
                reasoning_levels: levels.iter().map(|level| (*level).to_owned()).collect(),
            }],
            ..CatalogEntry::default()
        };
        let draft = ProviderDraft::from_catalog(&entry);
        let efforts = draft.models[0]
            .reasoning_efforts
            .clone()
            .expect("a declaration");
        assert!(reasoning_enabled(&Some(efforts.clone())));
        let entries = reasoning_entries(&Some(efforts));
        // The map itself does not carry an order; the control reimposes the
        // escalation order the catalog declared.
        let declared: Vec<String> = entries.iter().map(|(level, _)| level.clone()).collect();
        assert_eq!(offered_levels(&declared), levels);
        assert!(entries.iter().all(|(level, value)| level == value));
        // The levels the catalog leaves out are declared unsupported, so the
        // config layer's defaults cannot offer them.
        let full = draft.models[0]
            .reasoning_efforts
            .clone()
            .expect("a declaration");
        for level in REASONING_LEVELS {
            if levels.contains(&level) {
                assert_eq!(full[level], Value::String(level.to_owned()), "{level}");
            } else {
                assert!(full[level].is_null(), "{level} must be declared null");
            }
        }
    }

    fn levels_of(value: &Value) -> Vec<String> {
        let declared: Vec<String> = reasoning_entries(&Some(value.clone()))
            .into_iter()
            .map(|(level, _)| level)
            .collect();
        offered_levels(&declared)
    }

    #[test]
    fn turning_reasoning_on_follows_the_catalog() {
        let snapshot: ModelsSnapshot = serde_json::from_value(json!({
            "catalog": [{
                "id": "deepseek-account",
                "models": [{
                    "id": "deepseek-flash",
                    "reasoning_levels": ["off", "low", "high", "max"]
                }]
            }]
        }))
        .expect("a catalog snapshot");

        // The catalog's list wins: `medium` would be rejected by the endpoint
        // and `max` would otherwise be dropped.
        let seeded = reasoning_seed(Some(&snapshot), "deepseek-account", "deepseek-flash");
        assert_eq!(levels_of(&seeded), ["off", "low", "high", "max"]);
        assert!(seeded["medium"].is_null());
        assert!(seeded["minimal"].is_null());

        // A model the catalog does not describe keeps the generic default, as
        // does a snapshot that has not arrived yet.
        assert_eq!(
            levels_of(&reasoning_seed(
                Some(&snapshot),
                "deepseek-account",
                "custom-model"
            )),
            ["off", "low", "medium", "high"]
        );
        assert_eq!(
            levels_of(&reasoning_seed(None, "deepseek-account", "deepseek-flash")),
            ["off", "low", "medium", "high"]
        );
    }

    #[test]
    fn reasoning_rows_round_trip_and_refuse_bad_declarations() {
        let entries = vec![
            ("off".to_owned(), "off".to_owned()),
            ("high".to_owned(), "high".to_owned()),
        ];
        let value = reasoning_object(&entries);
        assert!(reasoning_enabled(&Some(value.clone())));
        let round = reasoning_entries(&Some(value));
        assert_eq!(round.len(), 2);
        assert!(round.contains(&("off".to_owned(), "off".to_owned())));
        assert!(round.contains(&("high".to_owned(), "high".to_owned())));

        let mut value = draft();
        value.models[0].reasoning_efforts = Some(json!({}));
        assert!(draft_body(&value, Lang::En).is_err());

        let mut value = draft();
        value.models[0].reasoning_efforts = Some(json!({"banana": "high"}));
        assert!(draft_body(&value, Lang::En).is_err());

        let mut value = draft();
        value.models[0].reasoning_efforts = Some(json!({"high": "  "}));
        assert!(draft_body(&value, Lang::En).is_err());

        let mut value = draft();
        value.models[0].reasoning_efforts = Some(json!(true));
        assert!(draft_body(&value, Lang::En).is_err());

        let mut value = draft();
        value.models[0].reasoning_efforts = Some(json!(false));
        assert!(draft_body(&value, Lang::En).is_ok());
    }

    #[test]
    fn an_unsupported_level_survives_an_edit_and_still_saves() {
        let original = Some(json!({"off": "off", "medium": null, "high": "high"}));
        // The editor only renders the levels that carry a value.
        let mut rows = reasoning_entries(&original);
        assert_eq!(rows.len(), 2);
        let high = rows
            .iter()
            .position(|(level, _)| level == "high")
            .expect("the supported high level renders");
        rows[high].1 = "gpt-high".to_owned();
        let saved = reasoning_object_with(&rows, &original);
        assert_eq!(saved["medium"], Value::Null);
        assert_eq!(saved["high"], "gpt-high");
        assert_eq!(saved["off"], "off");

        // The server accepts the post: `null` is a declaration, not an error.
        let mut value = draft();
        value.models[0].reasoning_efforts = Some(saved);
        assert!(draft_body(&value, Lang::En).is_ok());
    }

    #[test]
    fn offered_levels_follow_the_declaration_and_the_escalation_order() {
        // Declared order in the map is not the order the control shows.
        let declared = vec!["high".to_owned(), "off".to_owned(), "low".to_owned()];
        assert_eq!(offered_levels(&declared), ["off", "low", "high"]);

        // A model that declares nothing gets no control at all.
        assert!(offered_levels(&[]).is_empty());
        // One level is not a choice.
        assert_eq!(offered_levels(&["off".to_owned()]), ["off"]);
        // Unknown declarations are dropped rather than shown and rejected later.
        assert_eq!(
            offered_levels(&["banana".to_owned(), "max".to_owned()]),
            ["max"]
        );
    }

    #[test]
    fn an_active_request_only_sends_a_selected_level() {
        let default = serde_json::to_value(ActiveRequest {
            provider: "deepseek".into(),
            model: "deepseek-flash".into(),
            reasoning_effort: None,
        })
        .expect("body");
        assert_eq!(
            default,
            json!({"provider": "deepseek", "model": "deepseek-flash"})
        );

        let selected = serde_json::to_value(ActiveRequest {
            provider: "deepseek".into(),
            model: "deepseek-flash".into(),
            reasoning_effort: Some("high".into()),
        })
        .expect("body");
        assert_eq!(
            selected,
            json!({"provider": "deepseek", "model": "deepseek-flash", "reasoning_effort": "high"})
        );
    }

    #[test]
    fn the_active_selection_reads_the_stored_level() {
        let selection: ActiveSelection = serde_json::from_value(json!({
            "provider": "deepseek",
            "model": "deepseek-flash",
            "reasoning_effort": "max"
        }))
        .expect("selection");
        assert_eq!(selection.reasoning_effort.as_deref(), Some("max"));

        // Older servers omit the field; that is the provider default.
        let selection: ActiveSelection =
            serde_json::from_value(json!({"provider": "deepseek", "model": "flash"}))
                .expect("selection");
        assert_eq!(selection.reasoning_effort, None);
    }

    fn candidate(id: &str) -> DiscoveredModel {
        DiscoveredModel {
            id: id.to_owned(),
            name: id.to_owned(),
            ..DiscoveredModel::default()
        }
    }

    fn model_row(id: &str) -> ModelDraft {
        ModelDraft {
            key: next_model_key(),
            id: id.to_owned(),
            name: String::new(),
            context_window: String::new(),
            max_tokens: String::new(),
            input: None,
            input_default: Vec::new(),
            reasoning_efforts: None,
        }
    }

    #[test]
    fn discovery_merges_checked_candidates_and_keeps_unlisted_rows() {
        let selected = std::collections::BTreeSet::from(["new".to_owned()]);
        let merged = merge_discovered(
            &[model_row("kept"), model_row("listed")],
            &[candidate("listed"), candidate("new")],
            &selected,
            Lang::En,
        )
        .expect("merge");
        let ids: Vec<&str> = merged.iter().map(|model| model.id.as_str()).collect();
        assert_eq!(ids, vec!["kept", "new"]);

        let empty =
            merge_discovered(&[], &[candidate("new")], &selected, Lang::En).expect("first add");
        assert_eq!(empty[0].id, "new");

        let refused = merge_discovered(
            &[model_row("listed")],
            &[candidate("listed")],
            &std::collections::BTreeSet::new(),
            Lang::En,
        );
        assert!(refused.is_err());
    }

    #[test]
    fn derives_conventional_key_references() {
        assert_eq!(
            derive_key_ref("deepseek-official"),
            "DEEPSEEK_OFFICIAL_API_KEY"
        );
        assert_eq!(derive_key_ref("my_gateway"), "MY_GATEWAY_API_KEY");
        assert_eq!(derive_key_ref("a.b c"), "A_B_C_API_KEY");
    }

    #[test]
    fn provider_card_owner_addresses_the_route_as_the_settings_namespace() {
        let row = ProviderRow {
            id: "zeta-gateway".into(),
            display_name: "Zeta Gateway".into(),
            protocol: "openai-chat".into(),
            configured: true,
            active: true,
            declared: true,
            effective_base_url: Some("https://zeta.example/v1".into()),
            base_url_env: vec!["ZETA_BASE_URL".into()],
            credential_configured: Some(true),
            ..ProviderRow::default()
        };
        let owner = provider_card_owner(&row);
        assert_eq!(owner["provider"]["settingsNs"], "zeta-gateway");
        assert_eq!(owner["provider"]["settingsPath"], json!([]));
        assert_eq!(owner["provider"]["baseURLEnv"], json!(["ZETA_BASE_URL"]));
        assert_eq!(owner["configured"], true);
        assert_eq!(owner["keyConfigured"], true);
    }

    #[test]
    fn fallback_hints_name_only_variables_the_adapter_reads() {
        assert_eq!(
            fallback_env("anthropic-messages", "DSH_DEEPSEEK_TOKEN"),
            vec!["DEEPSEEK_API_KEY"]
        );
        assert_eq!(
            fallback_env("openai-chat", "ROUTERAI_API_KEY"),
            vec!["OPENAI_API_KEY"]
        );
        assert!(fallback_env("unknown-protocol", "X_API_KEY").is_empty());
    }

    #[test]
    fn live_snapshots_never_move_the_revision_backwards() {
        let current = ModelsSnapshot {
            revision: 3,
            credentials_revision: 2,
            ..ModelsSnapshot::default()
        };
        let older = ModelsSnapshot {
            revision: 2,
            credentials_revision: 2,
            ..ModelsSnapshot::default()
        };
        assert_eq!(
            merge_snapshot(Some(current.clone()), older.clone())
                .expect("snapshot")
                .revision,
            3
        );
        // The credentials document has its own revision: a key write must not
        // be dropped just because no profile changed.
        let newer_credentials = ModelsSnapshot {
            revision: 3,
            credentials_revision: 3,
            ..ModelsSnapshot::default()
        };
        assert_eq!(
            merge_snapshot(Some(current), newer_credentials)
                .expect("snapshot")
                .credentials_revision,
            3
        );
        assert_eq!(merge_snapshot(None, older).expect("snapshot").revision, 2);
    }

    #[test]
    fn provider_feed_frames_parse_only_the_snapshot_shape() {
        let data = r#"{"type":"providers","snapshot":{"revision":4,"credentials_revision":1,"active":{"provider":"openai","model":"m"},"providers":[{"id":"openai","key_env_fallbacks":["OPENAI_API_KEY"]}]}}"#;
        let parsed = parse_provider_snapshot(data).expect("snapshot");
        assert_eq!(parsed.revision, 4);
        assert_eq!(parsed.active.model, "m");
        assert_eq!(parsed.providers[0].key_env_fallbacks, vec!["OPENAI_API_KEY".to_owned()]);
        assert!(parse_provider_snapshot(r#"{"type":"apply_error","error":"x"}"#).is_none());
        assert!(parse_provider_snapshot("not json").is_none());
    }

    #[test]
    fn typed_keys_refuse_environment_lines_and_quotes() {
        assert!(valid_api_key("sk-1234567890"));
        assert!(valid_api_key("  sk-1234567890  "));
        assert!(!valid_api_key(""));
        assert!(!valid_api_key("has space"));
        assert!(!valid_api_key("DEEPSEEK_API_KEY=sk-123"));
        assert!(!valid_api_key("\"sk-123\""));
        assert!(!valid_api_key("'sk-123'"));
        assert!(valid_api_key("sk-abc=def"));
    }

    #[test]
    fn a_declared_draft_sends_its_display_name_but_a_catalog_draft_does_not() {
        let mut custom = draft();
        custom.custom = true;
        custom.declared = true;
        custom.api_key_env = String::new();
        custom.display_name = "Acme Gateway".into();
        let body = draft_body(&custom, Lang::En).expect("body");
        assert_eq!(body["display_name"], "Acme Gateway");
        assert_eq!(body["protocol"], "anthropic-messages");

        custom.custom = false;
        custom.declared = false;
        let body = draft_body(&custom, Lang::En).expect("body");
        assert!(body["display_name"].is_null());

        custom.custom = true;
        custom.declared = true;
        custom.display_name = "  ".into();
        let body = draft_body(&custom, Lang::En).expect("body");
        assert!(body["display_name"].is_null());
    }

    #[test]
    fn retry_drafts_round_trip_and_keep_inherited_fields_absent() {
        let stored = json!({
            "mode": "normal",
            "max_retries": 3,
            "retryable_codes": ["RATE_LIMIT", "SERVER"],
            "backoff": {"initial_delay_ms": 250, "max_delay_ms": 2500, "jitter_ratio": 0.2}
        });
        let draft = RetryDraft::from_value(&stored).expect("retry draft");
        assert_eq!(draft.mode, "normal");
        assert_eq!(draft.max_retries.as_deref(), Some("3"));
        assert_eq!(
            draft.codes,
            Some(vec!["RATE_LIMIT".to_owned(), "SERVER".to_owned()])
        );
        assert_eq!(draft.initial_delay.as_deref(), Some("250"));
        assert_eq!(draft.max_delay.as_deref(), Some("2500"));
        assert_eq!(draft.jitter.as_deref(), Some("0.2"));
        let body = retry_body(&draft, Lang::En).expect("valid retry");
        assert_eq!(body["mode"], "normal");
        assert_eq!(body["max_retries"], 3);
        assert_eq!(body["backoff"]["initial_delay_ms"], 250);

        // A draft with no stored fields writes the inherited policy back as
        // `null`, so the adapter defaults keep applying.
        let inherited = RetryDraft::new("normal");
        assert!(inherited.is_inherited());
        assert!(
            retry_body(&inherited, Lang::En)
                .expect("inherited")
                .is_null()
        );

        // A single changed field stays explicit; the rest remains inherited.
        let mut partial = RetryDraft::new("normal");
        partial.max_retries = Some("7".into());
        let body = retry_body(&partial, Lang::En).expect("partial");
        assert_eq!(body["max_retries"], 7);
        assert!(body.get("retryable_codes").is_none());
        assert!(body["backoff"].is_null());

        let mut invalid = draft.clone();
        invalid.codes = Some(Vec::new());
        assert!(matches!(
            retry_body(&invalid, Lang::En),
            Err(message) if message.contains("at least one")
        ));
        let mut invalid = draft.clone();
        invalid.initial_delay = Some("5000".into());
        invalid.max_delay = Some("1000".into());
        assert!(matches!(
            retry_body(&invalid, Lang::En),
            Err(message) if message.contains("exceed")
        ));
        let mut invalid = draft.clone();
        invalid.jitter = Some("2".into());
        assert!(retry_body(&invalid, Lang::En).is_err());

        let always = RetryDraft {
            mode: "always".into(),
            ..draft
        };
        let body = retry_body(&always, Lang::En).expect("always policy");
        assert_eq!(body["mode"], "always");
        assert!(body["retryable_codes"].is_null());
    }

    #[test]
    fn model_rows_default_to_text_and_keep_reasoning() {
        let model = ModelInfo {
            id: "custom".into(),
            reasoning_efforts: Some(json!({"low": "low"})),
            ..ModelInfo::default()
        };
        let draft = model_draft(&model);
        // An empty profile field inherits; the editor falls back to text.
        assert!(draft.input.is_none());
        let shown = display_input(&draft);
        assert!(shown.text);
        assert!(!shown.image);
        assert_eq!(draft.reasoning_efforts, Some(json!({"low": "low"})));
    }

    #[test]
    fn input_inheritance_is_preserved_until_the_checkboxes_are_used() {
        let mut provider = draft();
        provider.models[0].input = None;
        let body = draft_body(&provider, Lang::En).expect("body");
        assert_eq!(body["models"][0]["input"], json!([]));

        provider.models[0].input = Some(InputTypes {
            text: false,
            image: true,
        });
        let body = draft_body(&provider, Lang::En).expect("body");
        assert_eq!(body["models"][0]["input"], json!(["image"]));

        provider.models[0].input = Some(InputTypes {
            text: false,
            image: false,
        });
        assert!(draft_body(&provider, Lang::En).is_err());
    }

    #[test]
    fn discovery_keeps_capacities_and_input_types_of_new_rows() {
        let candidate = DiscoveredModel {
            id: "new".into(),
            name: "New".into(),
            context_window: Some(128_000),
            max_tokens: Some(8_192),
            input: vec!["image".into()],
        };
        let existing = model_row("kept");
        let merged = merge_discovered(
            &[existing],
            &[candidate],
            &std::collections::BTreeSet::from(["new".to_owned()]),
            Lang::En,
        )
        .expect("merge");
        let added = merged
            .iter()
            .find(|model| model.id == "new")
            .expect("new row");
        assert_eq!(added.context_window, "128000");
        assert_eq!(added.max_tokens, "8192");
        assert_eq!(
            added.input,
            Some(InputTypes {
                text: false,
                image: true
            })
        );
        // Rows the reply does not list keep their fields untouched.
        let kept = merged
            .iter()
            .find(|model| model.id == "kept")
            .expect("kept");
        assert!(kept.input.is_none());
    }

    #[test]
    fn reordering_keeps_every_model_field() {
        let mut models = vec![model_row("a"), model_row("b"), model_row("c")];
        models[0].name = "A".into();
        move_model(&mut models, 0, 2);
        let ids: Vec<&str> = models.iter().map(|model| model.id.as_str()).collect();
        assert_eq!(ids, ["b", "c", "a"]);
        assert_eq!(models[2].name, "A");
        move_model(&mut models, 99, 0);
        assert_eq!(models.len(), 3);
    }

    #[test]
    fn reasoning_rows_follow_escalation_and_reset_values_correctly() {
        let value = Some(json!({
            "max": "max",
            "off": "off",
            "high": "gpt-high",
            "low": "low"
        }));
        let levels: Vec<String> = ordered_reasoning_entries(&value)
            .into_iter()
            .map(|(level, _)| level)
            .collect();
        assert_eq!(levels, ["off", "low", "high", "max"]);
        assert_eq!(
            reasoning_value_after_change("high", "high", "medium"),
            "medium"
        );
        assert_eq!(
            reasoning_value_after_change("high", "gpt-high", "medium"),
            "gpt-high"
        );
        assert_eq!(
            reasoning_value_after_change("high", "custom", "medium"),
            "custom"
        );
        assert_eq!(
            reasoning_value_after_change("medium", "custom", "off"),
            "off"
        );
        assert_eq!(reasoning_value_after_change("off", "off", "low"), "low");
    }
}
