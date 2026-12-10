//! One user turn from the composer: create or adopt a session, queue the turn
//! while the agent is busy, otherwise dispatch it and let the SSE feed drive the
//! UI. Extracted from the shell root so `App` stays a composition.

use std::cell::RefCell;
use std::rc::Rc;

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::*;
use crate::ui::chat::ChatNode;
use crate::ui::events::*;
use crate::ui::net::*;

pub(crate) struct SendCtx {
    pub(crate) token: RwSignal<String>,
    pub(crate) prompt: RwSignal<String>,
    pub(crate) attachments: RwSignal<Vec<UiAttachment>>,
    pub(crate) preset: RwSignal<String>,
    pub(crate) access: RwSignal<String>,
    pub(crate) current: RwSignal<Option<String>>,
    pub(crate) creating_session: RwSignal<bool>,
    pub(crate) status: RwSignal<String>,
    pub(crate) next_cwd: RwSignal<Option<String>>,
    pub(crate) workspace: RwSignal<String>,
    pub(crate) recent_workspaces: RwSignal<Vec<String>>,
    pub(crate) nodes: RwSignal<Vec<ChatNode>>,
    pub(crate) streaming: RwSignal<bool>,
    pub(crate) busy: RwSignal<bool>,
    pub(crate) attachment_note: RwSignal<String>,
    pub(crate) queue: RwSignal<Vec<QueuedTurn>>,
    pub(crate) queue_next_id: RwSignal<u32>,
    pub(crate) queue_version: RwSignal<u32>,
    pub(crate) queue_synced: RwSignal<bool>,
    pub(crate) approval: RwSignal<Option<ApprovalInfo>>,
    pub(crate) question: RwSignal<Option<QuestionInfo>>,
    pub(crate) usage: RwSignal<UsageView>,
}

pub(crate) fn send<B, R, S>(
    ctx: SendCtx,
    broadcast_host_state: B,
    refresh_sessions: R,
    save_permission: S,
) where
    B: Fn() + 'static,
    R: Fn() + 'static,
    S: Fn() + 'static,
{
    let SendCtx {
        token,
        prompt,
        attachments,
        preset,
        access,
        current,
        creating_session,
        status,
        next_cwd,
        workspace,
        recent_workspaces,
        nodes,
        streaming,
        busy,
        attachment_note,
        queue,
        queue_next_id,
        queue_version,
        queue_synced,
        approval,
        question,
        usage,
    } = ctx;
    let value = prompt.get_untracked();
    let attachment_values = attachments.get_untracked();
    if value.trim().is_empty() && attachment_values.is_empty() {
        return;
    }
    let token_value = token.get_untracked();
    let preset_value = preset.get_untracked();
    let access_value = access.get_untracked();

    // The empty shell has no session yet (fresh app start / after a delete).
    // Type-and-send must work there too: create the session, adopt it, then
    // dispatch this message instead of dropping it with "no session".
    let Some(session) = current.get_untracked() else {
        if creating_session.get_untracked() {
            status.set("creating session…".into());
            return;
        }
        creating_session.set(true);
        status.set("creating session…".into());
        spawn_local(async move {
            let cwd = next_cwd
                .get_untracked()
                .or_else(|| Some(workspace.get_untracked()).filter(|path| !path.is_empty()));
            match post_json::<NewSessionResponse>(
                "/v1/sessions",
                &token_value,
                &serde_json::json!({ "cwd": cwd }),
            )
            .await
            {
                Ok(data) => {
                    next_cwd.set(None);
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
                    let pending = Rc::new(RefCell::new(Some((
                        TurnSubmission {
                            session: id.clone(),
                            token: token_value.clone(),
                            preset: preset_value,
                            access: access_value,
                            text: value,
                            attachments: attachment_values,
                        },
                        TurnSignals {
                            nodes,
                            busy,
                            streaming,
                            status,
                        },
                    ))));
                    let fire: Rc<dyn Fn()> = Rc::new(move || {
                        if let Some((submission, signals)) = pending.borrow_mut().take() {
                            dispatch_turn(submission, signals);
                        }
                    });
                    let callback = Rc::clone(&fire);
                    let connected = connect_events(
                        id,
                        token_value,
                        nodes,
                        streaming,
                        busy,
                        status,
                        approval,
                        question,
                        usage,
                        queue_version,
                        Some(Box::new(move || callback())),
                    );
                    refresh_sessions();
                    // The turn's first events must not race the SSE
                    // subscription: dispatch once the stream is open. If
                    // EventSource itself failed, fall back to sending now.
                    if !connected {
                        fire();
                    }
                }
                Err(error) => {
                    creating_session.set(false);
                    status.set(format!("error: {error}"));
                }
            }
        });
        return;
    };

    prompt.set(String::new());
    clear_draft(&session);
    attachments.set(Vec::new());
    attachment_note.set(String::new());
    // A running turn owns the session (the server answers 409 otherwise), so
    // the next message waits in the local queue and drains on `done`.
    if busy.get_untracked() {
        let id = queue_next_id.get_untracked();
        queue_next_id.set(id + 1);
        queue.update(|list| {
            list.push(QueuedTurn {
                id,
                text: value,
                preset: preset_value,
                access: access_value,
                attachments: attachment_values,
            });
        });
        return;
    }
    dispatch_turn(
        TurnSubmission {
            session,
            token: token_value,
            preset: preset_value,
            access: access_value,
            text: value,
            attachments: attachment_values,
        },
        TurnSignals {
            nodes,
            busy,
            streaming,
            status,
        },
    );
}
