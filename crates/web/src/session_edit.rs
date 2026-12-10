//! Renaming and deleting sessions from the sidebar.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::UsageView;
use crate::ui::api::*;
use crate::ui::chat::ChatNode;
use crate::ui::net::*;

use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) struct EditCtx {
    pub(crate) current: RwSignal<Option<String>>,
    pub(crate) delete_target: RwSignal<Option<String>>,
    pub(crate) nodes: RwSignal<Vec<ChatNode>>,
    pub(crate) queue: RwSignal<Vec<crate::ui::events::QueuedTurn>>,
    pub(crate) rename_target: RwSignal<Option<(String, String)>>,
    pub(crate) rename_value: RwSignal<String>,
    pub(crate) sessions: RwSignal<Vec<SessionSummary>>,
    pub(crate) status: RwSignal<String>,
    pub(crate) token: RwSignal<String>,
    pub(crate) usage: RwSignal<UsageView>,
}

#[allow(unused_variables)]
pub(crate) fn perform_rename(ctx: EditCtx) {
    let EditCtx {
        current,
        delete_target,
        nodes,
        queue,
        rename_target,
        rename_value,
        sessions,
        status,
        token,
        usage,
    } = ctx;
    let Some((id, _)) = rename_target.get_untracked() else {
        return;
    };
    let title = rename_value.get_untracked().trim().to_owned();
    if title.is_empty() {
        return;
    }
    let token_value = token.get_untracked();
    rename_target.set(None);
    spawn_local(async move {
        match patch_json::<Value>(
            &format!("/v1/sessions/{id}"),
            &token_value,
            &serde_json::json!({ "title": title }),
        )
        .await
        {
            Ok(_) => {
                sessions.update(|list| {
                    if let Some(session) = list.iter_mut().find(|session| session.id == id) {
                        session.title = Some(title.clone());
                    }
                });
                status.set(format!("renamed: {title}"));
            }
            Err(error) => status.set(format!("rename error: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn rename_session(ctx: EditCtx, id: String, title_now: String) {
    let EditCtx {
        current,
        delete_target,
        nodes,
        queue,
        rename_target,
        rename_value,
        sessions,
        status,
        token,
        usage,
    } = ctx;
    rename_value.set(title_now);
    rename_target.set(Some((id, String::new())));
}

#[allow(unused_variables)]
pub(crate) fn perform_delete(ctx: EditCtx, id: String) {
    let EditCtx {
        current,
        delete_target,
        nodes,
        queue,
        rename_target,
        rename_value,
        sessions,
        status,
        token,
        usage,
    } = ctx;
    let token_value = token.get_untracked();
    spawn_local(async move {
        match delete_request(&format!("/v1/sessions/{id}"), &token_value).await {
            Ok(()) => {
                clear_draft(&id);
                if current.get_untracked().as_deref() == Some(id.as_str()) {
                    close_events();
                    current.set(None);
                    nodes.set(Vec::new());
                    queue.set(Vec::new());
                    usage.set(UsageView::default());
                }
                status.set("session deleted".into());
                sessions.update(|list| list.retain(|session| session.id != id));
            }
            Err(error) => status.set(format!("delete error: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn delete_session(ctx: EditCtx, id: String) {
    let EditCtx {
        current,
        delete_target,
        nodes,
        queue,
        rename_target,
        rename_value,
        sessions,
        status,
        token,
        usage,
    } = ctx;
    delete_target.set(Some(id));
}
