//! Approval/question flow of a running turn: cancel, answer and resolve.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::*;
use crate::ui::net::*;

use serde_json::Value;

#[derive(Clone, Copy)]
pub(crate) struct FlowCtx {
    pub(crate) answer: RwSignal<String>,
    pub(crate) approval: RwSignal<Option<ApprovalInfo>>,
    pub(crate) current: RwSignal<Option<String>>,
    pub(crate) question: RwSignal<Option<QuestionInfo>>,
    pub(crate) sessions: RwSignal<Vec<SessionSummary>>,
    pub(crate) streaming: RwSignal<bool>,
    pub(crate) token: RwSignal<String>,
}

#[allow(unused_variables)]
pub(crate) fn cancel(ctx: FlowCtx) {
    let FlowCtx {
        answer,
        approval,
        current,
        question,
        sessions,
        streaming,
        token,
    } = ctx;
    let Some(session) = current.get_untracked() else {
        return;
    };
    let value = token.get_untracked();
    spawn_local(async move {
        let _ = post_json::<Value>(
            &format!("/v1/sessions/{session}/cancel"),
            &value,
            &serde_json::json!({}),
        )
        .await;
    });
}

#[allow(unused_variables)]
pub(crate) fn answer_question(ctx: FlowCtx, value_for_answer: String) {
    let FlowCtx {
        answer,
        approval,
        current,
        question,
        sessions,
        streaming,
        token,
    } = ctx;
    let Some(info) = question.get_untracked() else {
        return;
    };
    let Some(session) = current.get_untracked() else {
        return;
    };
    let token_value = token.get_untracked();
    question.set(None);
    answer.set(String::new());
    spawn_local(async move {
        let _ = post_json::<Value>(
            &format!("/v1/sessions/{session}/questions/{}", info.id),
            &token_value,
            &serde_json::json!({"answer": value_for_answer}),
        )
        .await;
    });
}

#[allow(unused_variables)]
pub(crate) fn resolve(ctx: FlowCtx, approved: bool) {
    let FlowCtx {
        answer,
        approval,
        current,
        question,
        sessions,
        streaming,
        token,
    } = ctx;
    let Some(info) = approval.get_untracked() else {
        return;
    };
    let Some(session) = current.get_untracked() else {
        return;
    };
    let value = token.get_untracked();
    approval.set(None);
    spawn_local(async move {
        let _ = post_json::<Value>(
            &format!("/v1/sessions/{session}/approvals/{}", info.id),
            &value,
            &serde_json::json!({"approved": approved}),
        )
        .await;
    });
}
