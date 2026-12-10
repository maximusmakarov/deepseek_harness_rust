//! Data model and edit drafts of the Models settings section.
//!
//! `models.yaml` snapshots and catalog entries are deserialized into these
//! types; drafts are the editable copies a card holds until Save. Fields are
//! crate-visible because the view and the request builders live in sibling
//! modules.

use std::sync::atomic::{AtomicU64, Ordering};

use dshr_i18n::{Lang, ModelsLabels};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct ActiveSelection {
    #[serde(default)]
    pub(crate) provider: String,
    #[serde(default)]
    pub(crate) model: String,
    /// The stored level; absent means the provider's own default.
    #[serde(default)]
    pub(crate) reasoning_effort: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct CatalogModel {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) input: Vec<String>,
    /// Levels the catalog offers for this model, in escalation order.
    #[serde(default)]
    pub(crate) reasoning_levels: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct CatalogEntry {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) display_name: String,
    #[serde(default)]
    pub(crate) protocol: String,
    #[serde(default)]
    pub(crate) default_base_url: Option<String>,
    #[serde(default)]
    pub(crate) api_key_env: Option<String>,
    #[serde(default)]
    pub(crate) account: bool,
    #[serde(default)]
    pub(crate) summary: String,
    #[serde(default)]
    pub(crate) models: Vec<CatalogModel>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct ModelInfo {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) name: Option<String>,
    #[serde(default)]
    pub(crate) context_window: Option<u64>,
    #[serde(default)]
    pub(crate) max_tokens: Option<u32>,
    #[serde(default)]
    pub(crate) input: Vec<String>,
    /// Input types the catalog declares for a model whose profile leaves the
    /// field empty; the editor shows these as the inherited checkboxes.
    #[serde(default)]
    pub(crate) input_default: Vec<String>,
    #[serde(default)]
    pub(crate) reasoning_efforts: Option<Value>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct ProviderRow {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) display_name: String,
    #[serde(default)]
    pub(crate) protocol: String,
    #[serde(default)]
    pub(crate) configured: bool,
    #[serde(default)]
    pub(crate) removable: bool,
    #[serde(default)]
    pub(crate) active: bool,
    #[serde(default)]
    pub(crate) base_url: Option<String>,
    #[serde(default)]
    pub(crate) effective_base_url: Option<String>,
    #[serde(default)]
    pub(crate) base_url_env: Vec<String>,
    #[serde(default)]
    pub(crate) api_key_env: Option<String>,
    /// Reference the row's key would be written to, with its provenance.
    #[serde(default)]
    pub(crate) key_reference: String,
    #[serde(default)]
    pub(crate) key_reference_source: String,
    /// Variables the runtime tries after the effective key reference.
    #[serde(default)]
    pub(crate) key_env_fallbacks: Vec<String>,
    /// The variable a missing key names, when the reference is confirmed absent.
    #[serde(default)]
    pub(crate) missing_variable: Option<String>,
    #[serde(default)]
    pub(crate) credential_configured: Option<bool>,
    #[serde(default)]
    pub(crate) credential_masked: Option<String>,
    #[serde(default)]
    pub(crate) credential_source: Option<String>,
    #[serde(default)]
    pub(crate) account: bool,
    #[serde(default)]
    pub(crate) signed_in: bool,
    #[serde(default)]
    pub(crate) usable: bool,
    #[serde(default)]
    pub(crate) declared: bool,
    #[serde(default)]
    pub(crate) summary: String,
    #[serde(default)]
    pub(crate) models: Vec<ModelInfo>,
    #[serde(default)]
    pub(crate) models_from_profile: bool,
    #[serde(default)]
    pub(crate) retry: Option<Value>,
    #[serde(default)]
    pub(crate) editable: bool,
    #[serde(default)]
    pub(crate) error: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct ModelsSnapshot {
    #[serde(default)]
    pub(crate) revision: u64,
    #[serde(default)]
    pub(crate) writable: bool,
    #[serde(default)]
    pub(crate) active: ActiveSelection,
    #[serde(default)]
    pub(crate) catalog: Vec<CatalogEntry>,
    #[serde(default)]
    pub(crate) providers: Vec<ProviderRow>,
    #[serde(default)]
    pub(crate) note: String,
    #[serde(default)]
    pub(crate) credentials_revision: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct DiscoveredModel {
    #[serde(default)]
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) context_window: Option<u64>,
    #[serde(default)]
    pub(crate) max_tokens: Option<u64>,
    #[serde(default)]
    pub(crate) input: Vec<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct DiscoverResponse {
    #[serde(default)]
    pub(crate) models: Vec<DiscoveredModel>,
}

/// A destructive action waiting for the modal confirmation.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ConfirmAction {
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
pub(crate) struct InputTypes {
    pub(crate) text: bool,
    pub(crate) image: bool,
}

impl InputTypes {
    pub(crate) fn from_names(names: &[String]) -> Self {
        Self {
            text: names.iter().any(|name| name == "text"),
            image: names.iter().any(|name| name == "image"),
        }
    }

    pub(crate) fn names(self) -> Vec<&'static str> {
        let mut names = Vec::new();
        if self.text {
            names.push("text");
        }
        if self.image {
            names.push("image");
        }
        names
    }

    pub(crate) fn empty(self) -> bool {
        !self.text && !self.image
    }
}

/// Stable local identity for a model row, so reordering and delete keep the
/// row's expanded state without relying on its (editable) id.
static NEXT_MODEL_KEY: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_model_key() -> u64 {
    NEXT_MODEL_KEY.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ModelDraft {
    pub(crate) key: u64,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) context_window: String,
    pub(crate) max_tokens: String,
    pub(crate) input: Option<InputTypes>,
    pub(crate) input_default: Vec<String>,
    pub(crate) reasoning_efforts: Option<Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProviderDraft {
    pub(crate) id: String,
    pub(crate) display_name: String,
    pub(crate) protocol: String,
    pub(crate) base_url: String,
    pub(crate) api_key_env: String,
    /// Where the effective key reference came from (`profile`/`catalog`/`derived`).
    pub(crate) key_reference_source: String,
    pub(crate) models: Vec<ModelDraft>,
    pub(crate) retry: Option<RetryDraft>,
    pub(crate) api_key: String,
    pub(crate) api_key_saved: bool,
    /// Backspace/Delete on a saved key stages removal until Save.
    pub(crate) api_key_removal: bool,
    pub(crate) api_key_mask: Option<String>,
    pub(crate) api_key_source: Option<String>,
    /// The variable a confirmed-missing reference names, if any.
    pub(crate) missing_variable: Option<String>,
    pub(crate) configured: bool,
    /// A brand-new draft the user is creating (id editable, required fields).
    pub(crate) custom: bool,
    /// A route outside the catalog (display name/protocol editable, no catalog
    /// defaults to restore).
    pub(crate) declared: bool,
    pub(crate) account: bool,
    pub(crate) default_base_url: Option<String>,
    pub(crate) default_api_key_env: Option<String>,
}

impl ProviderDraft {
    pub(crate) fn from_row(row: &ProviderRow, catalog: Option<&CatalogEntry>) -> Self {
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

    pub(crate) fn from_catalog(entry: &CatalogEntry) -> Self {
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

    pub(crate) fn new_custom() -> Self {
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
pub(crate) const REASONING_LEVELS: [&str; 7] =
    ["off", "minimal", "low", "medium", "high", "xhigh", "max"];

/// A catalog model's levels as a declaration: absent when it lists none.
///
/// The levels the catalog does not list are written as `null`, otherwise the
/// standard levels the config layer supports by default would widen the
/// choice (the DeepSeek endpoint takes `off`/`low`/`high`/`max` only).
pub(crate) fn catalog_efforts(levels: &[String]) -> Option<Value> {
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
pub(crate) fn reasoning_entries(value: &Option<Value>) -> Vec<(String, String)> {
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

pub(crate) fn reasoning_object(entries: &[(String, String)]) -> Value {
    reasoning_object_with(entries, &None)
}

/// Rebuilds the declaration from the editor rows, keeping the levels the
/// profile marks unsupported (`null`): the editor does not render them, so
/// rewriting the map from its rows alone would silently re-enable them.
pub(crate) fn reasoning_object_with(
    entries: &[(String, String)],
    original: &Option<Value>,
) -> Value {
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
pub(crate) fn ordered_reasoning_entries(value: &Option<Value>) -> Vec<(String, String)> {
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
pub(crate) fn reasoning_value_after_change(
    old_level: &str,
    old_value: &str,
    new_level: &str,
) -> String {
    if old_level == "off" || new_level == "off" || old_value == old_level {
        new_level.to_owned()
    } else {
        old_value.to_owned()
    }
}

/// The input types a row shows, falling back to the catalog declaration and
/// then to text.
pub(crate) fn display_input(model: &ModelDraft) -> InputTypes {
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

pub(crate) fn reasoning_enabled(value: &Option<Value>) -> bool {
    matches!(value, Some(Value::Object(_)))
}

/// Levels to declare when reasoning is switched on.
///
/// The catalog knows which levels a model accepts; the generic default would
/// offer `medium` for a DeepSeek model, which its endpoint rejects, and hide
/// `max`, which it accepts. A model the catalog does not describe keeps the
/// generic default, because its vocabulary is unknown.
pub(crate) fn reasoning_seed(snapshot: Option<&ModelsSnapshot>, route: &str, model: &str) -> Value {
    snapshot
        .and_then(|snapshot| snapshot.catalog.iter().find(|entry| entry.id == route))
        .and_then(|entry| entry.models.iter().find(|entry| entry.id == model))
        .and_then(|entry| catalog_efforts(&entry.reasoning_levels))
        .unwrap_or_else(reasoning_default)
}

/// The upstream starting point when the switch turns on.
pub(crate) fn reasoning_default() -> Value {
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
pub(crate) const RETRY_CODE_CHOICES: [&str; 8] = [
    "EMPTY_RESPONSE",
    "RATE_LIMIT",
    "SERVER",
    "TIMEOUT",
    "TRANSPORT",
    "STREAM_CLOSED",
    "MALFORMED_RESPONSE",
    "QUOTA",
];

pub(crate) fn retry_code_label(code: &str, labels: &ModelsLabels) -> &'static str {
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

pub(crate) const RETRY_DEFAULT_CODES: [&str; 5] = [
    "EMPTY_RESPONSE",
    "RATE_LIMIT",
    "SERVER",
    "TIMEOUT",
    "TRANSPORT",
];

/// The editor's retry draft; every numeric field is text so an empty field can
/// keep the inherited default.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RetryDraft {
    pub(crate) mode: String,
    /// `None` keeps the adapter's inherited value; an empty string is invalid
    /// text the user is still typing and is judged when saving.
    pub(crate) max_retries: Option<String>,
    /// `None` inherits the five transient codes.
    pub(crate) codes: Option<Vec<String>>,
    pub(crate) initial_delay: Option<String>,
    pub(crate) max_delay: Option<String>,
    pub(crate) jitter: Option<String>,
}

/// The adapter defaults the page shows as placeholders and keeps inherited.
pub(crate) const RETRY_INHERITED_MODE: &str = "normal";
pub(crate) const RETRY_INHERITED_MAX_RETRIES: u32 = 5;
pub(crate) const RETRY_INHERITED_INITIAL_DELAY: u64 = 500;
pub(crate) const RETRY_INHERITED_MAX_DELAY: u64 = 10_000;
pub(crate) const RETRY_INHERITED_JITTER: f64 = 0.1;

impl RetryDraft {
    pub(crate) fn new(mode: &str) -> Self {
        Self {
            mode: mode.to_owned(),
            max_retries: None,
            codes: None,
            initial_delay: None,
            max_delay: None,
            jitter: None,
        }
    }

    pub(crate) fn from_value(value: &Value) -> Option<Self> {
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
    pub(crate) fn is_inherited(&self) -> bool {
        self.mode == RETRY_INHERITED_MODE
            && self.max_retries.is_none()
            && self.codes.is_none()
            && self.initial_delay.is_none()
            && self.max_delay.is_none()
            && self.jitter.is_none()
    }

    /// The codes the picker shows checked, inherited ones included.
    pub(crate) fn effective_codes(&self) -> Vec<String> {
        self.codes.clone().unwrap_or_else(|| {
            RETRY_DEFAULT_CODES
                .iter()
                .map(|code| (*code).to_owned())
                .collect()
        })
    }

    /// The values the placeholders show and validation falls back to.
    pub(crate) fn effective(&self) -> RetryEffective {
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

pub(crate) struct RetryEffective {
    pub(crate) max_retries: u32,
    pub(crate) initial_delay: u64,
    pub(crate) max_delay: u64,
    pub(crate) jitter: f64,
    pub(crate) codes: Vec<String>,
}

pub(crate) fn number_text(value: &Value) -> Option<String> {
    value.as_u64().map(|value| value.to_string())
}

pub(crate) fn parse_optional_u64(value: &str) -> Option<u64> {
    value.trim().parse().ok()
}

pub(crate) fn parse_optional_u32(value: &str) -> Option<u32> {
    value.trim().parse().ok()
}

pub(crate) fn parse_optional_f64(value: &str) -> Option<f64> {
    value.trim().parse().ok()
}

/// Checks the retry draft against the bounds the adapter enforces. Empty fields
/// are inherited, not invalid.
pub(crate) fn retry_validation(draft: &RetryDraft, lang: Lang) -> Result<(), String> {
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

pub(crate) fn retry_body(draft: &RetryDraft, lang: Lang) -> Result<Value, String> {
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
pub(crate) fn merge_discovered(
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

pub(crate) fn model_draft(model: &ModelInfo) -> ModelDraft {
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

pub(crate) fn draft_body(draft: &ProviderDraft, lang: Lang) -> Result<Value, String> {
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

pub(crate) fn parse_capacity(value: &str, label: &str, lang: Lang) -> Result<Option<u64>, String> {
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
