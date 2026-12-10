//! Desktop plugin bridge: calls the server plugin endpoints through curl with
//! the running server's token.

use tauri::AppHandle;

use crate::*;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct PluginEntry {
    name: String,
    enabled: bool,
}

pub(crate) fn server_call(
    app: &tauri::AppHandle,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<String, String> {
    let state = app
        .try_state::<DesktopState>()
        .ok_or_else(|| "the app is not running a server yet".to_owned())?;
    let url = format!("{}{path}", server_base(&state.base_url));
    let mut command = Command::new("curl");
    command.args(["-fsS", "--max-time", "20", "-X", method, &url]);
    command
        .arg("-H")
        .arg(format!("Authorization: Bearer {}", state.token));
    if let Some(body) = body {
        command.args(["-H", "content-type: application/json"]);
        command.arg("--data-binary").arg(body);
    }
    let output = command.output().map_err(|error| format!("curl: {error}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("server request failed: {}", stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

/// Plugin list for the Settings window (same endpoint the web UI uses).
pub(crate) fn list(app: AppHandle) -> Result<Vec<PluginEntry>, String> {
    let body = server_call(&app, "GET", "/v1/plugins/installed", None)?;
    let parsed: serde_json::Value =
        serde_json::from_str(&body).map_err(|error| format!("plugins: {error}"))?;
    Ok(parsed
        .get("plugins")
        .and_then(serde_json::Value::as_array)
        .map(|plugins| {
            plugins
                .iter()
                .filter_map(|plugin| {
                    Some(PluginEntry {
                        name: plugin.get("name")?.as_str()?.to_owned(),
                        enabled: plugin.get("enabled")?.as_bool().unwrap_or(false),
                    })
                })
                .collect()
        })
        .unwrap_or_default())
}

/// Enables or disables one Cordis plugin through the server.
pub(crate) fn toggle(app: AppHandle, name: String, enabled: bool) -> Result<(), String> {
    let body = serde_json::json!({ "name": name, "enabled": enabled }).to_string();
    server_call(&app, "POST", "/v1/plugins/toggle", Some(&body))?;
    Ok(())
}
