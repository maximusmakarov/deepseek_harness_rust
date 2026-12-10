//! Side panels of the shell: the file preview, the tool-call inspector and the
//! plugin slot panel, including their close/reset behaviour.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::*;
use crate::ui::chat::ChatNode;
use crate::ui::net::*;
use crate::ui::slots::encode;

use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) struct PanelsCtx {
    pub(crate) active_slot: RwSignal<Option<String>>,
    pub(crate) call_inspector: RwSignal<Option<Value>>,
    pub(crate) file_preview: RwSignal<Option<FilePreview>>,
    pub(crate) nodes: RwSignal<Vec<ChatNode>>,
    pub(crate) panel_error: RwSignal<String>,
    pub(crate) panel_plugin: RwSignal<Option<ClientHalfInfo>>,
    pub(crate) status: RwSignal<String>,
    pub(crate) token: RwSignal<String>,
    pub(crate) workspace: RwSignal<String>,
}

#[allow(unused_variables)]
pub(crate) fn open_file(ctx: PanelsCtx, path: String) {
    let PanelsCtx {
        active_slot,
        call_inspector,
        file_preview,
        nodes,
        panel_error,
        panel_plugin,
        status,
        token,
        workspace,
    } = ctx;
    if path.trim().is_empty() {
        status.set("openFile: empty path".into());
        return;
    }
    let token_value = token.get_untracked();
    let requested = path.clone();
    file_preview.set(Some(FilePreview {
        path: path.clone(),
        content: String::new(),
        error: String::new(),
        loading: true,
    }));
    spawn_local(async move {
        let route = format!("/v1/workspace/file?path={}", encode(&requested));
        match get_json::<Value>(&route, &token_value).await {
            Ok(value) => {
                let content = value["content"].as_str().unwrap_or_default().to_owned();
                let truncated = value["truncated"].as_bool().unwrap_or(false);
                file_preview.set(Some(FilePreview {
                    path: value["path"]
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or(requested.clone()),
                    content,
                    error: if truncated {
                        "truncated to the preview limit".to_owned()
                    } else {
                        String::new()
                    },
                    loading: false,
                }));
            }
            Err(error) => {
                file_preview.set(Some(FilePreview {
                    path: requested,
                    content: String::new(),
                    error,
                    loading: false,
                }));
            }
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn inspect_call(ctx: PanelsCtx, call_id: String) {
    let PanelsCtx {
        active_slot,
        call_inspector,
        file_preview,
        nodes,
        panel_error,
        panel_plugin,
        status,
        token,
        workspace,
    } = ctx;
    let found = nodes
        .get_untracked()
        .iter()
        .flat_map(|node| node.calls.iter())
        .find(|call| call.id == call_id)
        .map(|call| {
            serde_json::json!({
                "id": call.id,
                "name": call.name,
                "input": call.input,
                "ok": call.ok,
                "result": call.result,
            })
        });
    match found {
        Some(value) => call_inspector.set(Some(value)),
        None => status.set(format!("inspectCall: unknown call '{call_id}'")),
    }
}

#[allow(unused_variables)]
pub(crate) fn close_panel(ctx: PanelsCtx) {
    let PanelsCtx {
        active_slot,
        call_inspector,
        file_preview,
        nodes,
        panel_error,
        panel_plugin,
        status,
        token,
        workspace,
    } = ctx;
    panel_plugin.set(None);
    active_slot.set(None);
    panel_error.set(String::new());
}
