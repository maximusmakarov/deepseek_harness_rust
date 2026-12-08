//! Applies a `/v1/health` reply to the shell signals.
//!
//! Startup, the Account section and the session refresh all go through here so
//! the permission clamping and the Account projection cannot drift apart.

use leptos::prelude::*;

use crate::ui::api::{AccountInfo, HealthResponse};
use crate::ui::modes::{PRESET_OPTIONS, access_available};

/// Signals every health handshake refreshes.
///
/// Startup, the Account section and the session refresh all carry the same set;
/// one value built next to the signals keeps those call sites from repeating
/// nine positional arguments (and from silently swapping two of them).
#[derive(Clone, Copy)]
pub(crate) struct HealthSignals {
    pub(crate) version: RwSignal<String>,
    pub(crate) lang: RwSignal<dshr_i18n::Lang>,
    pub(crate) account: RwSignal<AccountInfo>,
    pub(crate) server_access: RwSignal<String>,
    pub(crate) access: RwSignal<String>,
    pub(crate) default_preset: RwSignal<String>,
    pub(crate) preset: RwSignal<String>,
    pub(crate) current: RwSignal<Option<String>>,
    pub(crate) enter_to_send: RwSignal<bool>,
}

/// Applies one health reply to the shell signals. Both the startup handshake
/// and the manual refresh go through here so the permission clamping and the
/// Account projection cannot drift apart.
pub(crate) fn apply_health(health: HealthResponse, ui: HealthSignals) {
    let HealthSignals {
        version,
        lang,
        account,
        server_access,
        access,
        default_preset,
        preset,
        current,
        enter_to_send,
    } = ui;
    version.set(health.version.clone());
    if let Some(code) = &health.language {
        lang.set(dshr_i18n::Lang::parse(code));
    }
    let preset_default = health
        .default_preset
        .clone()
        .filter(|value| PRESET_OPTIONS.iter().any(|option| option.key == value))
        .unwrap_or_else(|| "coding".to_owned());
    default_preset.set(preset_default.clone());
    enter_to_send.set(health.enter_to_send);
    // The default is the *new-session* preset: an already open session keeps
    // the mode the user picked (and persisted) for it.
    if current.get_untracked().is_none() {
        preset.set(preset_default);
    }
    account.set(AccountInfo {
        version: health.version,
        home: health.home,
        workspace: health.workspace,
        profile: health.profile,
        license: health.license,
        desktop: health.desktop,
        credential_onboarding: health.credential_onboarding,
        permission_mode: health.permission_mode.clone().unwrap_or_default(),
    });
    if let Some(mode) = health.permission_mode {
        server_access.set(mode.clone());
        if !access_available(&mode, &access.get_untracked()) {
            let fallback = if mode == "read_only" {
                "read_only"
            } else {
                "workspace_write"
            };
            access.set(fallback.to_owned());
        }
    }
}

