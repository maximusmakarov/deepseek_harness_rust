//! System tray: menu items, hotkeys/desktop actions and the "About" dialog.
//!
//! Extracted from the desktop root; it takes the app handle, the home directory
//! and the profile, so it stays independent of the rest of the shell state.

use std::path::Path;

use tauri::Manager;
use tauri::menu::{Menu, MenuItem, Submenu};
use tauri::tray::TrayIconBuilder;

use crate::*;

pub(crate) fn build_tray(
    app: &mut tauri::App,
    home: &Path,
    profile: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let show = MenuItem::with_id(app, "show", tr("Show window"), true, None::<&str>)?;
    let hide = MenuItem::with_id(app, "hide", tr("Hide window"), true, None::<&str>)?;
    let browser = MenuItem::with_id(app, "browser", tr("Open in browser"), true, None::<&str>)?;
    let terminal = MenuItem::with_id(app, "terminal", tr("Open terminal"), true, None::<&str>)?;
    let install_cli = MenuItem::with_id(
        app,
        "install-cli",
        "Install CLI command…",
        true,
        None::<&str>,
    )?;
    let new_profile =
        MenuItem::with_id(app, "new-profile", tr("New profile…"), true, None::<&str>)?;
    let settings_item = MenuItem::with_id(app, "settings", tr("Settings…"), true, None::<&str>)?;
    let project_folder = MenuItem::with_id(
        app,
        "project-folder",
        tr("Open project folder…"),
        true,
        None::<&str>,
    )?;
    let about = MenuItem::with_id(app, "about", tr("About dshr"), true, None::<&str>)?;
    let devtools = MenuItem::with_id(app, "devtools", tr("Developer tools"), true, None::<&str>)?;
    let config_folder = MenuItem::with_id(
        app,
        "config-folder",
        "Open config folder",
        true,
        None::<&str>,
    )?;
    let diagnostics = MenuItem::with_id(
        app,
        "diagnostics",
        "Export diagnostics…",
        true,
        None::<&str>,
    )?;
    let updates = MenuItem::with_id(app, "updates", tr("Check for updates…"), true, None::<&str>)?;
    let download = MenuItem::with_id(
        app,
        "download-update",
        "Download update…",
        true,
        None::<&str>,
    )?;
    let safe_restart = MenuItem::with_id(
        app,
        "safe-restart",
        "Restart in safe mode",
        true,
        None::<&str>,
    )?;
    let normal_restart = MenuItem::with_id(
        app,
        "normal-restart",
        "Restart normally",
        true,
        None::<&str>,
    )?;
    let channel = load_update_channel(home);
    let updates_menu = Submenu::new(app, "Updates", true)?;
    let stable = MenuItem::with_id(
        app,
        "channel:stable",
        if channel == UpdateChannel::Stable {
            "✓ Stable"
        } else {
            "Stable"
        },
        true,
        None::<&str>,
    )?;
    let beta = MenuItem::with_id(
        app,
        "channel:beta",
        if channel == UpdateChannel::Beta {
            "✓ Beta (prereleases)"
        } else {
            "Beta (prereleases)"
        },
        true,
        None::<&str>,
    )?;
    updates_menu.append(&stable)?;
    updates_menu.append(&beta)?;

    let rollback = MenuItem::with_id(app, "rollback", tr("Rollback profile"), true, None::<&str>)?;
    let install = MenuItem::with_id(
        app,
        "install-update",
        "Install downloaded update…",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", tr("Quit"), true, None::<&str>)?;

    let window_settings = load_window_settings(home);
    let network = load_network_settings(home);
    let network_menu = Submenu::new(app, tr("Network"), true)?;
    let local = MenuItem::with_id(
        app,
        "network:local",
        if network.bind == "127.0.0.1" {
            "✓ Local only"
        } else {
            "Local only"
        },
        true,
        None::<&str>,
    )?;
    let lan = MenuItem::with_id(
        app,
        "network:lan",
        if network.bind == "0.0.0.0" {
            "✓ LAN (0.0.0.0)"
        } else {
            "LAN (0.0.0.0)"
        },
        true,
        None::<&str>,
    )?;
    let set_port = MenuItem::with_id(app, "network:port", tr("Set port…"), true, None::<&str>)?;
    network_menu.append(&local)?;
    network_menu.append(&lan)?;
    network_menu.append(&set_port)?;

    let window_menu = Submenu::new(app, tr("Window"), true)?;
    let mode_compat = MenuItem::with_id(
        app,
        "window:mode:compatibility",
        if window_settings.mode == "compatibility" {
            "✓ Compatibility"
        } else {
            "Compatibility"
        },
        true,
        None::<&str>,
    )?;
    let mode_enhanced = MenuItem::with_id(
        app,
        "window:mode:enhanced",
        if window_settings.mode == "enhanced" {
            "✓ Enhanced"
        } else {
            "Enhanced"
        },
        true,
        None::<&str>,
    )?;
    let mode_extended = MenuItem::with_id(
        app,
        "window:mode:extended",
        if window_settings.mode == "extended" {
            "✓ Extended"
        } else {
            "Extended"
        },
        true,
        None::<&str>,
    )?;
    let material = MenuItem::with_id(
        app,
        "window:material",
        if window_settings.material {
            "✓ Material"
        } else {
            "Material"
        },
        true,
        None::<&str>,
    )?;
    window_menu.append(&mode_compat)?;
    window_menu.append(&mode_enhanced)?;
    window_menu.append(&mode_extended)?;
    window_menu.append(&material)?;

    let profiles = Submenu::new(app, tr("Profile"), true)?;
    for name in list_profiles(home) {
        let label = if name == profile {
            format!("✓ {name}")
        } else {
            name.clone()
        };
        let item = MenuItem::with_id(app, format!("profile:{name}"), label, true, None::<&str>)?;
        profiles.append(&item)?;
    }

    let menu = Menu::with_items(
        app,
        &[
            &show,
            &hide,
            &profiles,
            &window_menu,
            &network_menu,
            &updates_menu,
            &new_profile,
            &browser,
            &terminal,
            &install_cli,
            &project_folder,
            &settings_item,
            &about,
            &devtools,
            &config_folder,
            &updates,
            &download,
            &safe_restart,
            &normal_restart,
            &rollback,
            &install,
            &diagnostics,
            &quit,
        ],
    )?;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or("missing default window icon")?;
    TrayIconBuilder::with_id("dshr")
        .icon(icon)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
            }
            "hide" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.hide();
                }
            }
            "browser" => {
                if let Some(state) = app.try_state::<DesktopState>() {
                    open_url(&window_url(&state.base_url, &state.token));
                }
            }
            "terminal" => {
                let home = home_dir();
                open_terminal(&home, &current_profile(&home));
            }
            "about" => {
                let home = home_dir();
                let profile = current_profile(&home);
                show_error(
                    tr("About dshr"),
                    &format!(
                        "dshr {}\nhome: {}\nprofile: {}\nplatform: {} {}",
                        env!("CARGO_PKG_VERSION"),
                        home.display(),
                        profile,
                        std::env::consts::OS,
                        std::env::consts::ARCH
                    ),
                );
            }
            "devtools" => {
                if let Some(window) = app.get_webview_window("main") {
                    window.open_devtools();
                }
            }
            "settings" => {
                if let Err(error) = show_settings(app) {
                    show_error("dshr settings", &error.to_string());
                }
            }
            "install-cli" => {
                let home = home_dir();
                match cli::install(&home, &current_profile(&home)) {
                    Ok(path) => notify("dshr CLI", &format!("Installed {}", path.display())),
                    Err(error) => notify("dshr CLI", &format!("Install failed: {error}")),
                }
            }
            "config-folder" => open_reveal(&home_dir()),
            "project-folder" => {
                if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    let home = home_dir();
                    if save_desktop_folder(&home, Some(&folder)).is_ok() {
                        stop_server(app);
                        app.restart();
                    }
                }
            }
            "safe-restart" => {
                let home = home_dir();
                let _ = std::fs::write(home.join("desktop-safe-mode"), "1\n");
                stop_server(app);
                app.restart();
            }
            "install-update" => {
                let home = home_dir();
                match install_with_status(&home) {
                    Ok(bundle) => {
                        notify(
                            "dshr update installing",
                            &format!("Replacing {} and restarting", bundle.display()),
                        );
                        stop_server(app);
                        app.exit(0);
                    }
                    Err(error) => notify("dshr update install failed", &error),
                }
            }
            "rollback" => {
                let home = home_dir();
                match load_last_good(&home) {
                    Some(profile) => {
                        let _ = std::fs::write(home.join("desktop-profile"), &profile);
                        stop_server(app);
                        app.restart();
                    }
                    None => notify("dshr", "No last-known-good profile yet"),
                }
            }
            "normal-restart" => {
                let home = home_dir();
                let _ = std::fs::remove_file(home.join("desktop-safe-mode"));
                stop_server(app);
                app.restart();
            }
            "new-profile" => {
                if let Some(name) = prompt_text("New profile", "Profile name", "") {
                    let home = home_dir();
                    match create_profile(&home, &name) {
                        Ok(name) => {
                            let _ = std::fs::write(home.join("desktop-profile"), &name);
                            stop_server(app);
                            app.restart();
                        }
                        Err(error) => show_error("New profile", &error),
                    }
                }
            }
            "channel:stable" => {
                let home = home_dir();
                if save_update_channel(&home, UpdateChannel::Stable).is_ok() {
                    stamp_update_status(&home, "idle", None, "Update channel: stable");
                    notify("dshr", "Update channel: stable");
                }
            }
            "channel:beta" => {
                let home = home_dir();
                if save_update_channel(&home, UpdateChannel::Beta).is_ok() {
                    stamp_update_status(&home, "idle", None, "Update channel: beta");
                    notify("dshr", "Update channel: beta");
                }
            }
            "updates" => {
                std::thread::spawn(|| match check_with_status(&home_dir()) {
                    Ok(Some(release)) => {
                        notify(
                            "dshr update available",
                            &format!("{} — opening the release page", release.version),
                        );
                        open_url(&release.url);
                    }
                    Ok(None) => notify("dshr", "You are running the latest version"),
                    Err(error) => notify("dshr update check failed", &error),
                });
            }
            "download-update" => {
                std::thread::spawn(|| {
                    let home = home_dir();
                    match check_with_status(&home) {
                        Ok(Some(release)) => match download_with_status(&home, &release) {
                            Ok(path) => {
                                notify(
                                    "dshr update downloaded",
                                    &format!("{} — quit and replace the app", path.display()),
                                );
                                open_reveal(&path);
                            }
                            Err(error) => notify("dshr update download failed", &error),
                        },
                        Ok(None) => notify("dshr", "You are running the latest version"),
                        Err(error) => notify("dshr update check failed", &error),
                    }
                });
            }
            "diagnostics" => {
                let _ = export_diagnostics();
            }
            "quit" => {
                stop_server(app);
                app.exit(0);
            }
            other if other.starts_with("network:") => {
                let home = home_dir();
                let mut settings = load_network_settings(&home);
                match other {
                    "network:local" => settings.bind = "127.0.0.1".to_owned(),
                    "network:lan" => {
                        show_error(
                            "LAN access",
                            "The server will bind 0.0.0.0. The bearer token is still required, but every host on the network can reach the UI.",
                        );
                        settings.bind = "0.0.0.0".to_owned();
                    }
                    "network:port" => {
                        match prompt_text(
                            "Local web port",
                            "Port (0 = random)",
                            &settings.port.to_string(),
                        ) {
                            Some(value) => match value.trim().parse::<u16>() {
                                Ok(port) => settings.port = port,
                                Err(error) => {
                                    show_error("Local web port", &format!("invalid port: {error}"));
                                    return;
                                }
                            },
                            None => return,
                        }
                    }
                    _ => return,
                }
                if save_network_settings(&home, &settings).is_ok() {
                    stop_server(app);
                    app.restart();
                }
            }
            other if other.starts_with("window:") => {
                let home = home_dir();
                let mut settings = load_window_settings(&home);
                match other {
                    "window:mode:compatibility" => settings.mode = "compatibility".to_owned(),
                    "window:mode:enhanced" => settings.mode = "enhanced".to_owned(),
                    "window:mode:extended" => settings.mode = "extended".to_owned(),
                    "window:material" => settings.material = !settings.material,
                    _ => return,
                }
                if save_window_settings(&home, &settings).is_ok() {
                    stop_server(app);
                    app.restart();
                }
            }
            other if other.starts_with("profile:") => {
                let name = other.trim_start_matches("profile:").to_owned();
                let home = home_dir();
                if let Err(error) = std::fs::write(home.join("desktop-profile"), &name) {
                    eprintln!("profile switch failed: {error}");
                    return;
                }
                stop_server(app);
                app.restart();
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}
