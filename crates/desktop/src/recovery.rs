//! Recovery window and profile management: the fallback window when startup
//! fails, its actions (retry/safe mode/diagnostics/config/plugin toggle), and
//! the small profile helpers.

use std::path::Path;
use std::process::Command;

use crate::*;

pub(crate) fn action(app: tauri::AppHandle, action: String) {
    let home = home_dir();
    match action.as_str() {
        "retry" => app.restart(),
        "safe" => {
            let _ = std::fs::write(home.join("desktop-safe-mode"), "1\n");
            app.restart()
        }
        "diagnostics" => match export_diagnostics() {
            Ok(path) => notify("diagnostics exported", &path.display().to_string()),
            Err(error) => notify("diagnostics failed", &error.to_string()),
        },
        "quit" => app.exit(0),
        "config" => {
            let _ = Command::new("open").arg(&home).spawn();
        }
        action if action.starts_with("plugin:") => {
            let mut parts = action.trim_start_matches("plugin:").rsplitn(2, ':');
            let enabled = parts.next() == Some("true");
            let name = parts.next().unwrap_or_default();
            let profile = current_profile(&home);
            if let Ok(binary) = find_binary() {
                let verb = if enabled { "disable" } else { "enable" };
                let _ = Command::new(binary)
                    .args([
                        "--home",
                        home.to_str().unwrap_or_default(),
                        "--profile",
                        &profile,
                        "plugin",
                        "npm",
                        verb,
                        name,
                    ])
                    .status();
            }
            app.restart()
        }
        "disable-plugins" => {
            let _ = std::fs::write(home.join("plugins-disabled"), "1\n");
            app.restart()
        }
        "enable-plugins" => {
            let _ = std::fs::remove_file(home.join("plugins-disabled"));
            app.restart()
        }
        action if action.starts_with("profile:") => {
            let name = action.trim_start_matches("profile:");
            let _ = std::fs::write(home.join("desktop-profile"), format!("{name}\n"));
            app.restart()
        }
        _ => {}
    }
}

pub(crate) fn show_recovery_window(
    app: &tauri::AppHandle,
    error: &dyn std::fmt::Display,
) -> tauri::Result<()> {
    let html = recovery_html(error, &home_dir());
    let url: tauri::Url = data_url(&html)
        .parse::<tauri::Url>()
        .map_err(tauri::Error::InvalidUrl)?;
    WebviewWindowBuilder::new(app, "recovery", WebviewUrl::External(url))
        .title("dshr recovery")
        .inner_size(620.0, 420.0)
        .build()?;
    Ok(())
}

pub(crate) fn recovery_html(error: &dyn std::fmt::Display, home: &Path) -> String {
    let profile = current_profile(home);
    recovery_html_with_plugins(error, home, &cordis_plugins(home, &profile))
}

pub(crate) fn recovery_html_with_plugins(
    error: &dyn std::fmt::Display,
    home: &Path,
    plugins: &[(String, bool)],
) -> String {
    let error = escape_html(&error.to_string());
    let mut profiles = String::new();
    for profile in list_profiles(home) {
        let action = serde_json::to_string(&format!("profile:{profile}")).unwrap_or_default();
        profiles.push_str(&format!(
            "<button onclick=\"window.__TAURI__.core.invoke('recovery_action',{{action:{}}})\">{}</button>",
            escape_html(&action),
            escape_html(&profile),
        ));
    }
    let mut plugin_buttons = String::new();
    for (name, enabled) in plugins {
        if !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "@/_-".contains(ch))
        {
            continue;
        }
        let (verb, state) = if *enabled {
            ("Disable", "true")
        } else {
            ("Enable", "false")
        };
        plugin_buttons.push_str(&format!(
            "<button onclick=\"window.__TAURI__.core.invoke('recovery_action',{{action:'plugin:{name}:{state}'}})\">{verb} {name}</button>"
        ));
    }
    format!(
        "<!doctype html><meta charset=\"utf-8\"><style>body{{font:14px ui-sans-serif;margin:24px;background:#1b1b1b;color:#eee}}button{{margin:6px;padding:8px 14px;border-radius:6px;border:1px solid #555;background:#222;color:#eee;cursor:pointer}}pre{{white-space:pre-wrap;color:#f88}}</style><h2>dshr could not start</h2><pre>{error}</pre><p>Retry after fixing the provider/config, or start in safe mode (external plugins disabled).</p><button onclick=\"window.__TAURI__.core.invoke('recovery_action',{{action:'retry'}})\">Retry</button><button onclick=\"window.__TAURI__.core.invoke('recovery_action',{{action:'safe'}})\">Safe mode</button><button onclick=\"window.__TAURI__.core.invoke('recovery_action',{{action:'diagnostics'}})\">Export diagnostics</button><button onclick=\"window.__TAURI__.core.invoke('recovery_action',{{action:'config'}})\">Open config folder</button><button onclick=\"window.__TAURI__.core.invoke('recovery_action',{{action:'disable-plugins'}})\">Disable plugins</button><button onclick=\"window.__TAURI__.core.invoke('recovery_action',{{action:'enable-plugins'}})\">Enable plugins</button><button onclick=\"window.__TAURI__.core.invoke('recovery_action',{{action:'quit'}})\">Quit</button><h3>Profiles</h3>{profiles}<h3>Cordis plugins</h3>{plugin_buttons}"
    )
}

pub(crate) fn cordis_plugins(home: &Path, profile: &str) -> Vec<(String, bool)> {
    let Ok(binary) = find_binary() else {
        return Vec::new();
    };
    let Ok(output) = Command::new(binary)
        .args([
            "--home",
            home.to_str().unwrap_or_default(),
            "--profile",
            profile,
            "plugin",
            "npm",
            "list",
            "--json",
        ])
        .output()
    else {
        return Vec::new();
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(&output.stdout) else {
        return Vec::new();
    };
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|plugin| {
            Some((
                plugin["name"].as_str()?.to_owned(),
                plugin["enabled"].as_bool().unwrap_or(true),
            ))
        })
        .collect()
}

pub(crate) fn data_url(html: &str) -> String {
    let mut out = String::from("data:text/html;charset=utf-8,");
    for byte in html.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

pub(crate) fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(crate) fn ensure_home(home: &Path) -> bool {
    let fresh = !home.is_dir();
    if fresh {
        let _ = std::fs::create_dir_all(home);
        let readme = "dshr desktop home\n\n\
                      Configure the provider with DEEPSEEK_API_KEY or a config.yaml,\n\
                      then restart the app. Profiles live in ./profiles/<name>.\n";
        let _ = std::fs::write(home.join("README.txt"), readme);
    }
    if !home.join("desktop-profile").is_file() {
        let _ = std::fs::write(home.join("desktop-profile"), "default\n");
    }
    fresh
}

pub(crate) fn valid_profile_name(name: &str) -> bool {
    !name.is_empty()
        && name != "default"
        && name.len() <= 64
        && name.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')
        })
}

pub(crate) fn create_profile(home: &Path, name: &str) -> Result<String, String> {
    let name = name.trim();
    if !valid_profile_name(name) {
        return Err(
            "profile name must be 1-64 ASCII letters, digits, '.', '-' or '_' and not 'default'"
                .to_owned(),
        );
    }
    let directory = home.join("profiles").join(name);
    if directory.exists() {
        return Err(format!("profile '{name}' already exists"));
    }
    std::fs::create_dir_all(&directory)
        .map_err(|error| format!("create {}: {error}", directory.display()))?;
    Ok(name.to_owned())
}

pub(crate) fn prompt_text(title: &str, prompt: &str, default: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "display dialog \"{}\" default answer \"{}\" buttons {{\"Cancel\", \"OK\"}} default button \"OK\" with title \"{}\"",
            escape_osascript(prompt),
            escape_osascript(default),
            escape_osascript(title)
        );
        let output = Command::new("osascript")
            .args(["-e", &script])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        text.split("text returned:")
            .nth(1)
            .map(|value| value.trim().to_owned())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let output = Command::new("zenity")
            .args(["--entry", "--title", title, "--text", prompt])
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        Some(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }
    #[cfg(not(unix))]
    {
        let _ = (title, prompt, default);
        None
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn escape_osascript(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

pub(crate) fn show_error(title: &str, message: &str) {
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "display dialog \"{}\" buttons {{\"OK\"}} default button 1 with title \"{}\" with icon caution",
            escape_osascript(message),
            escape_osascript(title)
        );
        let _ = Command::new("osascript").args(["-e", &script]).status();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = Command::new("zenity")
            .args(["--error", "--title", title, "--text", message])
            .status();
    }
    #[cfg(not(unix))]
    {
        eprintln!("{title}: {message}");
    }
}

pub(crate) fn folder_argument(args: &[String]) -> Result<Option<PathBuf>, String> {
    let mut positional = args.iter().skip(1).filter(|arg| !arg.starts_with('-'));
    let Some(value) = positional.next() else {
        return Ok(None);
    };
    let path = PathBuf::from(value);
    if !path.exists() {
        return Err(format!("folder does not exist: {}", path.display()));
    }
    if !path.is_dir() {
        return Err(format!("not a folder: {}", path.display()));
    }
    Ok(Some(std::fs::canonicalize(&path).map_err(|error| {
        format!("folder {}: {error}", path.display())
    })?))
}
