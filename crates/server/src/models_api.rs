//! Models settings API: the provider directory joined with stored profiles,
//! the active route, and the writes that maintain `models.yaml`.
//!
//! The web UI's Models section is the only client. Writes carry the document
//! revision they were read at, so a stale card cannot overwrite a newer one;
//! a mismatch is `409` and the page reloads.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use dshr_config::credentials::{self, CredentialsDocument, CredentialsError};
use dshr_config::models::{CATALOG, ModelsDocument, ModelsError, Protocol, catalog_entry};
use dshr_config::{ModelEntry, ProviderProfile, RetryPolicy};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{AppState, authorize, read_user_config};

type ApiError = (StatusCode, Json<Value>);

fn error(status: StatusCode, message: impl Into<String>) -> ApiError {
    (status, Json(json!({ "error": message.into() })))
}

fn models_error(failure: &ModelsError) -> ApiError {
    match failure {
        ModelsError::Conflict { expected, actual } => error(
            StatusCode::CONFLICT,
            format!("settings changed elsewhere (expected revision {expected}, stored {actual})"),
        ),
        ModelsError::Invalid(message) | ModelsError::Parse(message) => {
            error(StatusCode::BAD_REQUEST, message.clone())
        }
        ModelsError::Io(message) => error(StatusCode::INTERNAL_SERVER_ERROR, message.clone()),
    }
}

fn authorized(state: &AppState, headers: &HeaderMap) -> Result<(), ApiError> {
    authorize(state, headers, None)
        .map_err(|_| error(StatusCode::UNAUTHORIZED, "missing or invalid bearer token"))
}

/// The active route, model, endpoint and reasoning level from `config.yaml`.
fn active_model(state: &AppState) -> (String, String, Option<String>, Option<String>) {
    let config = read_user_config(&state.config.home);
    // Without a persisted selection the live adapter names the route; its
    // `deepseek` alias still resolves to the catalog entry.
    let active = state.provider();
    let provider = config["model"]["provider"]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| active.name().to_owned());
    let model = config["model"]["name"]
        .as_str()
        .map(str::to_owned)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| active.model().to_owned());
    let base_url = config["model"]["base_url"]
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    // The stored level, not its wire value: only `dshr serve` resolves it
    // against the profile when it builds the provider.
    let reasoning_effort = config["model"]["reasoning_effort"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned);
    (provider, model, base_url, reasoning_effort)
}

/// Credential facts for a row: configured, masked preview, source.
fn credential_state(
    home: &std::path::Path,
    route: &str,
    reference: Option<&str>,
) -> (Option<bool>, Option<String>, Option<String>) {
    if route == "deepseek" || route == "deepseek-account" {
        // The account route accepts the grant or an API key; either one counts.
        for candidate in [
            reference.unwrap_or("DSH_DEEPSEEK_TOKEN"),
            "DSH_DEEPSEEK_TOKEN",
            "DEEPSEEK_API_KEY",
        ] {
            let description = credentials::describe(home, candidate);
            if description.configured {
                return (
                    Some(true),
                    Some(description.masked),
                    description.source.map(|source| source.id().to_owned()),
                );
            }
        }
        return (Some(false), None, None);
    }
    let Some(reference) = reference else {
        return (None, None, None);
    };
    let description = credentials::describe(home, reference);
    (
        Some(description.configured),
        (!description.masked.is_empty()).then_some(description.masked),
        description.source.map(|source| source.id().to_owned()),
    )
}

fn model_json(route: &str, model: &ModelEntry) -> Value {
    // The catalog knows the input types a model takes when the profile leaves
    // the field empty; the page shows those as the inherited checkboxes.
    let input_default = catalog_entry(route)
        .and_then(|entry| entry.models.iter().find(|entry| entry.id == model.id))
        .map(|entry| entry.input)
        .unwrap_or(&[]);
    json!({
        "id": model.id,
        "name": model.name,
        "context_window": model.context_window,
        "max_tokens": model.max_tokens,
        "input": model.input,
        "input_default": input_default,
        "reasoning_efforts": model.reasoning_efforts,
    })
}

fn catalog_json() -> Value {
    Value::Array(
        CATALOG
            .iter()
            .map(|entry| {
                json!({
                    "id": entry.id,
                    "display_name": entry.display_name,
                    "protocol": entry.protocol.id(),
                    "default_base_url": entry.default_base_url,
                    "base_url_env": entry.base_url_env,
                    "api_key_env": entry.api_key_env,
                    "account": entry.account,
                    "summary": entry.summary,
                    "models": entry.models.iter().map(|model| json!({
                        "id": model.id,
                        "name": model.name,
                        "input": model.input,
                        "reasoning_levels": model.reasoning_levels,
                    })).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
}

/// Variables the runtime would consult after the effective key reference.
///
/// Mirrors `provider_router::read_secret`: the adapters keep their historical
/// fallbacks so an environment that worked before a profile existed keeps
/// working. The effective reference itself is excluded — the page shows it
/// separately.
fn key_env_fallbacks(protocol: Protocol, reference: Option<&str>) -> Vec<&'static str> {
    let candidates: &[&'static str] = match protocol {
        Protocol::AnthropicMessages => &["DEEPSEEK_API_KEY", "DSH_DEEPSEEK_TOKEN"],
        Protocol::OpenAiChat => &["OPENAI_API_KEY", "ROUTERAI_API_KEY"],
    };
    candidates
        .iter()
        .copied()
        .filter(|name| Some(*name) != reference)
        .collect()
}

/// One row of the Models page: the profile joined with catalog defaults.
fn provider_row(
    document: &ModelsDocument,
    route: &str,
    active: &str,
    config_base_url: Option<&str>,
    home: &std::path::Path,
    error: Option<&str>,
) -> Value {
    let configured = document.providers.contains_key(route);
    let entry = catalog_entry(route);
    let resolved = document.resolve(
        route,
        (route == active).then_some(config_base_url).flatten(),
    );
    let Some(resolved) = resolved else {
        let protocol = document
            .providers
            .get(route)
            .and_then(|profile| profile.protocol)
            .or_else(|| entry.map(|entry| entry.protocol));
        return json!({
            "id": route,
            "display_name": document
                .providers
                .get(route)
                .and_then(|profile| profile.display_name.clone())
                .unwrap_or_else(|| route.to_owned()),
            "protocol": protocol.map(|protocol| protocol.id()),
            "configured": configured,
            "removable": configured && !entry.is_some_and(|entry| entry.account),
            "active": route == active,
            "base_url": null,
            "effective_base_url": null,
            "base_url_env": entry.map(|entry| entry.base_url_env).unwrap_or(&[]),
            "api_key_env": null,
            "key_reference": credentials::derive_reference(route),
            "key_reference_source": "derived",
            "key_env_fallbacks": protocol
                .map(|protocol| key_env_fallbacks(protocol, None))
                .unwrap_or_default(),
            "missing_variable": Value::Null,
            "credential_configured": null,
            "credential_masked": null,
            "credential_source": null,
            "account": false,
            "signed_in": false,
            "usable": false,
            "declared": entry.is_none(),
            "summary": "This adapter is not part of the configurable provider catalog.",
            "models": [],
            "models_from_profile": false,
            "retry": Value::Null,
            "editable": false,
            "error": error,
        });
    };
    let reference = resolved.api_key_env.as_deref();
    let (credential_configured, credential_masked, credential_source) =
        credential_state(home, route, reference);
    let key_reference = resolved
        .api_key_env
        .clone()
        .unwrap_or_else(|| credentials::derive_reference(route));
    let key_reference_source = if document
        .providers
        .get(route)
        .and_then(|profile| profile.api_key_env.as_deref())
        .is_some_and(|value| !value.trim().is_empty())
    {
        "profile"
    } else if entry
        .and_then(|entry| entry.api_key_env)
        .is_some_and(|value| !value.trim().is_empty())
    {
        "catalog"
    } else {
        "derived"
    };
    // A confirmed-missing reference names the variable the user has to set; a
    // configured one or an unknown route has no hint to give.
    let missing_variable = (credential_configured == Some(false)).then(|| key_reference.clone());
    let account = resolved.account;
    let key_env_fallbacks = key_env_fallbacks(resolved.protocol, reference);
    let models = resolved
        .models
        .iter()
        .map(|model| model_json(route, model))
        .collect::<Vec<_>>();
    json!({
        "id": route,
        "display_name": resolved.display_name,
        "protocol": resolved.protocol.id(),
        "configured": configured,
        "removable": configured && !account,
        "active": route == active,
        "base_url": resolved.base_url,
        "effective_base_url": resolved.effective_base_url,
        "base_url_env": entry.map(|entry| entry.base_url_env).unwrap_or(&[]),
        "api_key_env": resolved.api_key_env,
        "key_reference": key_reference,
        "key_reference_source": key_reference_source,
        "key_env_fallbacks": key_env_fallbacks,
        "missing_variable": missing_variable,
        "credential_configured": credential_configured,
        "credential_masked": credential_masked,
        "credential_source": credential_source,
        "account": account,
        "signed_in": account && credential_configured == Some(true),
        "usable": credential_configured == Some(true),
        "declared": entry.is_none(),
        "summary": resolved.summary,
        "models": models,
        "models_from_profile": resolved.models_from_profile,
        "retry": document
            .providers
            .get(route)
            .and_then(|profile| profile.retry.as_ref()),
        "editable": !account,
        "error": error,
    })
}

/// The Models page snapshot, shared by `GET` and the live feed.
pub(crate) fn providers_snapshot(state: &AppState) -> Result<Value, ApiError> {
    let (document, profile_errors) =
        ModelsDocument::load_lenient(&state.config.home).map_err(|error| models_error(&error))?;
    let credentials_document = CredentialsDocument::load(&state.config.home)
        .map_err(|failure| credentials_error(&failure))?;
    let (active, model, config_base_url, reasoning_effort) = active_model(state);
    let configured_active = (!active.is_empty()).then_some(active.as_str());
    let routes = document.visible_routes(configured_active);
    let rows: Vec<Value> = routes
        .iter()
        .filter_map(|route| {
            let row = provider_row(
                &document,
                route,
                &active,
                config_base_url.as_deref(),
                &state.config.home,
                profile_errors.get(route).map(String::as_str),
            );
            // Upstream hides the account row while the account lists no
            // models; a static catalog route with an empty list is the same
            // state, and showing it would promise a route nothing can serve.
            if row["account"].as_bool() == Some(true)
                && row["models"].as_array().is_none_or(Vec::is_empty)
            {
                return None;
            }
            Some(row)
        })
        .collect();
    Ok(json!({
        "revision": document.revision,
        "credentials_revision": credentials_document.revision,
        "writable": true,
        "active": {
            "provider": active,
            "model": model,
            "reasoning_effort": reasoning_effort,
        },
        "catalog": catalog_json(),
        "providers": rows,
        "welcome_version": document.welcome_version,
        "note": "A saved profile, model list or key applies to the running `dshr serve` without a restart.",
    }))
}

/// `GET /v1/config/providers`: the catalog, the active selection, and every
/// configured row (the active route appears even before it has a profile).
pub async fn get_providers(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    authorized(&state, &headers)?;
    Ok(Json(providers_snapshot(&state)?))
}

/// Rebuilds the provider after a settings write and broadcasts the result.
///
/// The settings files are already committed when this runs: a failed reload
/// keeps the old provider alive and reports `applied: false`, it never rolls
/// the write back.
pub(crate) async fn apply_settings(state: &AppState) -> crate::ApplyReport {
    let _guard = state.settings_lock().await;
    match state.reload_provider().await {
        Ok(provider) => {
            let report = crate::ApplyReport {
                applied: true,
                active_provider: provider.name().to_owned(),
                apply_error: None,
            };
            match providers_snapshot(state) {
                Ok(snapshot) => state.broadcast_provider_event(json!({
                    "type": "providers",
                    "snapshot": snapshot,
                })),
                Err((_, Json(body))) => {
                    let message = body["error"]
                        .as_str()
                        .unwrap_or("could not read the saved settings")
                        .to_owned();
                    state.broadcast_provider_event(json!({
                        "type": "apply_error",
                        "error": message,
                    }));
                }
            }
            report
        }
        Err(error) => {
            state.broadcast_provider_event(json!({
                "type": "apply_error",
                "error": error.clone(),
            }));
            crate::ApplyReport {
                applied: false,
                active_provider: state.provider().name().to_owned(),
                apply_error: Some(error),
            }
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderWrite {
    #[serde(default)]
    pub expected_revision: Option<u64>,
    /// Wire protocol; required for a route outside the catalog.
    #[serde(default)]
    pub protocol: Option<String>,
    /// Human-facing name for a hand-declared route; the catalog owns the name
    /// of its own routes, so this is refused for them.
    #[serde(default)]
    pub display_name: Option<String>,
    /// Endpoint override; `null` inherits the catalog/environment value.
    pub base_url: Option<String>,
    /// API-key variable override; `null` inherits the catalog default.
    pub api_key_env: Option<String>,
    /// Full model list; an empty list restores the catalog defaults.
    pub models: Vec<ModelEntry>,
    /// Retry policy; `null` inherits the adapter defaults.
    #[serde(default)]
    pub retry: Option<RetryPolicy>,
}

fn validated_profile(route: &str, body: ProviderWrite) -> Result<ProviderProfile, ApiError> {
    if !route
        .chars()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        || route.is_empty()
        || route.len() > 64
        || route.starts_with('-')
    {
        return Err(error(StatusCode::BAD_REQUEST, "invalid provider route"));
    }
    let declared = match body.protocol.as_deref() {
        Some(value) => Some(
            Protocol::parse(value)
                .ok_or_else(|| error(StatusCode::BAD_REQUEST, "unknown provider protocol"))?,
        ),
        None => None,
    };
    let canonical = catalog_entry(route).map(|entry| entry.protocol);
    match (canonical, declared) {
        (None, None) => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "a route outside the catalog must declare its protocol",
            ));
        }
        (Some(canonical), Some(declared)) if canonical != declared => {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "the route's protocol is fixed by its adapter",
            ));
        }
        _ => {}
    }
    let base_url = body
        .base_url
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    if let Some(base_url) = base_url.as_deref()
        && !(base_url.starts_with("https://") || base_url.starts_with("http://"))
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "the base URL must start with http:// or https://",
        ));
    }
    if catalog_entry(route).is_none() && base_url.is_none() {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "a route outside the catalog needs a base URL",
        ));
    }
    let api_key_env = body
        .api_key_env
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    let display_name = body
        .display_name
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());
    if display_name.is_some() && catalog_entry(route).is_some() {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "a catalog route cannot rename itself",
        ));
    }
    if let Some(name) = display_name.as_deref()
        && (name.chars().count() > 80 || name.chars().any(char::is_control))
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid provider display name",
        ));
    }
    Ok(ProviderProfile {
        display_name,
        protocol: declared,
        base_url,
        api_key_env,
        models: body.models,
        retry: body.retry,
    })
}

/// `PUT /v1/config/providers/{id}`: replace one provider profile.
pub async fn put_provider(
    State(state): State<AppState>,
    Path(route): Path<String>,
    headers: HeaderMap,
    Json(body): Json<ProviderWrite>,
) -> Result<Json<Value>, ApiError> {
    authorized(&state, &headers)?;
    let expected = body.expected_revision;
    let profile = validated_profile(&route, body)?;
    ModelsDocument::validate_provider(&route, &profile).map_err(|error| models_error(&error))?;
    let (mut trial, _) =
        ModelsDocument::load_lenient(&state.config.home).map_err(|error| models_error(&error))?;
    trial.providers.insert(route.clone(), profile.clone());
    let saved = trial
        .save_preserving(&state.config.home, expected)
        .map_err(|error| models_error(&error))?;
    let apply = apply_settings(&state).await;
    Ok(Json(json!({
        "ok": true,
        "revision": saved.revision,
        "provider": route,
        "applied": apply.applied,
        "active_provider": apply.active_provider,
        "apply_error": apply.apply_error,
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiscoverRequest {
    pub protocol: String,
    pub base_url: String,
    #[serde(default)]
    pub api_key_env: Option<String>,
}

fn discovery_urls(protocol: &str, base_url: &str) -> Vec<String> {
    let base = base_url.trim().trim_end_matches('/');
    match Protocol::parse(protocol) {
        Some(Protocol::OpenAiChat) => vec![format!("{base}/models")],
        Some(Protocol::AnthropicMessages) => {
            let mut urls = vec![format!("{base}/v1/models")];
            // DeepSeek's Anthropic-shaped base carries `/anthropic`; its
            // listing lives one level up.
            if let Some(root) = base.strip_suffix("/anthropic") {
                let candidate = format!("{root}/models");
                if !urls.contains(&candidate) {
                    urls.push(candidate);
                }
            }
            urls
        }
        None => Vec::new(),
    }
}

fn discovered_models(value: &Value) -> Vec<Value> {
    let mut models = Vec::new();
    let mut push = |entry: &Value, id: Option<&str>| {
        let Some(id) = id.filter(|id| !id.trim().is_empty()) else {
            return;
        };
        if models
            .iter()
            .any(|model: &Value| model["id"].as_str() == Some(id))
            || models.len() >= 500
        {
            return;
        }
        let name = entry["name"]
            .as_str()
            .or_else(|| entry["display_name"].as_str())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(id);
        let context_window = entry["context_window"]
            .as_u64()
            .or_else(|| entry["contextWindow"].as_u64())
            .or_else(|| entry["context_length"].as_u64())
            .or_else(|| entry["contextLength"].as_u64())
            .filter(|value| *value > 0);
        let max_tokens = entry["max_tokens"]
            .as_u64()
            .or_else(|| entry["maxTokens"].as_u64())
            .or_else(|| entry["max_output_tokens"].as_u64())
            .or_else(|| entry["maxOutputTokens"].as_u64())
            .filter(|value| *value > 0);
        let input: Vec<&str> = entry["input"]
            .as_array()
            .or_else(|| entry["input_modalities"].as_array())
            .or_else(|| entry["inputModalities"].as_array())
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|value| matches!(*value, "text" | "image"))
                    .collect()
            })
            .unwrap_or_default();
        models.push(json!({
            "id": id,
            "name": name,
            "context_window": context_window,
            "max_tokens": max_tokens,
            "input": input,
        }));
    };
    let mut push_entry = |entry: &Value| {
        let id = entry["id"].as_str();
        push(entry, id);
    };
    if let Some(entries) = value["data"].as_array() {
        for entry in entries {
            push_entry(entry);
        }
    } else if let Some(entries) = value["models"].as_array() {
        for entry in entries {
            push_entry(entry);
        }
    } else if let Some(entries) = value["models"].as_object() {
        for (id, entry) in entries {
            // An enriched map may carry a string under the id or an object
            // with the disclosed capacities/input types.
            if entry.is_string() {
                let shell = json!({ "name": entry });
                push(&shell, Some(id));
            } else {
                push(entry, Some(id));
            }
        }
    }
    models
}

/// `POST /v1/config/providers/discover`: asks an OpenAI-compatible or
/// Anthropic-shaped endpoint for its model list. The key never leaves the
/// server: the request names an environment variable, exactly like a profile.
pub async fn discover_provider(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DiscoverRequest>,
) -> Result<Json<Value>, ApiError> {
    authorized(&state, &headers)?;
    let protocol = Protocol::parse(&body.protocol)
        .ok_or_else(|| error(StatusCode::BAD_REQUEST, "unknown provider protocol"))?;
    let base_url = body.base_url.trim();
    if !(base_url.starts_with("https://") || base_url.starts_with("http://"))
        || base_url.chars().any(char::is_whitespace)
    {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "the base URL must start with http:// or https://",
        ));
    }
    let reference = body
        .api_key_env
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    if let Some(reference) = reference
        && (reference.len() > 96
            || !reference
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit() || ch == '_'))
    {
        return Err(error(StatusCode::BAD_REQUEST, "invalid API key variable"));
    }
    let key = reference
        .and_then(|reference| credentials::resolve(&state.config.home, reference))
        .map(|resolved| resolved.value().to_owned());
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|failure| error(StatusCode::INTERNAL_SERVER_ERROR, failure.to_string()))?;
    let mut last_status = None;
    for url in discovery_urls(protocol.id(), base_url) {
        let mut request = client.get(&url).header("accept", "application/json");
        request = match protocol {
            Protocol::OpenAiChat => match key.as_deref() {
                Some(key) => request.bearer_auth(key),
                None => request,
            },
            Protocol::AnthropicMessages => {
                let request = request.header("anthropic-version", "2023-06-01");
                match key.as_deref() {
                    Some(key) => request.header("x-api-key", key),
                    None => request,
                }
            }
        };
        let response = match request.send().await {
            Ok(response) => response,
            Err(failure) => {
                return Err(error(
                    StatusCode::BAD_GATEWAY,
                    format!("cannot reach {url}: {failure}"),
                ));
            }
        };
        let status = response.status();
        if !status.is_success() {
            last_status = Some(status);
            if status == StatusCode::NOT_FOUND {
                continue;
            }
            let detail = response.text().await.unwrap_or_default();
            let detail = detail.chars().take(200).collect::<String>();
            return Err(error(
                StatusCode::BAD_GATEWAY,
                format!("{url} answered {status}: {detail}"),
            ));
        }
        let text = response.text().await.unwrap_or_default();
        let value: Value = serde_json::from_str(&text).map_err(|failure| {
            error(
                StatusCode::BAD_GATEWAY,
                format!("invalid model listing: {failure}"),
            )
        })?;
        let models = discovered_models(&value);
        return Ok(Json(json!({
            "url": url,
            "count": models.len(),
            "models": models,
        })));
    }
    Err(error(
        StatusCode::BAD_GATEWAY,
        format!(
            "the endpoint returned no model listing (last status {})",
            last_status.map_or_else(|| "unknown".to_owned(), |status| status.to_string())
        ),
    ))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WelcomeRequest {
    pub version: u32,
}

/// `POST /v1/config/providers/welcome`: acknowledge the first-run notice. The
/// acknowledgement is durable but not revision-fenced: it must not conflict
/// with a provider edit happening in another tab.
pub async fn acknowledge_welcome(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<WelcomeRequest>,
) -> Result<Json<Value>, ApiError> {
    authorized(&state, &headers)?;
    if body.version == 0 || body.version > 1_000 {
        return Err(error(StatusCode::BAD_REQUEST, "invalid welcome version"));
    }
    let saved = ModelsDocument::update(&state.config.home, None, |document| {
        document.welcome_version = Some(body.version);
    })
    .map_err(|failure| models_error(&failure))?;
    Ok(Json(json!({
        "ok": true,
        "revision": saved.revision,
        "welcome_version": saved.welcome_version,
    })))
}

fn credentials_error(failure: &CredentialsError) -> ApiError {
    match failure {
        CredentialsError::Conflict { expected, actual } => error(
            StatusCode::CONFLICT,
            format!(
                "credentials changed elsewhere (expected revision {expected}, stored {actual})"
            ),
        ),
        CredentialsError::Io(message) => error(StatusCode::INTERNAL_SERVER_ERROR, message.clone()),
        CredentialsError::Parse(message) => {
            error(StatusCode::INTERNAL_SERVER_ERROR, message.clone())
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DescribeRequest {
    pub references: Vec<String>,
}

/// `POST /v1/credentials/describe`: configured state and a masked preview for
/// up to 64 references. Values never leave the server.
pub async fn describe_credentials(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<DescribeRequest>,
) -> Result<Json<Value>, ApiError> {
    authorized(&state, &headers)?;
    if body.references.len() > 64 {
        return Err(error(StatusCode::BAD_REQUEST, "at most 64 references"));
    }
    for reference in &body.references {
        if !credentials::valid_reference(reference) {
            return Err(error(
                StatusCode::BAD_REQUEST,
                "invalid credential reference",
            ));
        }
    }
    let document = CredentialsDocument::load(&state.config.home)
        .map_err(|failure| credentials_error(&failure))?;
    let mut entries = serde_json::Map::new();
    for reference in body.references {
        let environment = std::env::var(&reference)
            .ok()
            .filter(|value| !value.trim().is_empty());
        let stored = document
            .values
            .get(&reference)
            .filter(|value| !value.trim().is_empty())
            .cloned();
        let (configured, source, value) = match (environment, stored) {
            (Some(value), _) => (true, Some("env"), Some(value)),
            (None, Some(value)) => (true, Some("config"), Some(value)),
            (None, None) => (false, None, None),
        };
        entries.insert(
            reference.clone(),
            json!({
                "configured": configured,
                "source": source,
                "masked": value.map_or_else(String::new, |value| credentials::mask(&value)),
            }),
        );
    }
    Ok(Json(json!({
        "revision": document.revision,
        "credentials": entries,
    })))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoreCredential {
    pub value: String,
    #[serde(default)]
    pub expected_revision: Option<u64>,
}

/// `PUT /v1/credentials/{reference}`: write-only secret storage.
pub async fn store_credential(
    State(state): State<AppState>,
    Path(reference): Path<String>,
    headers: HeaderMap,
    Json(body): Json<StoreCredential>,
) -> Result<Json<Value>, ApiError> {
    authorized(&state, &headers)?;
    if !credentials::valid_reference(&reference) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid credential reference",
        ));
    }
    if !credentials::valid_api_key(&body.value) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "the key must be 1-4096 printable ASCII characters, not a NAME=value line or a quoted value",
        ));
    }
    let saved = CredentialsDocument::set(
        &state.config.home,
        &reference,
        &body.value,
        body.expected_revision,
    )
    .map_err(|failure| credentials_error(&failure))?;
    let apply = apply_settings(&state).await;
    Ok(Json(json!({
        "ok": true,
        "revision": saved.revision,
        "reference": reference,
        "masked": credentials::mask(&body.value),
        "applied": apply.applied,
        "active_provider": apply.active_provider,
        "apply_error": apply.apply_error,
    })))
}

/// `DELETE /v1/credentials/{reference}`: idempotent removal.
pub async fn delete_credential(
    State(state): State<AppState>,
    Path(reference): Path<String>,
    Query(query): Query<RevisionQuery>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    authorized(&state, &headers)?;
    if !credentials::valid_reference(&reference) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "invalid credential reference",
        ));
    }
    let saved =
        CredentialsDocument::remove(&state.config.home, &reference, query.expected_revision)
            .map_err(|failure| credentials_error(&failure))?;
    let apply = apply_settings(&state).await;
    Ok(Json(json!({
        "ok": true,
        "revision": saved.revision,
        "reference": reference,
        "applied": apply.applied,
        "active_provider": apply.active_provider,
        "apply_error": apply.apply_error,
    })))
}

#[derive(Debug, Deserialize)]
pub struct RevisionQuery {
    #[serde(default)]
    pub expected_revision: Option<u64>,
}

/// `DELETE /v1/config/providers/{id}`: drop the user profile, restoring the
/// catalog defaults for that route.
///
/// The page-managed credential goes first, so a second-step failure leaves the
/// provider row visible and the whole operation safely retryable — exactly the
/// order upstream uses.
pub async fn delete_provider(
    State(state): State<AppState>,
    Path(route): Path<String>,
    Query(query): Query<RevisionQuery>,
    headers: HeaderMap,
) -> Result<Json<Value>, ApiError> {
    authorized(&state, &headers)?;
    if catalog_entry(&route).is_some_and(|entry| entry.account) {
        return Err(error(
            StatusCode::BAD_REQUEST,
            "the account route has no editable profile",
        ));
    }
    let (mut document, _) =
        ModelsDocument::load_lenient(&state.config.home).map_err(|error| models_error(&error))?;
    let Some(profile) = document.providers.get(&route).cloned() else {
        return Err(error(StatusCode::NOT_FOUND, "no profile for that provider"));
    };
    // Only the page-derived reference is provably owned by this page.
    if let Some(reference) = profile
        .api_key_env
        .filter(|reference| *reference == credentials::derive_reference(&route))
    {
        CredentialsDocument::remove(&state.config.home, &reference, None)
            .map_err(|failure| credentials_error(&failure))?;
    }
    document.providers.remove(&route);
    let saved = document
        .save_preserving(&state.config.home, query.expected_revision)
        .map_err(|error| models_error(&error))?;
    let apply = apply_settings(&state).await;
    Ok(Json(json!({
        "ok": true,
        "revision": saved.revision,
        "provider": route,
        "applied": apply.applied,
        "active_provider": apply.active_provider,
        "apply_error": apply.apply_error,
    })))
}
