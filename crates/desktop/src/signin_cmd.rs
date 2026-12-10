//! Browser sign-in commands: the OAuth flow against the public DeepSeek
//! platform, the project-folder pickers and the cancel flag.

use tauri::AppHandle;

use crate::*;

pub(crate) static SIGN_IN_CANCEL: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub(crate) fn sign_in_cancelled() -> bool {
    SIGN_IN_CANCEL.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn open_browser(url: &str, _redirect: &str, _state: &str) -> Result<(), String> {
    open_url(url);
    Ok(())
}

/// Stops a pending browser sign-in; the waiting loop polls the flag.
#[tauri::command]
pub(crate) async fn pick_folder() -> Result<Option<String>, String> {
    Ok(rfd::AsyncFileDialog::new()
        .set_title("Choose project folder")
        .pick_folder()
        .await
        .map(|handle| handle.path().display().to_string()))
}

#[tauri::command]
pub(crate) async fn choose_folder(app: AppHandle) -> Result<(), String> {
    let Some(handle) = rfd::AsyncFileDialog::new()
        .set_title("Choose project folder")
        .pick_folder()
        .await
    else {
        return Ok(());
    };
    let home = home_dir();
    save_desktop_folder(&home, Some(handle.path()))?;
    stop_server(&app);
    app.restart();
    #[allow(unreachable_code)]
    Ok(())
}

#[tauri::command]
pub(crate) fn cancel() -> Result<(), String> {
    SIGN_IN_CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

/// Browser sign-in against the public DeepSeek platform OAuth endpoints; the
/// grant is stored as `DSH_DEEPSEEK_TOKEN` in `desktop.env`.
pub(crate) fn start(app: AppHandle) -> String {
    SIGN_IN_CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
    std::thread::spawn(move || match signin::platform_origin() {
        Ok(origin) => match signin::sign_in_with(
            &origin,
            signin::login_timeout(),
            &sign_in_cancelled,
            open_browser,
        ) {
            Ok(signed) => {
                let home = home_dir();
                let mut settings = load_provider_settings(&home).unwrap_or_default();
                settings.provider = Some("deepseek-account".to_owned());
                if settings.model.is_none() {
                    settings.model = Some("deepseek-flash".to_owned());
                }
                settings.env.retain(|key, _| !key.starts_with("OPENAI_"));
                settings
                    .env
                    .insert("DSH_DEEPSEEK_TOKEN".to_owned(), signed.token.clone());
                match save_provider_settings(&home, &settings) {
                    Ok(()) => log_line(
                        &home,
                        &format!(
                            "signed in as {}",
                            signed.user.as_deref().unwrap_or("(unknown)")
                        ),
                    ),
                    Err(error) => log_line(&home, &format!("sign-in save failed: {error}")),
                }
                app.restart();
            }
            Err(error) => log_line(&home_dir(), &format!("sign-in failed: {error}")),
        },
        Err(error) => {
            log_line(&home_dir(), &format!("sign-in: {error}"));
            notify("dshr sign-in", &format!("failed: {error}"));
        }
    });
    "waiting for the browser".to_owned()
}
