//! Settings endpoints: active model/provider, Brave search, UI defaults and the
//! desktop updater view.
//!
//! These handlers are the only writers of the user layer (`config.yaml`); the
//! shared file helpers live here too, because every other module reads the same
//! document through `read_user_config`.

use std::path::PathBuf;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use dshr_agent::TurnPreset;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{AppState, authorize, models_api};

/// Provider routes the CLI can build; the settings screen may only pick one.
const PROVIDER_ROUTES: [&str; 6] = [
    "deepseek",
    "deepseek-account",
    "deepseek-official",
    "openai",
    "openai-compatible",
    "routerai",
];

fn user_config_path(home: &std::path::Path) -> PathBuf {
    home.join("config.yaml")
}

pub(crate) fn read_user_config(home: &std::path::Path) -> Value {
    std::fs::read_to_string(user_config_path(home))
        .ok()
        .and_then(|text| serde_saphyr::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn write_user_config(home: &std::path::Path, value: &Value) -> std::io::Result<()> {
    std::fs::create_dir_all(home)?;
    let path = user_config_path(home);
    let text =
        serde_saphyr::to_string(value).map_err(|error| std::io::Error::other(error.to_string()))?;
    // Write through a sibling temp file so a reader never sees a partial config.
    let temp = path.with_extension("yaml.tmp");
    std::fs::write(&temp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&temp, &path)?;
    Ok(())
}

fn valid_model(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn valid_base_url(value: &str) -> bool {
    value.len() <= 2048
        && (value.starts_with("https://") || value.starts_with("http://"))
        && !value.chars().any(char::is_whitespace)
}

/// Rejects a level the selected model does not declare.
///
/// The profile is the only place that knows which levels a model offers, so a
/// model it does not describe can only be checked against the tool-wide level
/// list. Refusing here means an unsupported level never reaches a restart that
/// would fail to start the server.
fn validate_reasoning_level(
    document: &dshr_config::ModelsDocument,
    provider: &str,
    model: &str,
    level: &str,
) -> Result<(), StatusCode> {
    let Some(entry) = document
        .providers
        .get(provider)
        .and_then(|profile| profile.models.iter().find(|entry| entry.id == model))
    else {
        return if dshr_config::REASONING_LEVELS.contains(&level) {
            Ok(())
        } else {
            Err(StatusCode::BAD_REQUEST)
        };
    };
    entry
        .reasoning_effort_value(Some(level))
        .map(|_| ())
        .map_err(|_| StatusCode::BAD_REQUEST)
}

pub(crate) async fn get_model_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let config = read_user_config(&state.config.home);
    let base_url = config["model"]["base_url"].as_str().map(str::to_owned);
    // `provider` is the route persisted in the user layer (editable); the live
    // process may run another one, e.g. the replay provider behind a cassette.
    let configured = config["model"]["provider"].as_str().unwrap_or_default();
    let provider = if PROVIDER_ROUTES.contains(&configured) {
        configured
    } else {
        ""
    };
    // The stored level, not its wire value: `models.yaml` owns the mapping and
    // only `dshr serve` resolves it against the profile.
    let reasoning_effort = config["model"]["reasoning_effort"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned);
    let active = state.provider();
    Ok(Json(json!({
        "provider": provider,
        "active_provider": active.name(),
        "model": active.model(),
        "base_url": base_url,
        "reasoning_effort": reasoning_effort,
        "routes": PROVIDER_ROUTES,
        "note": "credentials are read from the environment; a route, model or key change applies without a restart",
    })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ModelConfigRequest {
    provider: String,
    model: String,
    #[serde(default)]
    base_url: Option<String>,
    /// Selected reasoning level, or absent/empty for the provider's default.
    #[serde(default)]
    reasoning_effort: Option<String>,
}

pub(crate) async fn set_model_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ModelConfigRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let document = dshr_config::ModelsDocument::load(&state.config.home)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // A catalog route is always selectable; a hand-declared one (or any route
    // with a stored profile) is selectable because the runtime can resolve it.
    if (!PROVIDER_ROUTES.contains(&body.provider.as_str())
        && !document.providers.contains_key(&body.provider))
        || !valid_model(&body.model)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    // A non-empty model list is the provider's contract: the active model must
    // be one of its rows, so a removed model cannot be activated by a stale page.
    if let Some(profile) = document.providers.get(&body.provider)
        && !profile.models.is_empty()
        && !profile.models.iter().any(|model| model.id == body.model)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(url) = body.base_url.as_deref()
        && !url.is_empty()
        && !valid_base_url(url)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let reasoning_effort = body
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if let Some(level) = reasoning_effort.as_deref() {
        validate_reasoning_level(&document, &body.provider, &body.model, level)?;
    }
    let mut config = read_user_config(&state.config.home);
    let root = config
        .as_object_mut()
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let model = root
        .entry("model")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or(StatusCode::BAD_REQUEST)?;
    model.insert("provider".into(), json!(body.provider));
    model.insert("name".into(), json!(body.model));
    match body.base_url.filter(|url| !url.is_empty()) {
        Some(url) => model.insert("base_url".into(), json!(url)),
        None => model.remove("base_url"),
    };
    match reasoning_effort {
        Some(level) => model.insert("reasoning_effort".into(), json!(level)),
        None => model.remove("reasoning_effort"),
    };
    write_user_config(&state.config.home, &config)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let apply = models_api::apply_settings(&state).await;
    Ok(Json(json!({
        "ok": true,
        // Kept for older clients; live reload means a restart is never needed.
        "restart_required": false,
        "applied": apply.applied,
        "active_provider": apply.active_provider,
        "apply_error": apply.apply_error,
        "provider": config["model"]["provider"],
        "model": config["model"]["name"],
        "reasoning_effort": config["model"]["reasoning_effort"],
    })))
}

/// Brave Search settings for the `web_search` tool. The environment wins over
/// the stored key, exactly like the provider from_env paths.
#[derive(Debug, Deserialize)]
pub(crate) struct SearchConfigRequest {
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
}

pub(crate) fn search_settings(home: &std::path::Path) -> (Option<String>, Option<String>) {
    let env_key = std::env::var("BRAVE_SEARCH_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let config = read_user_config(home);
    let stored_key = config["search"]["api_key"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned);
    let stored_base = config["search"]["base_url"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned);
    (env_key.or(stored_key), stored_base)
}

fn mask_secret(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else if value.len() <= 8 {
        "•".repeat(value.len())
    } else {
        format!("{}…{}", &value[..4], &value[value.len() - 4..])
    }
}

pub(crate) async fn get_search_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let env_configured = std::env::var("BRAVE_SEARCH_API_KEY")
        .ok()
        .is_some_and(|value| !value.trim().is_empty());
    let config = read_user_config(&state.config.home);
    let stored = config["search"]["api_key"].as_str().unwrap_or_default();
    Ok(Json(json!({
        "configured": env_configured || !stored.trim().is_empty(),
        "source": if env_configured { "env" } else if !stored.trim().is_empty() { "config" } else { "" },
        "api_key_masked": mask_secret(stored),
        "base_url": config["search"]["base_url"].as_str().unwrap_or_default(),
        "env_override": env_configured,
    })))
}

pub(crate) async fn set_search_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SearchConfigRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let key = body.api_key.unwrap_or_default().trim().to_owned();
    if key.len() > 512 || key.chars().any(char::is_whitespace) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let base = body.base_url.unwrap_or_default().trim().to_owned();
    if !base.is_empty() && !valid_base_url(&base) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut config = read_user_config(&state.config.home);
    if !config.is_object() {
        config = json!({});
    }
    let search = config
        .as_object_mut()
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?
        .entry("search")
        .or_insert_with(|| json!({}));
    let search = search.as_object_mut().ok_or(StatusCode::BAD_REQUEST)?;
    if key.is_empty() {
        search.remove("api_key");
    } else {
        search.insert("api_key".into(), json!(key));
    }
    if base.is_empty() {
        search.remove("base_url");
    } else {
        search.insert("base_url".into(), json!(base));
    }
    write_user_config(&state.config.home, &config)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let (key, base) = search_settings(&state.config.home);
    state.tools().register(dshr_tools::WebSearchTool::new(
        key,
        base.unwrap_or_else(|| "https://api.search.brave.com/res/v1/web/search".to_owned()),
    ));
    Ok(Json(json!({"ok": true})))
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct UiConfigRequest {
    language: Option<String>,
    credential_onboarding: Option<bool>,
    default_preset: Option<String>,
    enter_to_send: Option<bool>,
}

/// The General and Agent-presets sections read `ui.*` from the user layer; the
/// reply mirrors the same defaults the rest of the server applies.
pub(crate) async fn get_ui_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let config = read_user_config(&state.config.home);
    let ui = &config["ui"];
    Ok(Json(json!({
        "language": ui["language"].as_str().unwrap_or(&state.config.language),
        "credential_onboarding": ui["credential_onboarding"].as_bool().unwrap_or(true),
        "default_preset": ui["default_preset"].as_str().unwrap_or("coding"),
        "enter_to_send": ui["enter_to_send"].as_bool().unwrap_or(true),
    })))
}

/// Writes one or more `ui.*` fields through the user layer. The language and
/// preset are small closed sets; the onboarding flag stays additive so older
/// clients keep sending only the language.
pub(crate) async fn set_ui_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UiConfigRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if body.language.is_none()
        && body.credential_onboarding.is_none()
        && body.default_preset.is_none()
        && body.enter_to_send.is_none()
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    // Settings writes are read-modify-write; share the model settings lock so
    // two tabs cannot drop each other's fields.
    let _guard = state.settings_lock().await;
    let mut config = read_user_config(&state.config.home);
    if !config.is_object() {
        config = json!({});
    }
    let current = config["ui"]["language"]
        .as_str()
        .unwrap_or(&state.config.language)
        .to_owned();
    let current_preset = config["ui"]["default_preset"]
        .as_str()
        .unwrap_or("coding")
        .to_owned();
    let ui = config
        .as_object_mut()
        .ok_or(StatusCode::INTERNAL_SERVER_ERROR)?
        .entry("ui")
        .or_insert_with(|| json!({}));
    let ui = ui.as_object_mut().ok_or(StatusCode::BAD_REQUEST)?;
    let mut language = current;
    let mut default_preset = current_preset;
    if let Some(value) = body.language {
        let value = value.trim().to_ascii_lowercase();
        if value != "en" && value != "ru" {
            return Err(StatusCode::BAD_REQUEST);
        }
        ui.insert("language".into(), json!(value));
        language = value;
    }
    if let Some(flag) = body.credential_onboarding {
        ui.insert("credential_onboarding".into(), json!(flag));
    }
    if let Some(flag) = body.enter_to_send {
        ui.insert("enter_to_send".into(), json!(flag));
    }
    if let Some(value) = body.default_preset {
        let preset = TurnPreset::from_key(value.trim()).ok_or(StatusCode::BAD_REQUEST)?;
        ui.insert("default_preset".into(), json!(preset.key()));
        default_preset = preset.key().to_owned();
    }
    write_user_config(&state.config.home, &config)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({
        "ok": true,
        "language": language,
        "default_preset": default_preset,
    })))
}

/// Read-only view of the desktop shell's updater state. The desktop process
/// owns check/download/install; the web General only reports what it wrote to
/// `<home>/desktop-update-state.json`, so the two surfaces cannot disagree.
pub(crate) async fn desktop_update(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let status_path = state.config.home.join("desktop-update-state.json");
    let status = std::fs::read_to_string(&status_path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let channel = std::fs::read_to_string(state.config.home.join("desktop-update-channel"))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| value == "stable" || value == "beta")
        .unwrap_or_else(|| "stable".to_owned());
    Ok(Json(json!({
        "available": status.is_some(),
        "channel": channel,
        "status": status,
    })))
}
