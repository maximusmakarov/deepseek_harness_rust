//! Small shell actions shared by the header/tray/command palette: open the
//! settings window and toggle the theme.

use leptos::prelude::*;

#[derive(Clone, Copy)]
pub(crate) struct ActionsCtx {
    pub(crate) settings_open: RwSignal<bool>,
    pub(crate) settings_tab: RwSignal<String>,
    pub(crate) theme: RwSignal<String>,
}

#[allow(unused_variables)]
pub(crate) fn open_settings(
    ctx: ActionsCtx,
    load_search: impl Fn() + 'static,
    load_account: impl Fn() + 'static,
    load_ui_config: impl Fn() + 'static,
    load_desktop_update: impl Fn() + 'static,
) {
    let ActionsCtx {
        settings_open,
        settings_tab,
        theme,
    } = ctx;
    settings_open.set(true);
    settings_tab.set("connection".into());
    load_search();
    load_account();
    load_ui_config();
    load_desktop_update();
}

#[allow(unused_variables)]
pub(crate) fn toggle_theme(
    ctx: ActionsCtx,
    apply_theme: impl Fn(String) + 'static,
    broadcast_host_state: impl Fn() + 'static,
) {
    let ActionsCtx {
        settings_open,
        settings_tab,
        theme,
    } = ctx;
    let next = if theme.get_untracked() == "dark" {
        "light"
    } else {
        "dark"
    };
    theme.set(next.to_owned());
    apply_theme(next.to_owned());
    broadcast_host_state();
}
