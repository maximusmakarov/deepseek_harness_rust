//! Shell state glue: the sidebar entry projection, the host-state broadcast to
//! plugin frames and the session permission save.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::*;
use crate::ui::net::*;
use crate::ui::slots::push_host_state_all;

use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) struct StateCtx {
    pub(crate) access: RwSignal<String>,
    pub(crate) current: RwSignal<Option<String>>,
    pub(crate) preset: RwSignal<String>,
    pub(crate) sessions: RwSignal<Vec<SessionSummary>>,
    pub(crate) theme: RwSignal<String>,
    pub(crate) token: RwSignal<String>,
    pub(crate) wide_layout: Memo<bool>,
}

#[allow(unused_variables)]
pub(crate) fn session_entries(ctx: StateCtx) -> Vec<(String, String)> {
    let StateCtx {
        access,
        current,
        preset,
        sessions,
        theme,
        token,
        wide_layout,
    } = ctx;
    sessions
        .get_untracked()
        .iter()
        .map(|session| (session.id.clone(), session.model.clone()))
        .collect::<Vec<_>>()
}

#[allow(unused_variables)]
pub(crate) fn broadcast(ctx: StateCtx) {
    let StateCtx {
        access,
        current,
        preset,
        sessions,
        theme,
        token,
        wide_layout,
    } = ctx;
    let entries = session_entries(ctx);
    let current_session = current.get_untracked();
    // `wide` follows the real sidebar geometry: a collapsed rail or a
    // dragged-narrow sidebar is not the reference "wide" layout.
    let wide = wide_layout.get_untracked();
    push_host_state_all(
        &theme.get_untracked(),
        current_session.as_deref(),
        &entries,
        wide,
    );
}

#[allow(unused_variables)]
pub(crate) fn save_permission(ctx: StateCtx) {
    let StateCtx {
        access,
        current,
        preset,
        sessions,
        theme,
        token,
        wide_layout,
    } = ctx;
    let Some(id) = current.get_untracked() else {
        return;
    };
    let value = token.get_untracked();
    let preset_value = preset.get_untracked();
    let access_value = access.get_untracked();
    spawn_local(async move {
        let _ = put_json::<Value>(
            &format!("/v1/sessions/{id}/permission"),
            &value,
            &serde_json::json!({
                "preset": preset_value,
                "access": access_value,
            }),
        )
        .await;
    });
}
