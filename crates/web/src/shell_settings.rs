//! Shell settings handlers: UI config, desktop update channel, enter-to-send,
//! default preset, language, onboarding, account/server info and search keys.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::*;
use crate::ui::health::{HealthSignals, apply_health};
use crate::ui::modes::PRESET_OPTIONS;
use crate::ui::net::*;

use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) struct SettingsCtx {
    pub(crate) account: RwSignal<AccountInfo>,
    pub(crate) answer: RwSignal<String>,
    pub(crate) current: RwSignal<Option<String>>,
    pub(crate) default_preset: RwSignal<String>,
    pub(crate) desktop_update: RwSignal<DesktopUpdateResponse>,
    pub(crate) enter_to_send: RwSignal<bool>,
    pub(crate) lang: RwSignal<dshr_i18n::Lang>,
    pub(crate) preset: RwSignal<String>,
    pub(crate) settings_brave: RwSignal<String>,
    pub(crate) settings_language: RwSignal<String>,
    pub(crate) settings_open: RwSignal<bool>,
    pub(crate) settings_search: RwSignal<String>,
    pub(crate) settings_server: RwSignal<String>,
    pub(crate) settings_ui_status: RwSignal<String>,
    pub(crate) status: RwSignal<String>,
    pub(crate) token: RwSignal<String>,
    pub(crate) health_signals: HealthSignals,
}

#[allow(unused_variables)]
pub(crate) fn load_ui_config(ctx: SettingsCtx) {
    let SettingsCtx {
        account,
        answer,
        current,
        default_preset,
        desktop_update,
        enter_to_send,
        lang,
        preset,
        settings_brave,
        settings_language,
        settings_open,
        settings_search,
        settings_server,
        settings_ui_status,
        status,
        token,
        health_signals,
    } = ctx;
    let value = token.get_untracked();
    spawn_local(async move {
        match get_json::<UiConfigResponse>("/v1/config/ui", &value).await {
            Ok(config) => {
                if !config.language.is_empty() {
                    lang.set(dshr_i18n::Lang::parse(&config.language));
                    settings_language.set(config.language.clone());
                }
                if PRESET_OPTIONS
                    .iter()
                    .any(|option| option.key == config.default_preset)
                {
                    default_preset.set(config.default_preset.clone());
                }
                enter_to_send.set(config.enter_to_send);
                settings_ui_status.set(format!(
                    "language: {} · default: {}",
                    config.language, config.default_preset
                ));
            }
            Err(error) => settings_ui_status.set(format!("error: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn load_desktop_update(ctx: SettingsCtx) {
    let SettingsCtx {
        account,
        answer,
        current,
        default_preset,
        desktop_update,
        enter_to_send,
        lang,
        preset,
        settings_brave,
        settings_language,
        settings_open,
        settings_search,
        settings_server,
        settings_ui_status,
        status,
        token,
        health_signals,
    } = ctx;
    let value = token.get_untracked();
    spawn_local(async move {
        if let Ok(state) = get_json::<DesktopUpdateResponse>("/v1/desktop/update", &value).await {
            desktop_update.set(state);
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn save_enter_to_send(ctx: SettingsCtx, enabled: bool) {
    let SettingsCtx {
        account,
        answer,
        current,
        default_preset,
        desktop_update,
        enter_to_send,
        lang,
        preset,
        settings_brave,
        settings_language,
        settings_open,
        settings_search,
        settings_server,
        settings_ui_status,
        status,
        token,
        health_signals,
    } = ctx;
    let token_value = token.get_untracked();
    let status = settings_ui_status;
    spawn_local(async move {
        let body = serde_json::json!({"enter_to_send": enabled});
        match post_json::<Value>("/v1/config/ui", &token_value, &body).await {
            Ok(_) => {
                enter_to_send.set(enabled);
                status.set(format!(
                    "Enter {}",
                    if enabled {
                        "sends"
                    } else {
                        "inserts a newline"
                    }
                ));
            }
            Err(error) => status.set(format!("error: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn save_default_preset(ctx: SettingsCtx, value: String) {
    let SettingsCtx {
        account,
        answer,
        current,
        default_preset,
        desktop_update,
        enter_to_send,
        lang,
        preset,
        settings_brave,
        settings_language,
        settings_open,
        settings_search,
        settings_server,
        settings_ui_status,
        status,
        token,
        health_signals,
    } = ctx;
    let token_value = token.get_untracked();
    let status = settings_ui_status;
    spawn_local(async move {
        let body = serde_json::json!({"default_preset": value.clone()});
        match post_json::<Value>("/v1/config/ui", &token_value, &body).await {
            Ok(_) => {
                default_preset.set(value.clone());
                // No session is open: the composer is about to start one,
                // so it should show the mode it will actually use.
                if current.get_untracked().is_none() {
                    preset.set(value.clone());
                }
                status.set(format!("default preset: {value}"));
            }
            Err(error) => status.set(format!("error: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn save_language(ctx: SettingsCtx, language: String) {
    let SettingsCtx {
        account,
        answer,
        current,
        default_preset,
        desktop_update,
        enter_to_send,
        lang,
        preset,
        settings_brave,
        settings_language,
        settings_open,
        settings_search,
        settings_server,
        settings_ui_status,
        status,
        token,
        health_signals,
    } = ctx;
    let value = token.get_untracked();
    let status = settings_ui_status;
    spawn_local(async move {
        let body = serde_json::json!({"language": language.clone()});
        match post_json::<Value>("/v1/config/ui", &value, &body).await {
            Ok(_) => {
                lang.set(dshr_i18n::Lang::parse(&language));
                settings_language.set(language.clone());
                status.set(format!("language saved: {language}"));
            }
            Err(error) => status.set(format!("error: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn save_credential_onboarding(ctx: SettingsCtx, enabled: bool) {
    let SettingsCtx {
        account,
        answer,
        current,
        default_preset,
        desktop_update,
        enter_to_send,
        lang,
        preset,
        settings_brave,
        settings_language,
        settings_open,
        settings_search,
        settings_server,
        settings_ui_status,
        status,
        token,
        health_signals,
    } = ctx;
    let value = token.get_untracked();
    let status = settings_ui_status;
    spawn_local(async move {
        match post_json::<Value>(
            "/v1/config/ui",
            &value,
            &serde_json::json!({"credential_onboarding": enabled}),
        )
        .await
        {
            Ok(_) => {
                account.update(|info| info.credential_onboarding = enabled);
                status.set(format!(
                    "credential onboarding: {}",
                    if enabled { "on" } else { "off" }
                ));
            }
            Err(error) => status.set(format!("error: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn load_account(ctx: SettingsCtx) {
    let SettingsCtx {
        account,
        answer,
        current,
        default_preset,
        desktop_update,
        enter_to_send,
        lang,
        preset,
        settings_brave,
        settings_language,
        settings_open,
        settings_search,
        settings_server,
        settings_ui_status,
        status,
        token,
        health_signals,
    } = ctx;
    let value = token.get_untracked();
    spawn_local(async move {
        if let Ok(health) = get_json::<HealthResponse>("/v1/health", &value).await {
            apply_health(health, health_signals);
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn load_server(ctx: SettingsCtx) {
    let SettingsCtx {
        account,
        answer,
        current,
        default_preset,
        desktop_update,
        enter_to_send,
        lang,
        preset,
        settings_brave,
        settings_language,
        settings_open,
        settings_search,
        settings_server,
        settings_ui_status,
        status,
        token,
        health_signals,
    } = ctx;
    let value = token.get_untracked();
    spawn_local(async move {
        let origin = web_sys::window()
            .and_then(|window| window.location().origin().ok())
            .unwrap_or_default();
        let health = match get_json::<Value>("/v1/health", &value).await {
            Ok(answer) => answer
                .get("status")
                .and_then(|status| status.as_str())
                .unwrap_or("ok")
                .to_owned(),
            Err(error) => format!("error: {error}"),
        };
        let model = match get_json::<ModelConfigResponse>("/v1/config/model", &value).await {
            Ok(config) => {
                let effort = config
                    .reasoning_effort
                    .map(|level| format!(" · reasoning {level}"))
                    .unwrap_or_default();
                format!("{} · {}{effort}", config.active_provider, config.model)
            }
            Err(_) => "unknown".to_owned(),
        };
        settings_server.set(format!(
            "{origin} · health: {health} · active: {model}\nРежим (встроенный сервер / attach) и URL задаются в Settings десктопа."
        ));
    });
}

#[allow(unused_variables)]
pub(crate) fn save_search(ctx: SettingsCtx) {
    let SettingsCtx {
        account,
        answer,
        current,
        default_preset,
        desktop_update,
        enter_to_send,
        lang,
        preset,
        settings_brave,
        settings_language,
        settings_open,
        settings_search,
        settings_server,
        settings_ui_status,
        status,
        token,
        health_signals,
    } = ctx;
    let value = token.get_untracked();
    let body = serde_json::json!({
        "api_key": settings_brave.get_untracked(),
    });
    spawn_local(async move {
        match post_json::<Value>("/v1/config/search", &value, &body).await {
            Ok(_) => {
                settings_search.set("saved".into());
                settings_brave.set(String::new());
            }
            Err(error) => settings_search.set(format!("error: {error}")),
        }
    });
}
