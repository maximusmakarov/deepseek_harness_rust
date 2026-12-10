//! Session sidebar: workspace switcher, session list and the resize handle.
//! Extracted from the App view; state and actions arrive as props.

use leptos::prelude::*;

use crate::ui::api::*;
use crate::ui::sidebar::{session_list, sidebar_head, sidebar_tail};
use crate::ui::slots::SlotRegion;

#[component]
pub(crate) fn Sidebar(
    current: RwSignal<Option<String>>,
    plugins_open: RwSignal<bool>,
    recent_workspaces: RwSignal<Vec<String>>,
    resize_start_width: RwSignal<i32>,
    resize_start_x: RwSignal<i32>,
    resizing_sidebar: RwSignal<bool>,
    session_query: RwSignal<String>,
    sessions: RwSignal<Vec<SessionSummary>>,
    sidebar_width: RwSignal<i32>,
    status: RwSignal<String>,
    token: RwSignal<String>,
    version: RwSignal<String>,
    visible_sessions: Memo<Vec<SessionSummary>>,
    wide_layout: Memo<bool>,
    workspace: RwSignal<String>,
    choose_workspace: Callback<()>,
    delete_session: Callback<String>,
    new_session: Callback<()>,
    open_session: Callback<String>,
    open_settings: Callback<()>,
    rename_session: Callback<(String, String)>,
    select_workspace: Callback<String>,
    toggle_sidebar: Callback<()>,
    toggle_theme: Callback<()>,
) -> impl IntoView {
    let choose_workspace = move || choose_workspace.run(());
    let delete_session = move |id: String| delete_session.run(id);
    let new_session = move || new_session.run(());
    let open_session = move |id: String| open_session.run(id);
    let open_settings = move || open_settings.run(());
    let rename_session = move |id: String, title: String| rename_session.run((id, title));
    let select_workspace = move |path: String| select_workspace.run(path);
    let toggle_sidebar = move || toggle_sidebar.run(());
    let toggle_theme = move || toggle_theme.run(());

    view! {
            <aside class="app-sidebar">
                {sidebar_head(
                    session_query,
                    toggle_sidebar,
                    open_settings,
                    toggle_theme,
                    new_session,
                )}
                <div id="sessions" class="sidebar-sessions">
                <SlotRegion region="sidebar.top" />
                {move || {
                    (visible_sessions.get().is_empty() && !sessions.get().is_empty()).then(|| view! {
                        <p class="sidebar-empty">"No matching sessions"</p>
                    })
                }}
                {session_list(
                    visible_sessions,
                    sessions,
                    current,
                    wide_layout,
                    open_session,
                    rename_session,
                    delete_session,
                )}
                </div>
                {sidebar_tail(
                    current,
                    token,
                    status,
                    version,
                    sidebar_width,
                    resize_start_x,
                    resize_start_width,
                    resizing_sidebar,
                    workspace,
                    recent_workspaces,
                    choose_workspace,
                    select_workspace,
                    move || plugins_open.set(true),
                )}
            </aside>
    }
}
