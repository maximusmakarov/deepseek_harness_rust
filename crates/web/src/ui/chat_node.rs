//! Chat node rendering: the built-in rows, their plugin seats and the turn tail.
//!
//! These components were the bulk of the shell state module. They read the chat
//! snapshot from [`UiState`] through context and take only their own index/turn
//! as props, so moving them changes no slot, class or behaviour.

use leptos::prelude::*;
use serde_json::Value;
use std::collections::BTreeMap;
use wasm_bindgen_futures::spawn_local;

use crate::ui::chat::{ChatNode, ToolCallView, diff_line_class};
use crate::ui::icons::Icon;
use crate::ui::markdown::Markdown;
use crate::ui::slots::{ClientSlot, SlotRegion, slot_token};
use crate::ui::state::UiState;

/// Copies one chat node's text and reports the outcome in the status line.
fn copy_node_text(nodes: RwSignal<Vec<ChatNode>>, index: usize, status: RwSignal<String>) {
    let text = nodes
        .get_untracked()
        .get(index)
        .map(|node| node.text.clone())
        .unwrap_or_default();
    if text.is_empty() {
        return;
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let promise = window.navigator().clipboard().write_text(&text);
    spawn_local(async move {
        match wasm_bindgen_futures::JsFuture::from(promise).await {
            Ok(_) => status.set("copied".into()),
            Err(_) => status.set("copy failed".into()),
        }
    });
}

fn chat_node_owner(node: &ChatNode) -> String {
    fn clip(text: &str, limit: usize) -> String {
        if text.chars().count() <= limit {
            return text.to_owned();
        }
        let mut out: String = text.chars().take(limit).collect();
        out.push('…');
        out
    }
    let blocks: Vec<Value> = if node.kind == "user" {
        Vec::new()
    } else {
        node.calls
            .iter()
            .map(|call| {
                serde_json::json!({
                    "kind": "tool-call",
                    "id": call.id,
                    "name": call.name,
                    "status": match call.ok {
                        Some(true) => "done",
                        Some(false) => "error",
                        None => "running",
                    },
                    "summary": clip(&call.summary, 240),
                })
            })
            .collect()
    };
    // dshr holds image bytes inline (base64 data URLs); only share them when the
    // bundle stays small, otherwise a plugin gets the count and the `*.images`
    // seats render them.
    let images: Vec<String> = node.images.iter().take(4).cloned().collect();
    let shared_images = if serde_json::to_string(&images)
        .map(|json| json.len() <= 16_000)
        .unwrap_or(false)
    {
        images
    } else {
        Vec::new()
    };
    let data = serde_json::json!({
        "status": node.status,
        "turn": node.turn,
        "step": 0,
        "time": 0,
        "blocks": blocks,
        "text": clip(&node.text, 3000),
        "images": shared_images,
        "imageCount": node.images.len(),
    });
    serde_json::json!({
        "node": {
            "key": node.key,
            "kind": node.kind,
            "data": data,
            "location": {"kind": "turn", "turn": node.turn},
        },
        "selectedCallId": null,
        "cwd": "",
        "fileMentions": null,
        "openFile": {"$callback": "openFile"},
        "inspectCall": {"$callback": "inspectCall"},
        "forkAt": {"$callback": "forkAt"},
        "loadImage": {"$callback": "loadImage"},
    })
    .to_string()
}

/// One tool call card (reference `ToolCall` row subset): the `tool.call.toolview`
/// seat mounts under it with the call as owner props, and `inspectCall` is a
/// forwarded owner callback the plugin can invoke.
#[component]
fn ToolCallCard(call: ToolCallView, occurrence: String) -> impl IntoView {
    let status = match call.ok {
        Some(true) => "ok",
        Some(false) => "error",
        None => "running",
    };
    let owner = serde_json::json!({
        "callId": call.id,
        "toolName": call.name,
        "block": {
            "kind": if call.ok.is_some() { "tool-result" } else { "tool-call" },
            "name": call.name,
            "input": call.input,
            "result": call.result,
        },
        "cwd": "",
        "selected": false,
        "openFile": {"$callback": "openFile"},
        "inspectCall": {"$callback": "inspectCall"},
    })
    .to_string();
    let context = serde_json::json!({"call": call.id, "name": call.name}).to_string();
    let name = call.name.clone();
    let call_name = call.name.clone();
    let summary = call.summary.clone();
    let summary_lines: Vec<(String, &'static str)> = summary
        .lines()
        .map(|line| (format!("{line}\n"), diff_line_class(line)))
        .collect();
    let result = call.result.clone();
    let call_id = call.id.clone();
    view! {
        <details class="tool-card" data-call=call_id data-status=status>
            <summary class="tool-head" title="Show tool details">
                <strong>{name}</strong>
                <span class="tool-status">{status}</span>
            </summary>
            <div class="tool-body">
                {(!summary_lines.is_empty()).then(|| view! {
                    <pre class="tool-diff">
                        {summary_lines.into_iter().map(|(line, class)| view! {
                            <span class=class>{line}</span>
                        }).collect_view()}
                    </pre>
                })}
                {(!result.is_empty()).then(|| view! { <pre class="tool-output">{result.clone()}</pre> })}
                <SlotRegion
                    region="tool.card"
                    occurrence=occurrence
                    context=context
                    owner_props=owner
                    entry_key=call_name
                />
            </div>
        </details>
    }
}

/// Tool calls of one assistant node, keyed by call so streaming appends cards
/// without remounting the ones already on screen.
#[component]
fn ToolCallList(index: usize) -> impl IntoView {
    let ui = expect_context::<UiState>();
    let calls = move || {
        ui.nodes
            .get()
            .get(index)
            .map(|node| node.calls.clone())
            .unwrap_or_default()
    };
    view! {
        <For
            each=calls
            key=|call| call.id.clone()
            children=move |call| {
                let occurrence = call.id.clone();
                view! { <ToolCallCard call=call occurrence=occurrence /> }
            }
        />
    }
}

/// Reasoning body of one assistant node (reference
/// `conversation.chat.reasoning.body` single seat over the built-in disclosure).
#[component]
fn ChatReasoning(
    index: usize,
    occurrence: String,
    context: String,
    owner_props: String,
) -> impl IntoView {
    let ui = expect_context::<UiState>();
    let reasoning = move || {
        ui.nodes
            .get()
            .get(index)
            .map(|node| node.reasoning.clone())
            .unwrap_or_default()
    };
    view! {
        <Show when=move || !reasoning().trim().is_empty()>
            <details class="reasoning">
                <summary>"Reasoning"</summary>
                <SlotRegion
                    region="chat.reasoning"
                    occurrence=occurrence.clone()
                    context=context.clone()
                    owner_props=owner_props.clone()
                />
                <pre class="reasoning-text">{reasoning}</pre>
            </details>
        </Show>
    }
}

/// One collapsed process row per assistant step: reasoning plus every tool
/// call, summarized by type. The final answer renders after it, so the chat
/// reads "question -> process -> answer" instead of streaming prose first.
#[component]
fn ChatProcess(
    index: usize,
    occurrence: String,
    context: String,
    owner_props: String,
) -> impl IntoView {
    let ui = expect_context::<UiState>();
    let calls = move || {
        ui.nodes
            .get()
            .get(index)
            .map(|node| node.calls.clone())
            .unwrap_or_default()
    };
    let reasoning = move || {
        ui.nodes
            .get()
            .get(index)
            .map(|node| node.reasoning.clone())
            .unwrap_or_default()
    };
    let interim = move || {
        ui.nodes
            .get()
            .get(index)
            .map(|node| node.text.clone())
            .unwrap_or_default()
    };
    let summary = move || {
        let mut parts = Vec::new();
        if !reasoning().trim().is_empty() {
            parts.push("Reasoning".to_owned());
        }
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for call in calls() {
            *counts.entry(call.name).or_default() += 1;
        }
        for (name, count) in counts {
            parts.push(if count > 1 {
                format!("{name} ×{count}")
            } else {
                name
            });
        }
        parts.join(" · ")
    };
    let has_calls = move || !calls().is_empty();
    view! {
        <Show when=move || !summary().is_empty()>
            <details class="process">
                <summary>{summary}</summary>
                <div class="process-body">
                    <ChatReasoning
                        index=index
                        occurrence=occurrence.clone()
                        context=context.clone()
                        owner_props=owner_props.clone()
                    />
                    {move || has_calls().then(|| view! {
                        <div class="assistant-interim">
                            <Markdown text=interim() />
                        </div>
                    })}
                    <ToolCallList index=index />
                </div>
            </details>
        </Show>
    }
}

/// Message images (reference `conversation.chat.message.images` /
/// `conversation.chat.user.images` single seats).
#[component]
fn ChatImages(
    images: Vec<String>,
    region: &'static str,
    occurrence: String,
    context: String,
    owner_props: String,
) -> impl IntoView {
    let present = images.clone();
    let list = Signal::derive(move || images.clone());
    view! {
        <Show when=move || !present.is_empty()>
            <div class="chat-images">
                <For
                    each=move || list.get()
                    key=|url| url.clone()
                    children=move |url| view! { <img class="chat-image" src=url /> }
                />
                <SlotRegion
                    region=region
                    occurrence=occurrence.clone()
                    context=context.clone()
                    owner_props=owner_props.clone()
                />
            </div>
        </Show>
    }
}

/// Priority of the shell's built-in chat-node renderer in the keyed cell.
///
/// The reference chat package is an ordinary SlotMap entry, so `dsh-genui`
/// shadows `assistant-step` with `priority: -1` and captures the built-in
/// component. The shell keeps the shadowing contract; the capture half is
/// impossible for a Leptos view inside a sandboxed frame (documented in
/// ADR-042) and a plugin with the default priority keeps the built-in view.
const CORE_RENDERER_PRIORITY: i64 = 0;

/// Node kinds the shell's core chat view owns.
fn is_core_chat_kind(kind: &str) -> bool {
    matches!(kind, "user" | "assistant-step")
}

/// Which renderer owns one `conversation.chat.node` cell.
#[derive(Clone, Debug, PartialEq)]
enum ChatNodeRenderer {
    /// The shell's built-in view (no registration, a non-shadowing one, or a
    /// crashed winner).
    Builtin,
    /// A plugin frame, identified by the token the shell mounts for it.
    Plugin { token: String },
}

/// Resolves one chat-node cell: built-in view or the winning plugin frame.
///
/// `errors` holds frame tokens that reported a crash; a crashed winner yields
/// to the built-in view, so a broken renderer never leaves an empty message.
fn chat_node_renderer(
    slots: &[ClientSlot],
    kind: &str,
    occurrence: &str,
    errors: &BTreeMap<String, String>,
) -> ChatNodeRenderer {
    let core = is_core_chat_kind(kind);
    let mut candidates: Vec<&ClientSlot> = slots
        .iter()
        .filter(|slot| {
            slot.name == "conversation.chat.node" && slot.kind == "keyed" && slot.key == kind
        })
        .filter(|slot| !core || slot.priority < CORE_RENDERER_PRIORITY)
        .collect();
    candidates.sort_by(|left, right| {
        left.priority
            .cmp(&right.priority)
            .then(left.order.cmp(&right.order))
            .then(left.plugin.cmp(&right.plugin))
            .then(left.id.cmp(&right.id))
    });
    match candidates.first() {
        None => ChatNodeRenderer::Builtin,
        Some(slot) => {
            let token = slot_token(slot, occurrence);
            if errors.contains_key(&token) {
                ChatNodeRenderer::Builtin
            } else {
                ChatNodeRenderer::Plugin { token }
            }
        }
    }
}

/// One conversation row: the reference chat view's node seat.
///
/// The keyed `conversation.chat.node` renderer replaces the built-in view when a
/// plugin shadows that cell (core kinds: a negative priority); the per-node
/// surfaces (reasoning, images, text interaction, user.before chain) mount
/// around it.
#[component]
pub(crate) fn ChatNodeRow(index: usize) -> impl IntoView {
    let ui = expect_context::<UiState>();
    let initial = ui
        .nodes
        .get_untracked()
        .get(index)
        .cloned()
        .unwrap_or_else(|| ChatNode::placeholder(index));
    let key = initial.key.clone();
    let kind = initial.kind.clone();
    let turn = initial.turn;
    let occurrence = key.clone();
    let context = serde_json::json!({"node": key, "kind": kind, "index": index}).to_string();
    let owner = chat_node_owner(&initial);
    let is_user = kind == "user";
    let images = initial.images.clone();
    let user_owner = serde_json::json!({
        "source": {"role": "user", "index": index},
        "kind": "user",
        "node": {"key": initial.key, "kind": "user", "data": {"text": initial.text}},
    })
    .to_string();
    // `.message` stays on the row: the legacy `message.action` extension seat
    // and the existing smoke/e2e selectors key off it.
    let class = if is_user {
        "chat-node message user".to_owned()
    } else {
        "chat-node message assistant".to_owned()
    };
    let role = if is_user { "user" } else { "assistant" };
    let action_context = serde_json::json!({"index": index, "role": role}).to_string();
    let action_occurrence = index.to_string();
    // Whether a plugin renders this node kind instead of the built-in view.
    // Only `slots` is tracked, so streamed text never remounts the slot frame.
    // The core kinds are ordinary entries of the same keyed cell at
    // `CORE_RENDERER_PRIORITY`, so a plugin that opts in with a lower priority
    // (the reference `dsh-genui` uses `priority: -1`) shadows them; a
    // registration at the default priority keeps the built-in view.
    let kind_renderer = kind.clone();
    let occurrence_renderer = occurrence.clone();
    let renderer = move || {
        chat_node_renderer(
            &ui.slots.get(),
            &kind_renderer,
            &occurrence_renderer,
            &ui.renderer_errors.get(),
        )
    };
    let replaced = move || matches!(renderer(), ChatNodeRenderer::Plugin { .. });
    let kind_state = kind.clone();
    let occurrence_state = occurrence.clone();
    let state_attr = move || match chat_node_renderer(
        &ui.slots.get(),
        &kind_state,
        &occurrence_state,
        &ui.renderer_errors.get(),
    ) {
        ChatNodeRenderer::Builtin => "builtin".to_owned(),
        ChatNodeRenderer::Plugin { .. } => "plugin".to_owned(),
    };
    let kind_token = kind.clone();
    let occurrence_token = occurrence.clone();
    let token_attr = move || match chat_node_renderer(
        &ui.slots.get(),
        &kind_token,
        &occurrence_token,
        &ui.renderer_errors.get(),
    ) {
        ChatNodeRenderer::Builtin => String::new(),
        ChatNodeRenderer::Plugin { token } => token,
    };
    let entry_key = kind.clone();
    let owner_slot = owner.clone();
    let context_slot = context.clone();
    let occurrence_slot = occurrence.clone();
    let node_key = key.clone();
    let node_kind = kind.clone();
    view! {
        <div
            class=class
            data-chat-flow-key=node_key
            data-chat-flow-kind=node_kind
            data-turn=turn.to_string()
            data-renderer-state=state_attr
            data-renderer-token=token_attr
        >
            {move || {
                if replaced() {
                    view! {
                        <SlotRegion
                            region="chat.node"
                            entry_key=entry_key.clone()
                            occurrence=occurrence_slot.clone()
                            context=context_slot.clone()
                            owner_props=owner_slot.clone()
                        />
                    }
                        .into_any()
                } else {
                    let text = move || {
                        ui.nodes
                            .get()
                            .get(index)
                            .map(|node| node.text.clone())
                            .unwrap_or_default()
                    };
                    if is_user {
                        view! { <div class="bubble">{text}</div> }.into_any()
                    } else {
                        let has_calls = move || {
                            ui.nodes
                                .get()
                                .get(index)
                                .is_some_and(|node| !node.calls.is_empty())
                        };
                        view! {
                            <ChatProcess
                                index=index
                                occurrence=occurrence_slot.clone()
                                context=context_slot.clone()
                                owner_props=owner_slot.clone()
                            />
                            {move || (!has_calls()).then(|| view! {
                                <div class="assistant-text">
                                    <Markdown text=text() />
                                </div>
                            })}
                        }
                            .into_any()
                    }
                }
            }}
            {if is_user {
                view! {
                    <SlotRegion
                        region="chat.user.before"
                        occurrence=occurrence.clone()
                        context=context.clone()
                        owner_props=user_owner.clone()
                    />
                    <SlotRegion
                        region="message.action"
                        occurrence=action_occurrence.clone()
                        context=action_context.clone()
                        owner_props=user_owner.clone()
                    />
                    <ChatImages
                        images=images.clone()
                        region="chat.user.images"
                        occurrence=occurrence.clone()
                        context=context.clone()
                        owner_props=owner.clone()
                    />
                }
                    .into_any()
            } else {
                view! {
                    <ChatImages
                        images=images.clone()
                        region="chat.images"
                        occurrence=occurrence.clone()
                        context=context.clone()
                        owner_props=owner.clone()
                    />
                    <SlotRegion
                        region="chat.text-interaction"
                        occurrence=occurrence.clone()
                        context=context.clone()
                        owner_props=owner.clone()
                    />
                    <SlotRegion
                        region="message.action"
                        occurrence=action_occurrence.clone()
                        context=action_context.clone()
                    />
                }
                    .into_any()
            }}
            <button
                class="message-copy"
                title="Copy message text"
                on:click=move |_| copy_node_text(ui.nodes, index, ui.status)
            ><Icon name="copy" /></button>
        </div>
    }
}

/// Turn tail row: the `conversation.chat.turnTail` seat plus the assistant
/// actions seat, mounted once per finished turn (reference `TurnTailNodeView`).
#[component]
pub(crate) fn ChatTurnTail(turn: usize, seq: usize, message_id: String) -> impl IntoView {
    let owner = serde_json::json!({
        "turn": turn,
        "seq": seq,
        "openFile": {"$callback": "openFile"},
    })
    .to_string();
    let actions_owner = serde_json::json!({"messageId": message_id}).to_string();
    let context = serde_json::json!({"turn": turn, "seq": seq}).to_string();
    let jump_label = format!("Turn {}", turn + 1);
    view! {
        <div class="turn-tail" data-turn-tail=turn.to_string()>
            <button
                class="turn-jump"
                on:click=move |_| {
                    let selector = format!("[data-turn=\"{turn}\"]");
                    if let Some(element) = web_sys::window()
                        .and_then(|window| window.document())
                        .and_then(|document| document.query_selector(&selector).ok().flatten())
                    {
                        element.scroll_into_view();
                    }
                }
            >{jump_label}</button>
            <SlotRegion
                region="chat.turnTail"
                occurrence=format!("tail-{turn}")
                context=context.clone()
                owner_props=owner
            />
            <SlotRegion
                region="chat.assistant-actions"
                occurrence=format!("actions-{turn}")
                context=context
                owner_props=actions_owner
            />
        </div>
    }
}

#[cfg(test)]
mod renderer_tests {
    use super::*;
    use std::collections::BTreeMap;

    fn node_entry(kind: &str, key: &str, priority: i64) -> ClientSlot {
        ClientSlot {
            plugin: "fixture".to_owned(),
            name: "conversation.chat.node".to_owned(),
            id: format!("{kind}:{key}:{priority}"),
            title: String::new(),
            order: 0,
            region: "chat.node".to_owned(),
            kind: kind.to_owned(),
            priority,
            key: key.to_owned(),
            children: Vec::new(),
        }
    }

    fn errors(tokens: &[&str]) -> BTreeMap<String, String> {
        tokens
            .iter()
            .map(|token| ((*token).to_owned(), "boom".to_owned()))
            .collect()
    }

    fn is_plugin(renderer: &ChatNodeRenderer) -> bool {
        matches!(renderer, ChatNodeRenderer::Plugin { .. })
    }

    #[test]
    fn core_kinds_keep_the_builtin_renderer_without_a_registration() {
        let slots: Vec<ClientSlot> = Vec::new();
        assert_eq!(
            chat_node_renderer(&slots, "assistant-step", "1:0", &BTreeMap::new()),
            ChatNodeRenderer::Builtin
        );
        assert_eq!(
            chat_node_renderer(&slots, "user", "1:0", &BTreeMap::new()),
            ChatNodeRenderer::Builtin
        );
    }

    #[test]
    fn a_default_priority_registration_does_not_take_the_builtin() {
        let slots = vec![node_entry("keyed", "assistant-step", 0)];
        assert!(!is_plugin(&chat_node_renderer(
            &slots,
            "assistant-step",
            "1:0",
            &BTreeMap::new()
        )));
    }

    #[test]
    fn a_negative_priority_shadows_a_core_kind() {
        let slots = vec![node_entry("keyed", "assistant-step", -1)];
        let renderer = chat_node_renderer(&slots, "assistant-step", "1:0", &BTreeMap::new());
        assert!(is_plugin(&renderer));
        if let ChatNodeRenderer::Plugin { token } = renderer {
            assert!(token.starts_with("slot:chat.node:"), "{token}");
        }
        let user = vec![node_entry("keyed", "user", -2)];
        assert!(is_plugin(&chat_node_renderer(
            &user,
            "user",
            "1:0",
            &BTreeMap::new()
        )));
    }

    #[test]
    fn a_shadowed_other_key_does_not_replace_this_node() {
        let slots = vec![node_entry("keyed", "reasoning", -1)];
        assert!(!is_plugin(&chat_node_renderer(
            &slots,
            "assistant-step",
            "1:0",
            &BTreeMap::new()
        )));
    }

    #[test]
    fn plugin_specific_kinds_render_their_keyed_registration() {
        let slots = vec![node_entry("keyed", "custom-card", 0)];
        assert!(is_plugin(&chat_node_renderer(
            &slots,
            "custom-card",
            "1:0",
            &BTreeMap::new()
        )));
        assert!(!is_plugin(&chat_node_renderer(
            &slots,
            "another-card",
            "1:0",
            &BTreeMap::new()
        )));
    }

    #[test]
    fn non_keyed_registrations_never_replace_a_node() {
        let slots = vec![node_entry("single", "assistant-step", -1)];
        assert!(!is_plugin(&chat_node_renderer(
            &slots,
            "assistant-step",
            "1:0",
            &BTreeMap::new()
        )));
        let list = vec![node_entry("list", "custom-card", -1)];
        assert!(!is_plugin(&chat_node_renderer(
            &list,
            "custom-card",
            "1:0",
            &BTreeMap::new()
        )));
    }

    #[test]
    fn a_crashed_winner_falls_back_to_the_builtin_view() {
        let slots = vec![node_entry("keyed", "assistant-step", -1)];
        let winner = chat_node_renderer(&slots, "assistant-step", "1:0", &BTreeMap::new());
        let ChatNodeRenderer::Plugin { token } = winner else {
            panic!("expected a plugin renderer");
        };
        assert_eq!(
            chat_node_renderer(&slots, "assistant-step", "1:0", &errors(&[token.as_str()])),
            ChatNodeRenderer::Builtin
        );
    }

    #[test]
    fn an_unrelated_crash_does_not_remove_the_winner() {
        let slots = vec![node_entry("keyed", "assistant-step", -1)];
        assert!(is_plugin(&chat_node_renderer(
            &slots,
            "assistant-step",
            "1:0",
            &errors(&["slot:chat.node:other:1"])
        )));
    }
}
