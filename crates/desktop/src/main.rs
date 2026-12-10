//! Thin Tauri shell over a dshr server.
//!
//! Attach mode is the default: the window opens an existing server
//! (`desktop-server.json`, `DSHR_DESKTOP_SERVER_URL`/`DSHR_DESKTOP_TOKEN`, or the
//! "Server setup…" tray dialog), so the app is a client and owns no server
//! lifecycle. Local mode (`mode: "local"`, `DSHR_DESKTOP_LOCAL=1` or `--local`)
//! keeps the dev/CI behaviour: spawn a loopback `dshr serve` with a fresh bearer
//! token, wait for `/v1/health`, and stop it on quit.
//!
//! No native APIs are exposed to the page; the protocol is the same HTTP/SSE
//! contract. The tray owns the shell lifecycle: closing the window hides it,
//! profiles restart the shell, and the diagnostics export is available without a
//! running window.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::BTreeMap;
use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

mod app;
mod cli;
mod i18n;
mod instance;
mod lifecycle;
mod login_env;
mod platform;
mod plugin_rpc;
mod recovery;
mod settings;
mod signin;
mod signin_cmd;
mod tray;
mod updates;

pub(crate) use i18n::*;
pub(crate) use lifecycle::*;
pub(crate) use platform::*;
pub(crate) use recovery::*;
pub(crate) use settings::*;
pub(crate) use updates::*;

/// Stops a pending browser sign-in; the waiting loop polls the flag.
#[tauri::command]
async fn pick_project_folder() -> Result<Option<String>, String> {
    signin_cmd::pick_folder().await
}

#[tauri::command]
async fn choose_project_folder(app: AppHandle) -> Result<(), String> {
    signin_cmd::choose_folder(app).await
}

#[tauri::command]
fn cancel_sign_in() -> Result<(), String> {
    signin_cmd::cancel()
}

/// Browser sign-in against the public DeepSeek platform OAuth endpoints; the
/// grant is stored as `DSH_DEEPSEEK_TOKEN` in `desktop.env`.
#[tauri::command]
fn sign_in_deepseek(app: AppHandle) -> Result<String, String> {
    Ok(signin_cmd::start(app))
}

/// Plugin list for the Settings window (same endpoint the web UI uses).
#[tauri::command]
fn plugins_list(app: AppHandle) -> Result<Vec<plugin_rpc::PluginEntry>, String> {
    plugin_rpc::list(app)
}

/// Enables or disables one Cordis plugin through the server.
#[tauri::command]
fn plugin_toggle(app: AppHandle, name: String, enabled: bool) -> Result<(), String> {
    plugin_rpc::toggle(app, name, enabled)
}

#[tauri::command]
fn save_settings_form(app: AppHandle, form: SettingsForm) -> Result<(), String> {
    settings::save_form(app, form)
}

/// Settings window: the current updater state (channel, phase, typed error).
#[tauri::command]
fn update_state() -> UpdateStatus {
    load_update_status(&home_dir())
}

/// Settings window: save the Stable/Beta channel without restarting.
#[tauri::command]
fn save_update_channel_form(channel: String) -> Result<UpdateStatus, String> {
    let home = home_dir();
    let channel = match channel.as_str() {
        "stable" => UpdateChannel::Stable,
        "beta" => UpdateChannel::Beta,
        other => return Err(format!("unknown update channel: {other}")),
    };
    save_update_channel(&home, channel)?;
    Ok(stamp_update_status(
        &home,
        "idle",
        None,
        format!("Update channel: {channel:?}").to_lowercase(),
    ))
}

/// Settings window: check GitHub Releases in the background, then hand the
/// typed status back so the page can render network/disk/checksum failures.
#[tauri::command]
async fn update_check() -> UpdateStatus {
    tauri::async_runtime::spawn_blocking(|| {
        let home = home_dir();
        let _ = check_with_status(&home);
        load_update_status(&home)
    })
    .await
    .unwrap_or_else(|_| load_update_status(&home_dir()))
}

#[tauri::command]
async fn update_download() -> UpdateStatus {
    tauri::async_runtime::spawn_blocking(|| {
        let home = home_dir();
        if let Ok(Some(release)) = check_with_status(&home) {
            let _ = download_with_status(&home, &release);
        }
        load_update_status(&home)
    })
    .await
    .unwrap_or_else(|_| load_update_status(&home_dir()))
}

#[tauri::command]
async fn update_install() -> UpdateStatus {
    tauri::async_runtime::spawn_blocking(|| {
        let home = home_dir();
        let _ = install_with_status(&home);
        load_update_status(&home)
    })
    .await
    .unwrap_or_else(|_| load_update_status(&home_dir()))
}

fn main() {
    app::run();
}

#[tauri::command]
fn recovery_action(app: AppHandle, action: String) {
    recovery::action(app, action)
}

#[cfg(test)]
mod server_settings_tests {
    use super::*;

    #[test]
    fn provider_form_keeps_the_chosen_key_and_route() {
        let existing = ProviderSettings {
            provider: Some("deepseek-account".to_owned()),
            model: Some("deepseek-flash".to_owned()),
            env: BTreeMap::from([
                ("DSH_DEEPSEEK_TOKEN".to_owned(), "saved".to_owned()),
                ("BRAVE_SEARCH_API_KEY".to_owned(), "brave".to_owned()),
            ]),
        };
        let kept =
            validated_provider_settings("deepseek-account", "", "", "account", "", Some(&existing))
                .expect("kept");
        assert_eq!(kept.provider.as_deref(), Some("deepseek-account"));
        assert_eq!(kept.model.as_deref(), Some("deepseek-flash"));
        assert_eq!(
            kept.env.get("DSH_DEEPSEEK_TOKEN").map(String::as_str),
            Some("saved")
        );
        assert_eq!(
            kept.env.get("BRAVE_SEARCH_API_KEY").map(String::as_str),
            Some("brave")
        );

        let openai = validated_provider_settings(
            "openai-compatible",
            "gpt-4o-mini",
            "https://api.example/v1",
            "api_key",
            "sk-test",
            Some(&existing),
        )
        .expect("openai");
        assert_eq!(openai.provider.as_deref(), Some("openai-compatible"));
        assert_eq!(openai.model.as_deref(), Some("gpt-4o-mini"));
        assert_eq!(
            openai.env.get("OPENAI_API_KEY").map(String::as_str),
            Some("sk-test")
        );
        assert_eq!(
            openai.env.get("OPENAI_BASE_URL").map(String::as_str),
            Some("https://api.example/v1")
        );
        assert!(!openai.env.contains_key("DSH_DEEPSEEK_TOKEN"));
        assert!(
            validated_provider_settings("openai-compatible", "m", "ftp://x", "api_key", "k", None)
                .is_err()
        );
        assert!(validated_provider_settings("nope", "m", "", "api_key", "k", None).is_err());
    }

    #[test]
    fn settings_ui_assets_are_the_official_design_system() {
        let template = include_str!("../ui/settings.html");
        for placeholder in [
            "{{BASE_CSS}}",
            "{{TOKENS}}",
            "{{MODELS_CSS}}",
            "{{DEEPSEEK_DOT}}",
            "{{OPENAI_DOT}}",
            "{{SERVER_DOT}}",
            "{{UPDATE_DOT}}",
            "{{UPDATE_CHANNEL}}",
            "{{UPDATE_STATUS}}",
        ] {
            assert!(template.contains(placeholder), "missing {placeholder}");
        }
        assert!(template.contains("rowCard") && template.contains("keyInput"));
        for marker in [
            "editor-updates",
            "update-channel",
            "update_check",
            "update_download",
            "update_install",
            "describeUpdate",
        ] {
            assert!(template.contains(marker), "missing updates marker {marker}");
        }
        assert!(include_str!("../ui/base.css").contains("--dsw-radius-xl: 20px"));
        assert!(include_str!("../ui/tokens.css").contains("--dsw-alias-label-primary"));
        assert!(include_str!("../ui/models.css").contains(".credentialDotConfigured"));
    }

    #[test]
    fn attach_requires_an_http_url() {
        assert!(validated_server_settings("attach", "", "").is_err());
        assert!(validated_server_settings("attach", "127.0.0.1:4317", "").is_err());
        let settings =
            validated_server_settings("attach", "http://127.0.0.1:4317/ ", " tok ").expect("valid");
        assert_eq!(settings.mode, "attach");
        assert_eq!(settings.url.as_deref(), Some("http://127.0.0.1:4317"));
        assert_eq!(settings.token.as_deref(), Some("tok"));
    }

    #[test]
    fn local_mode_ignores_url_and_token() {
        let settings =
            validated_server_settings("local", "http://ignored", "secret").expect("local");
        assert_eq!(settings.mode, "local");
        assert!(settings.url.is_none());
        assert!(settings.token.is_none());
    }

    #[test]
    fn the_embedded_server_is_the_default() {
        let dir = tempfile::tempdir().expect("dir");
        let settings = load_server_settings(dir.path());
        assert_eq!(settings.mode, "local");
        assert!(settings.url.is_none());
    }

    #[test]
    fn server_settings_round_trip() {
        let dir = tempfile::tempdir().expect("dir");
        let settings = ServerSettings {
            mode: "attach".to_owned(),
            url: Some("http://127.0.0.1:4317".to_owned()),
            token: Some("secret".to_owned()),
        };
        save_server_settings(dir.path(), &settings).expect("save");
        let loaded = load_server_settings(dir.path());
        assert_eq!(loaded.mode, "attach");
        assert_eq!(loaded.url.as_deref(), Some("http://127.0.0.1:4317"));
        assert_eq!(loaded.token.as_deref(), Some("secret"));
    }

    #[test]
    fn window_url_carries_the_token_only_when_present() {
        assert_eq!(
            window_url("http://127.0.0.1:4317/", "abc"),
            "http://127.0.0.1:4317/?token=abc"
        );
        assert_eq!(
            window_url("http://127.0.0.1:4317", ""),
            "http://127.0.0.1:4317/"
        );
        assert_eq!(server_base(" http://host:1// "), "http://host:1");
    }
}

fn free_port() -> std::io::Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    Ok(listener.local_addr()?.port())
}

fn wait_health(port: u16, timeout: Duration) -> std::io::Result<()> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            Duration::from_millis(250),
        )
        .is_ok()
        {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    Err(std::io::Error::other(format!(
        "dshr serve did not start on port {port} within {timeout:?}"
    )))
}

fn find_binary() -> std::io::Result<PathBuf> {
    if let Some(path) = std::env::var_os("DSHR_BIN") {
        return Ok(PathBuf::from(path));
    }
    if let Ok(current) = std::env::current_exe()
        && let Some(parent) = current.parent()
    {
        let sibling = parent.join(if cfg!(windows) { "dshr.exe" } else { "dshr" });
        if sibling.is_file() {
            return Ok(sibling);
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join(if cfg!(windows) { "dshr.exe" } else { "dshr" });
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
    }
    Err(std::io::Error::other(
        "dshr binary not found; build `dshr-cli` or set DSHR_BIN",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn free_port_is_usable() {
        // Another process can grab the ephemeral port between bind and rebind,
        // so a single attempt is racy; the function is correct if a fresh
        // probe yields a bindable port.
        let mut last = String::new();
        for _ in 0..10 {
            let port = free_port().expect("port");
            assert_ne!(port, 0);
            match TcpListener::bind(("127.0.0.1", port)) {
                Ok(listener) => {
                    drop(listener);
                    return;
                }
                Err(error) => last = error.to_string(),
            }
        }
        panic!("no free port rebind succeeded: {last}");
    }

    #[test]
    fn selects_update_assets_and_checksums() {
        let release = parse_release(
            r#"{"tag_name":"v1.2.3","html_url":"https://example.test",
                "assets":[
                  {"name":"dshr-1.2.3-macos.zip","browser_download_url":"https://example.test/app.zip"},
                  {"name":"SHA256SUMS","browser_download_url":"https://example.test/sums"}
                ]}"#,
        )
        .expect("release");
        assert_eq!(
            release.macos_zip.as_deref(),
            Some("https://example.test/app.zip")
        );
        assert_eq!(
            release.checksums.as_deref(),
            Some("https://example.test/sums")
        );
        let sums = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa  dshr-1.2.3-macos.zip\nbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb  other.zip\n";
        assert_eq!(
            checksum_for(sums, "dshr-1.2.3-macos.zip").as_deref(),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
        assert!(checksum_for(sums, "missing.zip").is_none());
    }

    #[test]
    fn writes_terminal_shims() {
        let home =
            std::env::temp_dir().join(format!("dshr-terminal-test-{}", uuid::Uuid::new_v4()));
        let folder = home.join("workspace");
        std::fs::create_dir_all(&folder).expect("folder");
        let script = write_terminal_script(&home, "work", &folder).expect("script");
        let text = std::fs::read_to_string(&script).expect("script text");
        assert!(text.contains("DSHR_HOME"), "{text}");
        assert!(text.contains("work"), "{text}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn classifies_update_failures_into_typed_kinds() {
        assert_eq!(
            classify_update_error("curl: (6) Could not resolve host"),
            "network"
        );
        assert_eq!(
            classify_update_error("GitHub API HTTP error: 503"),
            "network"
        );
        assert_eq!(
            classify_update_error("disk space: only 10 MiB free"),
            "disk"
        );
        assert_eq!(
            classify_update_error("checksum mismatch for x: expected a, got b"),
            "checksum"
        );
        assert_eq!(
            classify_update_error("release has no macOS zip asset"),
            "asset"
        );
        assert_eq!(
            classify_update_error("the app is not running from a .app bundle"),
            "install"
        );
        assert_eq!(classify_update_error("something else"), "other");
    }

    #[test]
    fn update_status_round_trips_and_follows_the_channel_file() {
        let home =
            std::env::temp_dir().join(format!("dshr-update-status-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).expect("home");
        let status = fail_update_status(&home, "curl: (7) Failed to connect");
        assert_eq!(status.phase, "error");
        assert_eq!(status.error_kind.as_deref(), Some("network"));
        assert!(!status.updated_at.is_empty());
        assert_eq!(load_update_status(&home), status);

        save_update_channel(&home, UpdateChannel::Beta).expect("channel");
        let reloaded = load_update_status(&home);
        assert_eq!(reloaded.channel, "beta");
        assert_eq!(reloaded.phase, "error");

        let idle = stamp_update_status(&home, "idle", None, "Up to date");
        assert_eq!(idle.error_kind, None);
        assert_eq!(load_update_status(&home).detail, "Up to date");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn parses_df_available_blocks() {
        let text = "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/disk1s1 100000 20000 80000 20% /\n";
        assert_eq!(parse_df_available(text), Some(80000 * 1024));
        assert_eq!(parse_df_available(""), None);
        assert_eq!(parse_df_available("Filesystem\n/dev/disk1s1 nope"), None);
    }

    #[test]
    fn recovery_window_lists_cordis_plugins() {
        let home =
            std::env::temp_dir().join(format!("dshr-recovery-plugins-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).expect("home");
        let html = recovery_html_with_plugins(
            &"boom",
            &home,
            &[("demo".to_owned(), true), ("other".to_owned(), false)],
        );
        assert!(html.contains("Disable demo"), "{html}");
        assert!(html.contains("Enable other"), "{html}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn plugin_markers_disable_plugins() {
        let home = std::env::temp_dir().join(format!("dshr-plugins-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).expect("home");
        assert!(!plugins_disabled(&home));
        std::fs::write(home.join("plugins-disabled"), "1\n").expect("write");
        assert!(plugins_disabled(&home));
        std::fs::remove_file(home.join("plugins-disabled")).expect("remove");
        std::fs::write(home.join("desktop-safe-mode"), "1\n").expect("safe");
        assert!(plugins_disabled(&home));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn recovery_window_lists_profiles_and_escapes_errors() {
        let home =
            std::env::temp_dir().join(format!("dshr-recovery-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).expect("home");
        let profile = home.join("profiles").join("work");
        std::fs::create_dir_all(&profile).expect("profile");
        std::fs::write(profile.join("config.yaml"), "profile: work\n").expect("config");
        let html = recovery_html(&"<boom>", &home);
        assert!(html.contains("profile:work"), "{html}");
        assert!(html.contains("&lt;boom&gt;"));
        assert!(html.contains("Open config folder"));
        assert!(html.contains("Disable plugins"));
        std::fs::write(home.join("plugins-disabled"), "1\n").expect("marker");
        assert!(home.join("plugins-disabled").is_file());
        std::fs::remove_file(home.join("plugins-disabled")).expect("remove");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn saves_and_loads_the_update_channel() {
        let home = std::env::temp_dir().join(format!("dshr-channel-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&home).expect("home");
        assert_eq!(load_update_channel(&home), UpdateChannel::Stable);
        save_update_channel(&home, UpdateChannel::Beta).expect("save");
        assert_eq!(load_update_channel(&home), UpdateChannel::Beta);
        let releases = r#"[{"tag_name":"v9.0.0","html_url":"u","assets":[]},
            {"tag_name":"v9.1.0","html_url":"u","assets":[{"name":"x-macos.zip","browser_download_url":"x"}]}]"#;
        let release = parse_beta_releases(releases).expect("release");
        assert_eq!(release.version, "9.1.0");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn saves_and_loads_the_desktop_folder() {
        let home = std::env::temp_dir().join(format!("dshr-folder-test-{}", uuid::Uuid::new_v4()));
        let workspace = home.join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace");
        save_desktop_folder(&home, Some(&workspace)).expect("save");
        assert_eq!(
            load_desktop_folder(&home).as_deref(),
            Some(workspace.as_path())
        );
        save_desktop_folder(&home, None).expect("clear");
        assert!(load_desktop_folder(&home).is_none());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn saves_and_loads_network_settings() {
        let dir = std::env::temp_dir().join(format!("dshr-network-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let settings = NetworkSettings {
            bind: "0.0.0.0".into(),
            port: 4317,
        };
        save_network_settings(&dir, &settings).expect("save");
        let loaded = load_network_settings(&dir);
        assert_eq!(loaded.bind, "0.0.0.0");
        assert_eq!(loaded.port, 4317);
        std::fs::write(
            dir.join("desktop-network.json"),
            r#"{"bind":"bogus","port":0}"#,
        )
        .expect("write");
        assert_eq!(load_network_settings(&dir).bind, "127.0.0.1");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_the_newest_downloaded_app() {
        let home = std::env::temp_dir().join(format!("dshr-updates-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(home.join("updates/1.2.3/app/dshr.app")).expect("app");
        let found = newest_downloaded_app(&home).expect("app");
        assert!(found.ends_with("dshr.app"), "{}", found.display());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn finds_the_running_app_bundle() {
        let executable = Path::new("/Applications/dshr.app/Contents/MacOS/dshr-desktop");
        assert_eq!(
            current_app_bundle(executable).as_deref(),
            Some(Path::new("/Applications/dshr.app"))
        );
        assert!(current_app_bundle(Path::new("/tmp/dshr")).is_none());
    }

    #[test]
    fn remembers_the_last_known_good_profile() {
        let dir = std::env::temp_dir().join(format!("dshr-lastgood-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        save_last_good(&dir, "default");
        assert!(load_last_good(&dir).is_none());
        save_last_good(&dir, "work");
        assert_eq!(load_last_good(&dir).as_deref(), Some("work"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_and_loads_window_settings() {
        let dir = std::env::temp_dir().join(format!("dshr-window-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let settings = WindowSettings {
            mode: "enhanced".into(),
            material: true,
        };
        save_window_settings(&dir, &settings).expect("save");
        let loaded = load_window_settings(&dir);
        assert_eq!(loaded.mode, "enhanced");
        assert!(loaded.material);
        save_window_settings(
            &dir,
            &WindowSettings {
                mode: "extended".into(),
                material: false,
            },
        )
        .expect("save extended");
        assert_eq!(load_window_settings(&dir).mode, "extended");
        std::fs::write(
            dir.join("desktop-window.json"),
            r#"{"mode":"bogus","material":false}"#,
        )
        .expect("write");
        assert_eq!(load_window_settings(&dir).mode, "compatibility");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saves_and_loads_provider_settings() {
        let dir = std::env::temp_dir().join(format!("dshr-provider-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let settings = ProviderSettings {
            provider: Some("deepseek-account".into()),
            model: Some("deepseek-flash".into()),
            env: BTreeMap::from([("DEEPSEEK_API_KEY".to_owned(), "secret".to_owned())]),
        };
        save_provider_settings(&dir, &settings).expect("save");
        let loaded = load_provider_settings(&dir).expect("load");
        assert_eq!(loaded.provider.as_deref(), Some("deepseek-account"));
        assert_eq!(loaded.model.as_deref(), Some("deepseek-flash"));
        assert_eq!(loaded.env["DEEPSEEK_API_KEY"], "secret");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn validates_and_creates_profiles() {
        assert!(valid_profile_name("work"));
        assert!(valid_profile_name("work-2.x"));
        assert!(!valid_profile_name(""));
        assert!(!valid_profile_name("default"));
        assert!(!valid_profile_name("../escape"));
        assert!(!valid_profile_name("a b"));

        let dir = std::env::temp_dir().join(format!("dshr-profile-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        assert_eq!(create_profile(&dir, "work").expect("create"), "work");
        assert!(dir.join("profiles/work").is_dir());
        assert!(create_profile(&dir, "work").is_err());
        assert!(create_profile(&dir, "..").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn initializes_a_empty_home() {
        let dir = std::env::temp_dir().join(format!("dshr-home-test-{}", uuid::Uuid::new_v4()));
        assert!(ensure_home(&dir));
        assert!(dir.join("README.txt").is_file());
        assert_eq!(
            std::fs::read_to_string(dir.join("desktop-profile")).expect("profile"),
            "default\n"
        );
        assert!(!ensure_home(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.1.0", "0.1.1"));
        assert!(is_newer("0.1.0", "v0.2.0"));
        assert!(!is_newer("0.2.0", "0.2.0"));
        assert!(!is_newer("0.2.0", "0.1.9"));
        assert!(is_newer("1.0.0", "1.0.1-rc.1"));
    }

    #[test]
    fn parses_a_release_payload() {
        let release = parse_release(
            r#"{"tag_name":"v9.9.9","html_url":"https://example.test/releases/v9.9.9"}"#,
        )
        .expect("release");
        assert_eq!(release.version, "9.9.9");
        assert_eq!(release.url, "https://example.test/releases/v9.9.9");
        assert!(parse_release("{}").is_none());
    }

    #[test]
    fn parses_a_folder_argument() {
        let dir = std::env::temp_dir().join(format!("dshr-desktop-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let args = vec!["dshr-desktop".to_owned(), dir.display().to_string()];
        assert_eq!(
            folder_argument(&args).expect("folder").expect("some"),
            std::fs::canonicalize(&dir).expect("canonical")
        );
        let file = dir.join("file.txt");
        std::fs::write(&file, b"x").expect("file");
        let args = vec!["dshr-desktop".to_owned(), file.display().to_string()];
        assert!(folder_argument(&args).is_err());
        assert!(
            folder_argument(&["dshr-desktop".to_owned()])
                .expect("none")
                .is_none()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_default_and_custom_profiles() {
        let dir = std::env::temp_dir().join(format!("dshr-desktop-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("profiles/work")).expect("profile");
        std::fs::create_dir_all(dir.join("profiles/other")).expect("profile");
        let profiles = list_profiles(&dir);
        assert_eq!(profiles, vec!["default", "other", "work"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_a_binary_from_the_environment() {
        let dir = std::env::temp_dir().join(format!("dshr-desktop-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).expect("dir");
        let binary = dir.join("dshr");
        std::fs::write(&binary, b"#!/bin/sh\n").expect("write");
        // SAFETY: the test process owns this variable; no other test reads it.
        unsafe { std::env::set_var("DSHR_BIN", &binary) };
        assert_eq!(find_binary().expect("binary"), binary);
        unsafe { std::env::remove_var("DSHR_BIN") };
        let _ = std::fs::remove_dir_all(&dir);
    }
}
