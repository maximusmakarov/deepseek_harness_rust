//! Small shell helpers that do not touch signals.
//!
//! Extracted from the shell root so `main.rs` keeps only composition and the
//! `App` view.

use std::collections::{BTreeMap, BTreeSet};

use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;

use crate::ui::api::{DirEntry, SessionSummary};

/// Invoke a Tauri command from the desktop webview. Returns false in a plain
/// browser (or when `withGlobalTauri` is unavailable), so the caller can show a
/// hint instead of silently failing.
pub(crate) fn tauri_invoke(command: &str) -> Option<js_sys::Promise> {
    let window = web_sys::window()?;
    let get =
        |object: &JsValue, key: &str| js_sys::Reflect::get(object, &JsValue::from_str(key)).ok();
    let tauri = get(&window.into(), "__TAURI__")?;
    if tauri.is_undefined() || tauri.is_null() {
        return None;
    }
    let core = get(&tauri, "core")?;
    let invoke = get(&core, "invoke")?;
    let function = invoke.dyn_into::<js_sys::Function>().ok()?;
    function
        .call1(&core, &JsValue::from_str(command))
        .ok()?
        .dyn_into::<js_sys::Promise>()
        .ok()
}

pub(crate) fn invoke_desktop(command: &str) -> bool {
    tauri_invoke(command).is_some()
}

pub(crate) fn flatten_dirs(
    path: &str,
    depth: usize,
    children: &BTreeMap<String, Vec<DirEntry>>,
    expanded: &BTreeSet<String>,
    out: &mut Vec<(usize, DirEntry)>,
) {
    let Some(entries) = children.get(path) else {
        return;
    };
    for entry in entries {
        out.push((depth, entry.clone()));
        if expanded.contains(&entry.path) {
            flatten_dirs(&entry.path, depth + 1, children, expanded, out);
        }
    }
}

/// Case-insensitive session filter over title, id and model.
pub(crate) fn session_matches(session: &SessionSummary, query: &str) -> bool {
    let title = session.title.clone().unwrap_or_default().to_lowercase();
    title.contains(query)
        || session.id.to_lowercase().contains(query)
        || session.model.to_lowercase().contains(query)
}
