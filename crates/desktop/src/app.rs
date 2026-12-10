//! Desktop application bootstrap: CLI flags, the Tauri builder, windows, the
//! tray and the server lifecycle wiring. `main` only calls `run`.

use crate::*;

pub(crate) fn run() {
    let args: Vec<String> = std::env::args().collect();
    let folder = match folder_argument(&args) {
        Ok(folder) => folder,
        Err(error) => {
            eprintln!("dshr-desktop: {error}");
            std::process::exit(1);
        }
    };
    if args.iter().any(|argument| argument == "--check") {
        match check_server(folder.as_deref()) {
            Ok(url) => println!("desktop check ok: {url}"),
            Err(error) => {
                eprintln!("desktop check failed: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args
        .iter()
        .any(|argument| argument == "--export-diagnostics")
    {
        match export_diagnostics() {
            Ok(path) => println!("{}", path.display()),
            Err(error) => {
                eprintln!("diagnostics failed: {error}");
                std::process::exit(1);
            }
        }
        return;
    }

    let home = home_dir();
    // The home must exist before the lock; first-run detection stays here so a
    // lock file cannot make an empty home look initialized.
    let first_run = ensure_home(&home);
    let _instance = match instance::InstanceLock::acquire_within(&home, Duration::from_secs(3)) {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => {
            match instance::forward_launch(&home, folder.as_deref()) {
                Ok(true) => println!(
                    "dshr desktop is already running for {}; opening {} there",
                    home.display(),
                    folder
                        .as_deref()
                        .map(|path| path.display().to_string())
                        .unwrap_or_default()
                ),
                _ => println!("dshr desktop is already running for {}", home.display()),
            }
            return;
        }
        Err(error) => {
            eprintln!("dshr-desktop: single-instance lock unavailable: {error}");
            None
        }
    };

    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            recovery_action,
            save_settings_form,
            update_state,
            save_update_channel_form,
            update_check,
            update_download,
            update_install,
            sign_in_deepseek,
            plugins_list,
            plugin_toggle,
            pick_project_folder,
            choose_project_folder,
            open_app_settings,
            cancel_sign_in
        ])
        .setup(move |app| {
            let home = home_dir();
            let profile = current_profile(&home);
            if let Err(error) = cli::write_shim(&home, &profile) {
                log_line(&home, &format!("cli launcher: {error}"));
            }
            let folder = folder.clone().or_else(|| load_desktop_folder(&home));
            let settings = load_server_settings(&home);
            let local_mode =
                settings.mode == "local" || std::env::args().any(|argument| argument == "--local");
            let (base_url, token, child) = if local_mode {
                // Self-contained first run: no credentials yet means the
                // Settings window opens (official-style), not a native dialog.
                let provider = match ensure_provider(&home) {
                    Ok(provider) => provider,
                    Err(error) => {
                        log_line(&home, &format!("{error}: opening settings"));
                        show_settings(app.handle())?;
                        return Ok(());
                    }
                };
                let (port, token, child) =
                    match start_server(&home, &profile, folder.as_deref(), provider.as_ref()) {
                        Ok(started) => started,
                        Err(error) => {
                            show_recovery_window(app.handle(), &error)?;
                            return Ok(());
                        }
                    };
                save_last_good(&home, &profile);
                (format!("http://127.0.0.1:{port}"), token, Some(child))
            } else {
                // Attach mode (default): no child server, no provider setup —
                // the remote server owns both.
                let settings = if settings
                    .url
                    .as_deref()
                    .is_some_and(|url| !url.trim().is_empty())
                {
                    settings
                } else {
                    log_line(
                        &home,
                        "attach mode without a server URL: opening server settings",
                    );
                    show_settings(app.handle())?;
                    return Ok(());
                };
                let url = settings.url.clone().unwrap_or_default();
                if let Err(error) = attach_health(&url) {
                    log_line(&home, &format!("attach failed: {error}"));
                    show_recovery_window(app.handle(), &error)?;
                    return Ok(());
                }
                log_line(&home, &format!("attach to {}", server_base(&url)));
                (server_base(&url), settings.token.unwrap_or_default(), None)
            };
            if first_run {
                notify("dshr", "First run: home initialized");
            }
            app.manage(DesktopState {
                server: Mutex::new(child),
                base_url: base_url.clone(),
                token: token.clone(),
            });

            #[allow(unused_mut)]
            let mut url = window_url(&base_url, &token);
            let window_settings = load_window_settings(&home);
            #[cfg(not(target_os = "macos"))]
            if window_settings.mode == "extended" {
                url.push_str("&frame=custom");
            }
            let mut builder =
                WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse()?))
                    .title("dshr")
                    .inner_size(1280.0, 860.0)
                    .min_inner_size(720.0, 480.0);
            #[cfg(not(target_os = "macos"))]
            if window_settings.mode == "extended" {
                builder = builder.decorations(false);
            }
            #[cfg(target_os = "macos")]
            {
                if window_settings.mode == "enhanced" {
                    builder = builder
                        .title_bar_style(tauri::TitleBarStyle::Overlay)
                        .hidden_title(true);
                } else if window_settings.mode == "extended" {
                    builder = builder
                        .title_bar_style(tauri::TitleBarStyle::Overlay)
                        .hidden_title(true)
                        .traffic_light_position(tauri::LogicalPosition::new(16.0, 18.0));
                }
                if window_settings.material {
                    builder = builder.transparent(true);
                }
            }
            let window = builder.build()?;
            let handle = app.handle().clone();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) =
                    event
                    && let Some(path) = paths.iter().find(|path| path.is_dir())
                {
                    let home = home_dir();
                    if save_desktop_folder(&home, Some(path)).is_ok() {
                        stop_server(&handle);
                        handle.restart();
                    }
                }
            });
            #[cfg(target_os = "macos")]
            if window_settings.material {
                use window_vibrancy::{NSVisualEffectMaterial, apply_vibrancy};
                if let Err(error) =
                    apply_vibrancy(&window, NSVisualEffectMaterial::Sidebar, None, Some(16.0))
                {
                    eprintln!("vibrancy: {error}");
                }
            }

            tray::build_tray(app, &home, &profile)?;
            let _ = window;
            let pending_home = home.clone();
            let pending_handle = app.handle().clone();
            std::thread::spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_millis(1500));
                    let Some(folder) = instance::take_pending_folder(&pending_home) else {
                        continue;
                    };
                    if save_desktop_folder(&pending_home, Some(&folder)).is_ok() {
                        stop_server(&pending_handle);
                        pending_handle.restart();
                    }
                }
            });
            let channel_home = home.clone();
            std::thread::spawn(move || {
                if let Ok(Some(release)) = check_for_updates(load_update_channel(&channel_home)) {
                    notify(
                        "dshr update available",
                        &format!("{} is available", release.version),
                    );
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|error| {
            eprintln!("dshr-desktop: cannot build the app: {error}");
            std::process::exit(1);
        })
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                stop_server(app);
            }
        });
}
