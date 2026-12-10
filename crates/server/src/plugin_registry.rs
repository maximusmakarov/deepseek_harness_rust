//! Plugin registry endpoints: registry lookup, install/update/toggle/remove,
//! installed wrappers and client halves.
//!
//! Extracted from the server root (W2); routes are unchanged and the CLI
//! (`dshr plugin npm ...`) stays the single writer of the wrapper packages.

use std::collections::HashMap;
use std::time::Duration;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use dshr_npm::{Packument, Registry, Requirement};
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    AppState, authorize, authorize_service, percent_encode, read_user_config, valid_package_name,
    valid_plugin_name,
};

#[derive(Debug, Deserialize)]
pub(crate) struct PluginInfoQuery {
    name: String,
}
pub(crate) async fn plugin_info(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PluginInfoQuery>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !valid_package_name(&query.name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let url = format!("https://registry.npmjs.org/{}", percent_encode(&query.name));
    let response = reqwest::Client::new()
        .get(url)
        .header("User-Agent", "dshr-server")
        .send()
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(StatusCode::NOT_FOUND);
    }
    if !response.status().is_success() {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let value: Value = response.json().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    let latest = value["dist-tags"]["latest"].as_str().unwrap_or("");
    let entry = &value["versions"][latest];
    Ok(Json(json!({
        "name": query.name,
        "version": latest,
        "description": entry["description"].as_str().or_else(|| value["description"].as_str()).unwrap_or(""),
        "homepage": entry["homepage"].as_str().or_else(|| value["homepage"].as_str()).unwrap_or(""),
        "repository": entry["repository"]["url"].as_str().unwrap_or("")
    })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct InstallPlugin {
    name: String,
}

pub(crate) async fn install_plugin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<InstallPlugin>,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    if !valid_package_name(&body.name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let executable = std::env::current_exe().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let command = tokio::process::Command::new(executable)
        .args([
            "--home",
            &state.config.home.display().to_string(),
            "--profile",
            &state.config.profile,
            "plugin",
            "npm",
            "add",
            &body.name,
        ])
        .output();
    let output = tokio::time::timeout(Duration::from_secs(180), command)
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(Json(json!({
        "ok": output.status.success(),
        "output": text.chars().take(4000).collect::<String>()
    })))
}

pub(crate) async fn installed_plugins(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    // Prefer the live supervisor: it also knows plugins added or toggled while
    // the server was running (the config watcher reconciles them).
    let entries: Vec<(String, bool)> = match state.config.plugins.as_ref() {
        Some(manager) => manager
            .statuses()
            .into_iter()
            .map(|plugin| (plugin.name, plugin.enabled))
            .collect(),
        None => state.config.cordis_plugins.clone(),
    };
    let plugins: Vec<Value> = entries
        .into_iter()
        .map(|(name, enabled)| {
            installed_plugin_json(&state.config.home, &state.config.profile, &name, enabled)
        })
        .collect();
    Ok(Json(json!({"plugins": plugins})))
}

/// The installed view of one plugin: the wrapper manifest carries the npm
/// package name, and that package's own `package.json` carries the version.
/// File plugins have neither, so both fields stay null.
fn installed_plugin_json(
    home: &std::path::Path,
    profile: &str,
    name: &str,
    enabled: bool,
) -> Value {
    let manifest = plugin_manifest(home, profile, name);
    json!({
        "name": name,
        "enabled": enabled,
        "package": manifest.as_ref().map(|(package, _)| package.clone()),
        "version": manifest.map(|(_, version)| version),
    })
}

fn plugin_install_dir(
    home: &std::path::Path,
    profile: &str,
    name: &str,
) -> Option<std::path::PathBuf> {
    if name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return None;
    }
    let packages = home.join("cordis").join("packages");
    Some(if profile == "default" {
        packages.join(name)
    } else {
        packages.join(profile).join(name)
    })
}

/// Reads `(package, version)` from an npm-installed plugin: the wrapper
/// package.json lists exactly one dependency and the installed copy next to it
/// owns the concrete version.
fn plugin_manifest(home: &std::path::Path, profile: &str, name: &str) -> Option<(String, String)> {
    let dir = plugin_install_dir(home, profile, name)?;
    let body = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let value: Value = serde_json::from_str(&body).ok()?;
    let dependencies = value.get("dependencies")?.as_object()?;
    for package in dependencies.keys() {
        // The wrapper manifest is data, not a command: a crafted dependency key
        // must not walk out of node_modules.
        if !valid_package_name(package) {
            continue;
        }
        let manifest = dir.join("node_modules").join(package).join("package.json");
        let Ok(body) = std::fs::read_to_string(manifest) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&body) else {
            continue;
        };
        if let Some(version) = value.get("version").and_then(Value::as_str) {
            return Some((package.clone(), version.to_owned()));
        }
    }
    None
}

fn plugin_configured(state: &AppState, name: &str) -> bool {
    read_user_config(&state.config.home)["plugins"]["cordis"]
        .as_array()
        .is_some_and(|list| {
            list.iter()
                .any(|plugin| plugin["name"].as_str() == Some(name))
        })
}

fn plugin_requirement(home: &std::path::Path, profile: &str, name: &str) -> Option<String> {
    let dir = plugin_install_dir(home, profile, name)?;
    let body = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let value: Value = serde_json::from_str(&body).ok()?;
    let (package, _) = plugin_manifest(home, profile, name)?;
    value["dependencies"][&package]
        .as_str()
        .map(ToOwned::to_owned)
}

/// The version `plugin npm update` would actually install: the newest one that
/// still satisfies the wrapper's range, not npm's `latest` dist-tag (a `^1.0.0`
/// plugin must not be offered a 2.0.0 update).
fn resolve_update(installed: &str, requirement: &str, packument: &Packument) -> Option<String> {
    let requirement = Requirement::parse(requirement);
    let meta = packument.resolve(&requirement).ok()?;
    let installed = Version::parse(installed).ok()?;
    (meta.version > installed).then(|| meta.version.to_string())
}

/// Installed plugins with the registry version their wrapper range resolves to.
/// Per-plugin registry failures stay local to that card.
pub(crate) async fn plugin_updates(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    let names: Vec<String> = match state.config.plugins.as_ref() {
        Some(manager) => manager
            .statuses()
            .into_iter()
            .map(|plugin| plugin.name)
            .collect(),
        None => state
            .config
            .cordis_plugins
            .iter()
            .map(|(name, _)| name.clone())
            .collect(),
    };
    let registry = Registry::for_home(&state.config.home);
    let mut plugins = Vec::new();
    for name in names {
        let Some((package, installed)) =
            plugin_manifest(&state.config.home, &state.config.profile, &name)
        else {
            continue;
        };
        let requirement = plugin_requirement(&state.config.home, &state.config.profile, &name)
            .unwrap_or_else(|| "latest".to_owned());
        let (latest, error) = match registry.packument(&package).await {
            Ok(packument) => (
                resolve_update(&installed, &requirement, &packument),
                String::new(),
            ),
            Err(error) => (None, error.to_string()),
        };
        let update_available = latest.is_some();
        plugins.push(json!({
            "name": name,
            "package": package,
            "installed": installed,
            "requirement": requirement,
            "latest": latest.clone().unwrap_or_else(|| installed.clone()),
            "update_available": update_available,
            "error": error,
        }));
    }
    Ok(Json(json!({"plugins": plugins})))
}

#[derive(Debug, Deserialize)]
pub(crate) struct UpdatePlugin {
    name: String,
}

/// Updates one plugin through the same resolver `plugin npm update` uses: it
/// keeps aliases intact, unlike re-installing the package name.
pub(crate) async fn update_plugin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpdatePlugin>,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    if !valid_plugin_name(&body.name)
        || plugin_install_dir(&state.config.home, &state.config.profile, &body.name).is_none()
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if !plugin_configured(&state, &body.name) {
        return Err(StatusCode::NOT_FOUND);
    }
    let Json(mut value) = run_plugin_cli(&state, &["plugin", "npm", "update", &body.name]).await?;
    if let Some((package, version)) =
        plugin_manifest(&state.config.home, &state.config.profile, &body.name)
    {
        value["package"] = json!(package);
        value["version"] = json!(version);
    }
    Ok(Json(value))
}

#[derive(Debug, Deserialize)]
pub(crate) struct TogglePlugin {
    name: String,
    enabled: bool,
}

pub(crate) async fn toggle_plugin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<TogglePlugin>,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    if !valid_plugin_name(&body.name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let action = if body.enabled { "enable" } else { "disable" };
    run_plugin_cli(&state, &["plugin", "npm", action, &body.name]).await
}

#[derive(Debug, Deserialize)]
pub(crate) struct RemovePlugin {
    name: String,
}

pub(crate) async fn remove_plugin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RemovePlugin>,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    if !valid_plugin_name(&body.name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    run_plugin_cli(&state, &["plugin", "npm", "remove", &body.name]).await
}

/// Client halves (`dsh.client`) of the configured plugins.
pub(crate) async fn plugin_clients(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let (clients, errors) = state
        .config
        .plugins
        .as_ref()
        .map(|manager| manager.client_halves())
        .unwrap_or_default();
    Ok(Json(json!({
        "clients": clients,
        "errors": errors.into_iter().map(|(plugin, error)| json!({"plugin": plugin, "error": error})).collect::<Vec<_>>()
    })))
}

/// Serves the plugin bundle for debugging; the host page inlines it instead.
pub(crate) async fn plugin_client_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, StatusCode> {
    authorize(&state, &headers, query.get("token").map(String::as_str))?;
    let manager = state.config.plugins.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    let half = manager
        .client_half(&name)
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let bytes = tokio::fs::read(&half.path)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "no-store"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}
async fn run_plugin_cli(state: &AppState, arguments: &[&str]) -> Result<Json<Value>, StatusCode> {
    let executable = std::env::current_exe().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut command = tokio::process::Command::new(executable);
    command.args([
        "--home",
        &state.config.home.display().to_string(),
        "--profile",
        &state.config.profile,
    ]);
    command.args(arguments);
    let output = tokio::time::timeout(Duration::from_secs(180), command.output())
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(Json(json!({
        "ok": output.status.success(),
        "output": text.chars().take(4000).collect::<String>()
    })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn version_meta(version: &str) -> dshr_npm::VersionMeta {
        dshr_npm::VersionMeta {
            version: Version::parse(version).expect("version"),
            tarball: String::new(),
            integrity: None,
            shasum: None,
            dependencies: BTreeMap::new(),
            optional_dependencies: BTreeMap::new(),
            peer_dependencies: BTreeMap::new(),
            peer_optional: std::collections::BTreeSet::new(),
        }
    }

    #[test]
    fn plugin_update_respects_the_wrapper_range() {
        let mut versions = BTreeMap::new();
        for version in ["1.4.2", "1.5.0", "2.0.0"] {
            versions.insert(version.to_owned(), version_meta(version));
        }
        let mut dist_tags = BTreeMap::new();
        dist_tags.insert("latest".to_owned(), "2.0.0".to_owned());
        let packument = Packument {
            name: "demo".to_owned(),
            dist_tags,
            versions,
        };
        // ^1.0.0 resolves to 1.5.0, not to the 2.0.0 dist-tag.
        assert_eq!(
            resolve_update("1.4.2", "^1.0.0", &packument).as_deref(),
            Some("1.5.0")
        );
        // Already on the newest matching version: no downgrade/upgrade offer.
        assert_eq!(resolve_update("1.5.0", "^1.0.0", &packument), None);
        // A "latest" requirement follows the dist-tag.
        assert_eq!(
            resolve_update("1.4.2", "latest", &packument).as_deref(),
            Some("2.0.0")
        );
    }
}
