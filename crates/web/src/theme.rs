//! Theme switching: persist the choice, patch the DOM classes and bump the
//! plugin frames so their styles follow.

use leptos::prelude::*;

use crate::ui::chat::ChatNode;
use crate::ui::slots::*;

use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(crate) struct ThemeCtx {
    pub(crate) anchors: RwSignal<BTreeMap<String, Vec<SlotAnchor>>>,
    pub(crate) chains: RwSignal<BTreeMap<String, ChainInstance>>,
    pub(crate) frame_versions: RwSignal<BTreeMap<String, u32>>,
    pub(crate) nested: RwSignal<BTreeMap<String, (String, String)>>,
    pub(crate) nodes: RwSignal<Vec<ChatNode>>,
    pub(crate) renderer_errors: RwSignal<BTreeMap<String, String>>,
    pub(crate) slots: RwSignal<Vec<ClientSlot>>,
    pub(crate) status: RwSignal<String>,
    pub(crate) theme: RwSignal<String>,
    pub(crate) token: RwSignal<String>,
}

#[allow(unused_variables)]
pub(crate) fn apply_theme(ctx: ThemeCtx, value: String) {
    let ThemeCtx {
        anchors,
        chains,
        frame_versions,
        nested,
        nodes,
        renderer_errors,
        slots,
        status,
        theme,
        token,
    } = ctx;
    let document = web_sys::window().and_then(|window| window.document());
    if let Some(root) = document
        .as_ref()
        .and_then(|document| document.document_element())
    {
        // `data-theme` stays for the legacy CSS and plugin frames; the
        // official token sheet keys its dark palette off the body marker.
        let _ = root.set_attribute("data-theme", &value);
    }
    if let Some(body) = document.as_ref().and_then(|document| document.body()) {
        if value == "dark" {
            let _ = body.set_attribute("data-ds-dark-theme", "");
        } else {
            let _ = body.remove_attribute("data-ds-dark-theme");
        }
    }
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.set_item("dshr-theme", &value);
    }
    // Every mounted frame follows the shell theme without a reload.
    push_theme_all(&value);
}
