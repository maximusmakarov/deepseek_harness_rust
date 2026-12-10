//! Desktop settings window: server/account/provider forms and the shared
//! `DesktopState` handle the Tauri commands carry.

use std::path::Path;
use std::process::Child;
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use crate::*;

pub(crate) struct DesktopState {
    pub(crate) server: Mutex<Option<Child>>,
    /// Attach target (or the spawned server's loopback URL).
    pub(crate) base_url: String,
    pub(crate) token: String,
}

/// How the shell gets its server. `attach` (the default) opens an existing
/// dshr server; `local` supervises a child `dshr serve` (dev/CI/`--local`).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct ServerSettings {
    #[serde(default = "default_server_mode")]
    pub(crate) mode: String,
    #[serde(default)]
    pub(crate) url: Option<String>,
    #[serde(default)]
    pub(crate) token: Option<String>,
}

pub(crate) fn default_server_mode() -> String {
    // Self-contained by default, like the official desktop: the app runs the
    // harness itself. Attach mode stays available for a remote/other server.
    "local".to_owned()
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            mode: default_server_mode(),
            url: None,
            token: None,
        }
    }
}

pub(crate) fn server_settings_path(home: &Path) -> PathBuf {
    home.join("desktop-server.json")
}

pub(crate) fn load_server_settings(home: &Path) -> ServerSettings {
    let mut settings: ServerSettings = std::fs::read_to_string(server_settings_path(home))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    // Environment wins over the file, so CI and one-off runs need no edit.
    if let Ok(url) = std::env::var("DSHR_DESKTOP_SERVER_URL")
        && !url.trim().is_empty()
    {
        settings.url = Some(url.trim().to_owned());
    }
    if let Ok(token) = std::env::var("DSHR_DESKTOP_TOKEN")
        && !token.trim().is_empty()
    {
        settings.token = Some(token.trim().to_owned());
    }
    if std::env::var("DSHR_DESKTOP_LOCAL").is_ok_and(|value| !value.is_empty() && value != "0") {
        settings.mode = "local".to_owned();
    }
    settings
}

pub(crate) fn save_server_settings(home: &Path, settings: &ServerSettings) -> Result<(), String> {
    let encoded =
        serde_json::to_string_pretty(settings).map_err(|error| format!("serialize: {error}"))?;
    std::fs::write(server_settings_path(home), encoded)
        .map_err(|error| format!("write desktop-server.json: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(
            server_settings_path(home),
            std::fs::Permissions::from_mode(0o600),
        );
    }
    Ok(())
}

/// Trims trailing slashes so `{base}/?token=…` and `{base}/v1/health` stay clean.
pub(crate) fn server_base(url: &str) -> String {
    url.trim().trim_end_matches('/').to_owned()
}

/// URL the webview opens: `{base}/` plus the token when the server needs one.
pub(crate) fn window_url(base_url: &str, token: &str) -> String {
    let base = server_base(base_url);
    if token.is_empty() {
        format!("{base}/")
    } else {
        format!("{base}/?token={token}")
    }
}

/// Checks an attach target's `/v1/health` (unauthenticated by design).
pub(crate) fn attach_health(base_url: &str) -> Result<(), String> {
    let url = format!("{}/v1/health", server_base(base_url));
    let output = Command::new("curl")
        .args(["-fsS", "--max-time", "10", &url])
        .output()
        .map_err(|error| format!("curl: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(format!("server {url} is not reachable: {}", stderr.trim()))
    }
}

/// Validates the settings form the in-app Server settings page submits.
pub(crate) fn validated_server_settings(
    mode: &str,
    url: &str,
    token: &str,
) -> Result<ServerSettings, String> {
    let mode = if mode == "local" { "local" } else { "attach" };
    let mut settings = ServerSettings {
        mode: mode.to_owned(),
        url: None,
        token: None,
    };
    if mode == "attach" {
        let url = url.trim();
        if url.is_empty() {
            return Err("A server URL is required in attach mode".to_owned());
        }
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("The server URL must start with http:// or https://".to_owned());
        }
        settings.url = Some(server_base(url));
        let token = token.trim();
        if !token.is_empty() {
            settings.token = Some(token.to_owned());
        }
    }
    Ok(settings)
}

/// In-app Settings window: account/model and the server choice, mirroring the
/// official desktop's Settings surface instead of native dialogs.
/// Masked preview of a saved credential, like the official `ApiKeyInput`.
pub(crate) fn masked_secret(value: Option<&String>) -> String {
    match value {
        Some(value) if value.len() > 8 => format!("{}…{}", &value[..4], &value[value.len() - 4..]),
        Some(_) => "••••••••".to_owned(),
        None => "not configured".to_owned(),
    }
}

/// In-app Settings window: the official design-system card layout with the
/// provider rows (API key, base URL, model) and the server choice on one page.
pub(crate) fn show_settings(app: &tauri::AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("settings") {
        let _ = window.set_focus();
        return Ok(());
    }
    let home = home_dir();
    let server = load_server_settings(&home);
    let provider = load_provider_settings(&home);
    let env = provider
        .as_ref()
        .map(|settings| settings.env.clone())
        .unwrap_or_default();
    let route = provider
        .as_ref()
        .and_then(|settings| settings.provider.clone())
        .unwrap_or_else(|| "deepseek-account".to_owned());
    let model = provider
        .as_ref()
        .and_then(|settings| settings.model.clone())
        .unwrap_or_else(|| "deepseek-flash".to_owned());
    let openai_model = if route.starts_with("deepseek") {
        "gpt-4o-mini".to_owned()
    } else {
        model.clone()
    };
    let base_url = env
        .get("OPENAI_BASE_URL")
        .cloned()
        .unwrap_or_else(|| "https://api.openai.com/v1".to_owned());
    let deepseek_secret = env
        .get("DSH_DEEPSEEK_TOKEN")
        .or_else(|| env.get("DEEPSEEK_API_KEY"));
    let openai_secret = env
        .get("OPENAI_API_KEY")
        .or_else(|| env.get("ROUTERAI_API_KEY"));
    let deepseek_dot = if deepseek_secret.is_some() {
        "credentialDotConfigured"
    } else {
        "credentialDotMissing"
    };
    let openai_dot = if openai_secret.is_some() {
        "credentialDotConfigured"
    } else {
        "credentialDotMissing"
    };
    let local_mode = server.mode == "local";
    let account_auth = env.contains_key("DSH_DEEPSEEK_TOKEN");
    let update = load_update_status(&home);
    let update_channel = update.channel.clone();
    let update_dot = if update.phase == "error" {
        "credentialDotMissing"
    } else {
        "credentialDotConfigured"
    };
    let update_status = match &update.error_kind {
        Some(kind) => format!("{} [{}]: {}", update.phase, kind, update.detail),
        None => format!("{}: {}", update.phase, update.detail),
    };
    let update_stable = if update.channel == "stable" {
        " selected"
    } else {
        ""
    };
    let update_beta = if update.channel == "beta" {
        " selected"
    } else {
        ""
    };
    let project_folder = load_desktop_folder(&home)
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "server folder (not chosen)".to_owned());
    let replace = |template: &str, pairs: &[(&str, String)]| {
        let mut out = template.to_owned();
        for (key, value) in pairs {
            out = out.replace(&format!("{{{{{key}}}}}"), value);
        }
        out
    };
    let html = replace(
        include_str!("../ui/settings.html"),
        &[
            ("BASE_CSS", include_str!("../ui/base.css").to_owned()),
            ("TOKENS", include_str!("../ui/tokens.css").to_owned()),
            ("MODELS_CSS", include_str!("../ui/models.css").to_owned()),
            ("DEEPSEEK_DOT", deepseek_dot.to_owned()),
            ("OPENAI_DOT", openai_dot.to_owned()),
            ("SERVER_DOT", "credentialDotConfigured".to_owned()),
            (
                "SERVER_TAG",
                if local_mode { "embedded" } else { "attach" }.to_owned(),
            ),
            (
                "SERVER_ROUTE",
                if local_mode {
                    "127.0.0.1 · supervised"
                } else {
                    "remote dshr serve"
                }
                .to_owned(),
            ),
            ("MODEL", escape_html(&model)),
            ("OPENAI_MODEL", escape_html(&openai_model)),
            ("BASE_URL", escape_html(&base_url)),
            (
                "DEEPSEEK_MASK",
                escape_html(&masked_secret(deepseek_secret)),
            ),
            ("OPENAI_MASK", escape_html(&masked_secret(openai_secret))),
            (
                "DEEPSEEK_AUTH_ACCOUNT",
                if account_auth { " selected" } else { "" }.to_owned(),
            ),
            (
                "DEEPSEEK_AUTH_KEY",
                if account_auth { "" } else { " selected" }.to_owned(),
            ),
            (
                "SERVER_URL",
                escape_html(server.url.as_deref().unwrap_or("")),
            ),
            (
                "SERVER_LOCAL",
                if local_mode { " selected" } else { "" }.to_owned(),
            ),
            (
                "SERVER_ATTACH",
                if local_mode { "" } else { " selected" }.to_owned(),
            ),
            ("PROJECT_FOLDER", escape_html(&project_folder)),
            ("UPDATE_DOT", update_dot.to_owned()),
            ("UPDATE_CHANNEL", escape_html(&update_channel)),
            ("UPDATE_STATUS", escape_html(&update_status)),
            ("UPDATE_STABLE", update_stable.to_owned()),
            ("UPDATE_BETA", update_beta.to_owned()),
        ],
    );
    let url = data_url(&html)
        .parse::<tauri::Url>()
        .map_err(tauri::Error::InvalidUrl)?;
    WebviewWindowBuilder::new(app, "settings", WebviewUrl::External(url))
        .title("dshr settings")
        .inner_size(720.0, 780.0)
        .build()?;
    Ok(())
}

/// Settings window form: account/model plus the server choice, mirroring the
/// official desktop's Settings sections.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SettingsForm {
    /// `deepseek-account` or `openai-compatible`.
    #[serde(default)]
    pub(crate) provider: String,
    #[serde(default)]
    pub(crate) model: String,
    #[serde(default)]
    pub(crate) base_url: String,
    /// `account` (DSH_DEEPSEEK_TOKEN) or `api_key` (DEEPSEEK_API_KEY).
    #[serde(default)]
    pub(crate) auth: String,
    #[serde(default)]
    pub(crate) secret: String,
    pub(crate) server_mode: String,
    pub(crate) server_url: String,
    pub(crate) server_token: String,
}

/// Validates the provider part of the one-page form. Keys and base URL go to
/// the environment (desktop.env) that the embedded server inherits, while the
/// route and model are passed to the server as flags so the choice takes effect
/// immediately; an empty key field keeps the previously saved credential.
pub(crate) fn validated_provider_settings(
    provider: &str,
    model: &str,
    base_url: &str,
    auth: &str,
    secret: &str,
    existing: Option<&ProviderSettings>,
) -> Result<ProviderSettings, String> {
    let route = match provider {
        "openai" | "openai-compatible" | "routerai" => "openai-compatible",
        "deepseek" | "deepseek-account" | "deepseek-official" | "" => "deepseek-account",
        other => return Err(format!("unknown provider '{other}'")),
    };
    let model = model.trim();
    let model = if model.is_empty() {
        if route == "deepseek-account" {
            "deepseek-flash"
        } else {
            "gpt-4o-mini"
        }
    } else {
        model
    };
    let mut settings = existing.cloned().unwrap_or_default();
    let mut env = BTreeMap::new();
    let kept = |keys: &[&str]| -> Option<String> {
        existing.and_then(|settings| {
            keys.iter()
                .find_map(|key| settings.env.get(*key).cloned())
                .filter(|value| !value.trim().is_empty())
        })
    };
    let secret = secret.trim();
    if route == "deepseek-account" {
        let key_kind = if auth == "api_key" {
            "DEEPSEEK_API_KEY"
        } else {
            "DSH_DEEPSEEK_TOKEN"
        };
        let value = if secret.is_empty() {
            kept(&[key_kind, "DEEPSEEK_API_KEY", "DSH_DEEPSEEK_TOKEN"])
                .ok_or_else(|| "a DeepSeek account token or API key is required".to_owned())?
        } else {
            secret.to_owned()
        };
        env.insert(key_kind.to_owned(), value);
    } else {
        let value = if secret.is_empty() {
            kept(&["OPENAI_API_KEY", "ROUTERAI_API_KEY"]).ok_or_else(|| {
                "an API key is required for OpenAI-compatible providers".to_owned()
            })?
        } else {
            secret.to_owned()
        };
        env.insert("OPENAI_API_KEY".to_owned(), value);
        let base = base_url.trim();
        let base = if base.is_empty() {
            "https://api.openai.com/v1"
        } else {
            base
        };
        if !(base.starts_with("http://") || base.starts_with("https://")) {
            return Err("the base URL must start with http:// or https://".to_owned());
        }
        env.insert("OPENAI_BASE_URL".to_owned(), base.to_owned());
    }
    if let Some(previous) = settings.env.get("BRAVE_SEARCH_API_KEY") {
        env.insert("BRAVE_SEARCH_API_KEY".to_owned(), previous.clone());
    }
    settings.provider = Some(route.to_owned());
    settings.model = Some(model.to_owned());
    settings.env = env;
    Ok(settings)
}

/// Opens the web UI Settings surface (Models / Web search / Plugins) in the
/// main window; the desktop settings window only covers account + server.
#[tauri::command]
pub(crate) fn open_app_settings(app: AppHandle) -> Result<(), String> {
    let state = app
        .try_state::<DesktopState>()
        .ok_or_else(|| "the app is not running a server yet".to_owned())?;
    let url = format!("{}#settings", window_url(&state.base_url, &state.token));
    let parsed = url
        .parse::<tauri::Url>()
        .map_err(|error| format!("settings url: {error}"))?;
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "the main window is not open".to_owned())?;
    window
        .navigate(parsed)
        .map_err(|error| format!("navigate: {error}"))?;
    let _ = window.show();
    let _ = window.set_focus();
    if let Some(settings) = app.get_webview_window("settings") {
        let _ = settings.close();
    }
    Ok(())
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct NetworkSettings {
    #[serde(default = "default_bind")]
    pub(crate) bind: String,
    #[serde(default)]
    pub(crate) port: u16,
}

pub(crate) fn save_form(app: AppHandle, form: SettingsForm) -> Result<(), String> {
    let home = home_dir();
    let existing = load_provider_settings(&home);
    // A server-only save sends an empty provider and keeps the current route.
    let provider = if form.provider.trim().is_empty() {
        let mut kept = existing.clone().unwrap_or_default();
        kept.env.retain(|name, _| {
            matches!(
                name.as_str(),
                "DSH_DEEPSEEK_TOKEN"
                    | "DEEPSEEK_API_KEY"
                    | "OPENAI_API_KEY"
                    | "OPENAI_BASE_URL"
                    | "ROUTERAI_API_KEY"
                    | "BRAVE_SEARCH_API_KEY"
            )
        });
        kept
    } else {
        validated_provider_settings(
            &form.provider,
            &form.model,
            &form.base_url,
            &form.auth,
            &form.secret,
            existing.as_ref(),
        )?
    };
    let server =
        validated_server_settings(&form.server_mode, &form.server_url, &form.server_token)?;
    if server.mode == "attach"
        && let Some(url) = server.url.as_deref()
    {
        attach_health(url)?;
    }
    save_provider_settings(&home, &provider)?;
    save_server_settings(&home, &server)?;
    app.restart();
}

pub(crate) fn default_bind() -> String {
    "127.0.0.1".to_owned()
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            bind: default_bind(),
            port: 0,
        }
    }
}

pub(crate) fn network_settings_path(home: &Path) -> PathBuf {
    home.join("desktop-network.json")
}

pub(crate) fn load_network_settings(home: &Path) -> NetworkSettings {
    let Ok(text) = std::fs::read_to_string(network_settings_path(home)) else {
        return NetworkSettings::default();
    };
    let mut settings: NetworkSettings = serde_json::from_str(&text).unwrap_or_default();
    if !matches!(settings.bind.as_str(), "127.0.0.1" | "0.0.0.0") {
        settings.bind = default_bind();
    }
    settings
}

pub(crate) fn save_network_settings(home: &Path, settings: &NetworkSettings) -> Result<(), String> {
    let text = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    std::fs::write(network_settings_path(home), text)
        .map_err(|error| format!("write desktop-network.json: {error}"))
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct WindowSettings {
    #[serde(default = "default_window_mode")]
    pub(crate) mode: String,
    #[serde(default)]
    pub(crate) material: bool,
}

pub(crate) fn default_window_mode() -> String {
    "compatibility".to_owned()
}

impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            mode: default_window_mode(),
            material: false,
        }
    }
}

pub(crate) fn window_settings_path(home: &Path) -> PathBuf {
    home.join("desktop-window.json")
}

pub(crate) fn load_window_settings(home: &Path) -> WindowSettings {
    let Ok(text) = std::fs::read_to_string(window_settings_path(home)) else {
        return WindowSettings::default();
    };
    let mut settings: WindowSettings = serde_json::from_str(&text).unwrap_or_default();
    if !matches!(
        settings.mode.as_str(),
        "compatibility" | "enhanced" | "extended"
    ) {
        settings.mode = default_window_mode();
    }
    settings
}

pub(crate) fn save_window_settings(home: &Path, settings: &WindowSettings) -> Result<(), String> {
    let text = serde_json::to_string_pretty(settings).map_err(|error| error.to_string())?;
    std::fs::write(window_settings_path(home), text)
        .map_err(|error| format!("write desktop-window.json: {error}"))
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ProviderSettings {
    pub(crate) provider: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) env: BTreeMap<String, String>,
}

pub(crate) fn desktop_env_path(home: &Path) -> PathBuf {
    home.join("desktop.env")
}

pub(crate) fn has_process_credentials() -> bool {
    [
        "DEEPSEEK_API_KEY",
        "DSH_DEEPSEEK_TOKEN",
        "OPENAI_API_KEY",
        "ROUTERAI_API_KEY",
    ]
    .iter()
    .any(|key| std::env::var_os(key).is_some())
}

pub(crate) fn load_provider_settings(home: &Path) -> Option<ProviderSettings> {
    let text = std::fs::read_to_string(desktop_env_path(home)).ok()?;
    let mut settings = ProviderSettings::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "DSHR_DESKTOP_PROVIDER" => settings.provider = Some(value.trim().to_owned()),
            "DSHR_DESKTOP_MODEL" => settings.model = Some(value.trim().to_owned()),
            key => {
                settings.env.insert(key.to_owned(), value.trim().to_owned());
            }
        }
    }
    Some(settings)
}

pub(crate) fn save_provider_settings(
    home: &Path,
    settings: &ProviderSettings,
) -> Result<(), String> {
    let mut text = String::from("# dshr desktop provider settings\n");
    if let Some(provider) = &settings.provider {
        text.push_str(&format!("DSHR_DESKTOP_PROVIDER={provider}\n"));
    }
    if let Some(model) = &settings.model {
        text.push_str(&format!("DSHR_DESKTOP_MODEL={model}\n"));
    }
    for (key, value) in &settings.env {
        text.push_str(&format!("{key}={value}\n"));
    }
    std::fs::write(desktop_env_path(home), text)
        .map_err(|error| format!("write desktop.env: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            desktop_env_path(home),
            std::fs::Permissions::from_mode(0o600),
        )
        .map_err(|error| format!("chmod desktop.env: {error}"))?;
    }
    Ok(())
}

pub(crate) fn ensure_provider(home: &Path) -> Result<Option<ProviderSettings>, String> {
    if has_process_credentials() {
        return Ok(None);
    }
    if let Some(settings) = load_provider_settings(home) {
        return Ok(Some(settings));
    }
    Err("provider is not configured: open Settings and sign in".to_owned())
}
