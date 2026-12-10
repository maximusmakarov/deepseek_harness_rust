//! Cordis plugin status, settings namespace writes and hot reload.
//!
//! Extracted from the server root (W2); the handlers keep the same auth and
//! error mapping and use `AppState`'s configured plugin supervisor.

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use dshr_cordis::SettingsError;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{AppState, authorize, valid_plugin_name};

/// Cordis plugin control: live status and hot reload.
///
/// Reloading restarts one sidecar (or all of them) and swaps its tools in the
/// serving registry; agent sessions that are already running pick up the new
/// generation on their next tool call, because they hold the same registry.
pub(crate) async fn plugin_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let plugins = state
        .config
        .plugins
        .as_ref()
        .map(|manager| manager.statuses())
        .unwrap_or_default();
    Ok(Json(json!({"plugins": plugins})))
}

/// Settings namespaces exposed by running plugins (C5.6c).
///
/// The web shell renders one generated page per namespace from this descriptor
/// set; secrets are already stripped by the sidecar, so the payload is safe to
/// hand to the page. Writes go back through [`update_plugin_settings`] with the
/// revision the page rendered.
pub(crate) async fn plugin_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let manager = state
        .config
        .plugins
        .as_ref()
        .ok_or(StatusCode::NOT_IMPLEMENTED)?;
    let namespaces = manager.settings_namespaces().await;
    Ok(Json(json!({"namespaces": namespaces})))
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpdatePluginSettings {
    plugin: String,
    ns: String,
    #[serde(default)]
    patch: Value,
    /// Revision the page rendered; `None` writes without a fence (CLI/tests).
    #[serde(default)]
    revision: Option<u64>,
}

pub(crate) async fn update_plugin_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpdatePluginSettings>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    authorize(&state, &headers, None)
        .map_err(|status| (status, Json(json!({"error": "unauthorized"}))))?;
    let manager = state.config.plugins.as_ref().ok_or((
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({"error": "no plugin supervisor is attached to this server"})),
    ))?;
    match manager
        .update_settings(&body.plugin, &body.ns, body.patch, body.revision)
        .await
    {
        Ok(namespace) => Ok(Json(json!({"namespace": namespace}))),
        Err(SettingsError::UnknownPlugin(plugin)) => Err((
            StatusCode::NOT_FOUND,
            Json(json!({"error": format!("plugin '{plugin}' is not running")})),
        )),
        Err(SettingsError::UnknownNamespace(ns)) => Err((
            StatusCode::NOT_FOUND,
            Json(json!({"error": format!("settings namespace '{ns}' is not registered")})),
        )),
        Err(SettingsError::Revision(current)) => Err((
            StatusCode::CONFLICT,
            Json(json!({"error": "settings moved to a newer revision", "revision": current})),
        )),
        Err(SettingsError::Rejected(message)) => {
            Err((StatusCode::BAD_REQUEST, Json(json!({"error": message}))))
        }
        Err(SettingsError::Transport(message)) => {
            Err((StatusCode::BAD_GATEWAY, Json(json!({"error": message}))))
        }
    }
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct ReloadPlugins {
    #[serde(default)]
    name: Option<String>,
}

pub(crate) async fn reload_plugins(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ReloadPlugins>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    authorize(&state, &headers, None)
        .map_err(|status| (status, Json(json!({"error": "unauthorized"}))))?;
    if state.config.plugins.is_none() && state.config.wasm.is_none() {
        return Err((
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "no plugin supervisor is attached to this server"})),
        ));
    }
    let errors = if let Some(manager) = state.config.plugins.as_ref() {
        match body.name.clone() {
            Some(name) => {
                if !valid_plugin_name(&name) {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        Json(json!({"error": "invalid plugin name"})),
                    ));
                }
                match manager.reload(&name).await {
                    Ok(()) => Vec::new(),
                    Err(dshr_cordis::CordisError::NotConfigured(_)) => {
                        return Err((
                            StatusCode::NOT_FOUND,
                            Json(json!({"error": format!("plugin '{name}' is not configured")})),
                        ));
                    }
                    Err(error) => vec![json!({"plugin": name, "error": error.to_string()})],
                }
            }
            None => manager
                .reload_all()
                .await
                .into_iter()
                .map(|(plugin, error)| json!({"plugin": plugin, "error": error}))
                .collect(),
        }
    } else {
        Vec::new()
    };
    let wasm_tools = match state.config.wasm.as_ref() {
        Some(wasm) => wasm.sync().await,
        None => 0,
    };
    let status = if errors.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::BAD_GATEWAY
    };
    let statuses = state
        .config
        .plugins
        .as_ref()
        .map(|manager| manager.statuses())
        .unwrap_or_default();
    let payload = json!({"plugins": statuses, "errors": errors, "wasm_tools": wasm_tools});
    if status == StatusCode::OK {
        Ok(Json(payload))
    } else {
        Err((status, Json(payload)))
    }
}
