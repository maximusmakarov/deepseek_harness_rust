//! Opening a session from the sidebar: adopt it, reset per-turn state, load the
//! journal and subscribe to its live feed.
//!
//! Extracted from the shell root; the host-state broadcast arrives as a closure.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::*;
use crate::ui::chat::build_chat_nodes;
use crate::ui::events::*;
use crate::ui::net::*;
use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) struct OpenCtx {
    pub(crate) access: RwSignal<String>,
    pub(crate) approval: RwSignal<Option<ApprovalInfo>>,
    pub(crate) attachment_note: RwSignal<String>,
    pub(crate) attachments: RwSignal<Vec<UiAttachment>>,
    pub(crate) busy: RwSignal<bool>,
    pub(crate) current: RwSignal<Option<String>>,
    pub(crate) nodes: RwSignal<Vec<crate::ui::chat::ChatNode>>,
    pub(crate) preset: RwSignal<String>,
    pub(crate) prompt: RwSignal<String>,
    pub(crate) question: RwSignal<Option<QuestionInfo>>,
    pub(crate) queue: RwSignal<Vec<QueuedTurn>>,
    pub(crate) queue_next_id: RwSignal<u32>,
    pub(crate) queue_synced: RwSignal<bool>,
    pub(crate) queue_version: RwSignal<u32>,
    pub(crate) recent_workspaces: RwSignal<Vec<String>>,
    pub(crate) status: RwSignal<String>,
    pub(crate) streaming: RwSignal<bool>,
    pub(crate) token: RwSignal<String>,
    pub(crate) usage: RwSignal<UsageView>,
    pub(crate) workspace: RwSignal<String>,
}

pub(crate) fn open(ctx: OpenCtx, broadcast_host_state: impl Fn() + 'static, id: String) {
    let OpenCtx {
        access,
        approval,
        attachment_note,
        attachments,
        busy,
        current,
        nodes,
        preset,
        prompt,
        question,
        queue,
        queue_next_id,
        queue_synced,
        queue_version,
        recent_workspaces,
        status,
        streaming,
        token,
        usage,
        workspace,
    } = ctx;
    let value = token.get_untracked();
    // Do not persist the empty list over the previous session's queue
    // while the session switch is in flight.
    queue_synced.set(false);
    current.set(Some(id.clone()));
    busy.set(false);
    queue.set(Vec::new());
    // Attachments and the draft are per session too; the draft survives a
    // switch/reload in localStorage, attachments do not (they are bytes).
    attachments.set(Vec::new());
    attachment_note.set(String::new());
    prompt.set(load_draft(&id));
    nodes.set(Vec::new());
    streaming.set(false);
    approval.set(None);
    usage.set(UsageView::default());
    let id_for_load = id.clone();
    let value_for_load = value.clone();
    let status = status;
    let permission_id = id.clone();
    let permission_token = value.clone();
    spawn_local(async move {
        if let Ok(data) = get_json::<PermissionResponse>(
            &format!("/v1/sessions/{permission_id}/permission"),
            &permission_token,
        )
        .await
        {
            if let Some(value) = data.preset {
                preset.set(value);
            }
            if let Some(value) = data.access {
                access.set(value);
            }
        }
    });
    spawn_local(async move {
        match get_json::<SessionResponse>(&format!("/v1/sessions/{id_for_load}"), &value_for_load)
            .await
        {
            Ok(data) => {
                if let Some(header) = data.session
                    && !header.cwd.is_empty()
                {
                    let cwd = header.cwd;
                    workspace.set(cwd.clone());
                    recent_workspaces.update(|paths| {
                        if !paths.contains(&cwd) {
                            paths.push(cwd);
                        }
                    });
                }
                nodes.set(build_chat_nodes(&data.messages));
                usage.set(data.usage);
                status.set(id_for_load.clone());
            }
            Err(error) => status.set(format!("error: {error}")),
        }
    });
    // Restore the persisted follow-up queue for this session; local turns
    // queued before the read completes are kept after it.
    let queue_id = id.clone();
    let queue_token = value.clone();
    spawn_local(async move {
        let restored: Vec<QueuedTurn> = get_json::<SessionQueueResponse>(
            &format!("/v1/sessions/{queue_id}/queue"),
            &queue_token,
        )
        .await
        .ok()
        .map(|data| {
            data.turns
                .iter()
                .enumerate()
                .filter_map(|(index, value)| queued_turn_from_value(value, index as u32 + 1))
                .collect()
        })
        .unwrap_or_default();
        // A slower GET for the previous session must not write its queue
        // into the newly selected one.
        if current.get_untracked().as_deref() != Some(queue_id.as_str()) {
            return;
        }
        let had_restored = !restored.is_empty();
        queue.update(|list| {
            let mut merged = restored;
            merged.append(list);
            for (index, item) in merged.iter_mut().enumerate() {
                item.id = index as u32 + 1;
            }
            *list = merged;
        });
        queue_next_id.set(queue.get_untracked().len() as u32 + 1);
        queue_synced.set(true);
        if had_restored {
            // An idle server starts the restored turn even without a
            // local send; a busy one ignores the request.
            let _ = post_json::<Value>(
                &format!("/v1/sessions/{queue_id}/queue/drain"),
                &queue_token,
                &serde_json::json!({}),
            )
            .await;
        }
    });
    connect_events(
        id,
        value,
        nodes,
        streaming,
        busy,
        status,
        approval,
        question,
        usage,
        queue_version,
        None,
    );
    broadcast_host_state();
}
