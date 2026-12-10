//! Command palette: routes a selected command id to the matching shell action.

use leptos::prelude::*;

#[derive(Clone, Copy)]
pub(crate) struct PaletteCtx {
    pub(crate) current: RwSignal<Option<String>>,
    pub(crate) palette_open: RwSignal<bool>,
    pub(crate) plugins_open: RwSignal<bool>,
    pub(crate) settings_open: RwSignal<bool>,
    pub(crate) settings_tab: RwSignal<String>,
    pub(crate) theme: RwSignal<String>,
    pub(crate) token: RwSignal<String>,
}

#[allow(unused_variables)]
pub(crate) fn run(
    ctx: PaletteCtx,
    new_session: impl Fn() + 'static,
    load_search: impl Fn() + 'static,
    load_account: impl Fn() + 'static,
    load_ui_config: impl Fn() + 'static,
    load_desktop_update: impl Fn() + 'static,
    apply_theme: impl Fn(String) + 'static,
    broadcast_host_state: impl Fn() + 'static,
    toggle_sidebar: impl Fn() + 'static,
    open_session: impl Fn(String) + 'static,
    id: String,
) {
    let PaletteCtx {
        current,
        palette_open,
        plugins_open,
        settings_open,
        settings_tab,
        theme,
        token,
    } = ctx;
    palette_open.set(false);
    match id.as_str() {
        "new" => new_session(),
        "settings" => {
            settings_open.set(true);
            settings_tab.set("connection".into());
            load_search();
            load_account();
            load_ui_config();
            load_desktop_update();
        }
        "plugins" => plugins_open.set(true),
        "theme" => {
            let next = if theme.get_untracked() == "dark" {
                "light"
            } else {
                "dark"
            };
            theme.set(next.to_owned());
            apply_theme(next.to_owned());
            broadcast_host_state();
        }
        "sidebar" => toggle_sidebar(),
        "export" => {
            if let Some(id) = current.get_untracked()
                && let Some(window) = web_sys::window()
            {
                let url = format!("/v1/sessions/{id}/export?token={}", token.get_untracked());
                let _ = window.open_with_url(&url);
            }
        }
        other if other.starts_with("session:") => {
            open_session(other["session:".len()..].to_owned());
        }
        _ => {}
    }
}
