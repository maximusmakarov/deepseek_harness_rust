//! Starting a new session from the composer: reset the per-turn signals, create
//! the journal entry and let the caller refresh the sidebar.
//!
//! Extracted from the shell root; the three side effects it triggers (host-state
//! broadcast, sidebar refresh and permission save) arrive as closures.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::*;
use crate::ui::events::*;
use crate::ui::net::*;

#[derive(Clone, Copy)]
pub(crate) struct NewCtx {
    pub(crate) approval: RwSignal<Option<ApprovalInfo>>,
    pub(crate) attachment_note: RwSignal<String>,
    pub(crate) attachments: RwSignal<Vec<UiAttachment>>,
    pub(crate) busy: RwSignal<bool>,
    pub(crate) creating_session: RwSignal<bool>,
    pub(crate) current: RwSignal<Option<String>>,
    pub(crate) next_cwd: RwSignal<Option<String>>,
    pub(crate) nodes: RwSignal<Vec<crate::ui::chat::ChatNode>>,
    pub(crate) prompt: RwSignal<String>,
    pub(crate) question: RwSignal<Option<QuestionInfo>>,
    pub(crate) queue: RwSignal<Vec<QueuedTurn>>,
    pub(crate) queue_synced: RwSignal<bool>,
    pub(crate) queue_version: RwSignal<u32>,
    pub(crate) recent_workspaces: RwSignal<Vec<String>>,
    pub(crate) status: RwSignal<String>,
    pub(crate) streaming: RwSignal<bool>,
    pub(crate) token: RwSignal<String>,
    pub(crate) usage: RwSignal<UsageView>,
    pub(crate) workspace: RwSignal<String>,
}

pub(crate) fn new(
    ctx: NewCtx,
    broadcast_host_state: impl Fn() + 'static,
    refresh_sessions: impl Fn() + 'static,
    save_permission: impl Fn() + 'static,
) {
    let NewCtx {
        approval,
        attachment_note,
        attachments,
        busy,
        creating_session,
        current,
        next_cwd,
        nodes,
        prompt,
        question,
        queue,
        queue_synced,
        queue_version,
        recent_workspaces,
        status,
        streaming,
        token,
        usage,
        workspace,
    } = ctx;
    if creating_session.get_untracked() {
        return;
    }
    creating_session.set(true);
    let value = token.get_untracked();
    let cwd = next_cwd
        .get_untracked()
        .or_else(|| Some(workspace.get_untracked()).filter(|path| !path.is_empty()));
    next_cwd.set(None);
    let status = status;
    spawn_local(async move {
        match post_json::<NewSessionResponse>(
            "/v1/sessions",
            &value,
            &serde_json::json!({ "cwd": cwd }),
        )
        .await
        {
            Ok(data) => {
                let id = data.session.id.clone();
                if !data.session.cwd.is_empty() {
                    let cwd = data.session.cwd.clone();
                    workspace.set(cwd.clone());
                    recent_workspaces.update(|paths| {
                        if !paths.contains(&cwd) {
                            paths.push(cwd.clone());
                            if paths.len() > 8 {
                                paths.remove(0);
                            }
                        }
                    });
                }
                status.set(format!("session {id}"));
                // Select the new session immediately: `send` refuses to run
                // without an active session, and the sidebar entry only
                // appears after a refresh.
                nodes.set(Vec::new());
                streaming.set(false);
                busy.set(false);
                prompt.set(String::new());
                attachments.set(Vec::new());
                attachment_note.set(String::new());
                queue_synced.set(false);
                queue.set(Vec::new());
                queue_synced.set(true);
                approval.set(None);
                usage.set(UsageView::default());
                current.set(Some(id.clone()));
                creating_session.set(false);
                broadcast_host_state();
                save_permission();
                connect_events(
                    id,
                    value.clone(),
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
                refresh_sessions();
            }
            Err(error) => {
                creating_session.set(false);
                status.set(format!("error: {error}"));
            }
        }
    });
}
