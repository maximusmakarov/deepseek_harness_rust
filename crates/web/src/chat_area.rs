//! Main chat column of the shell: conversation header and feed, queue dock and
//! the composer. Extracted from the App view; state and actions arrive as props.

use leptos::prelude::*;

use crate::ui::api::*;
use crate::ui::chat::ChatNode;
use crate::ui::chat_feed::chat_feed;
use crate::ui::composer::composer;
use crate::ui::events::{QueuedTurn, UiAttachment, current_todos};
use crate::ui::icons::Icon;
use crate::ui::layout::scroll_messages_to_bottom;
use crate::ui::modes::PresetOption;
use crate::ui::net::store_chat_width;
use crate::ui::queue_dock::queue_dock;
use crate::ui::slots::SlotRegion;

#[component]
pub(crate) fn ChatArea(
    access: RwSignal<String>,
    access_menu_open: RwSignal<bool>,
    active_model: RwSignal<ActiveModel>,
    at_bottom: RwSignal<bool>,
    attachment_next_id: RwSignal<u32>,
    attachment_note: RwSignal<String>,
    attachments: RwSignal<Vec<UiAttachment>>,
    busy: RwSignal<bool>,
    chat_resize_side: RwSignal<i32>,
    chat_resize_start_width: RwSignal<i32>,
    chat_resize_start_x: RwSignal<i32>,
    chat_width: RwSignal<i32>,
    context_window: Memo<Option<u64>>,
    current: RwSignal<Option<String>>,
    enter_to_send: RwSignal<bool>,
    full_access_ack: RwSignal<bool>,
    full_access_confirm: RwSignal<bool>,
    nodes: RwSignal<Vec<ChatNode>>,
    prompt: RwSignal<String>,
    preset: RwSignal<String>,
    preset_index: RwSignal<usize>,
    preset_menu_open: RwSignal<bool>,
    providers: RwSignal<Vec<ProviderInfo>>,
    queue: RwSignal<Vec<QueuedTurn>>,
    server_access: RwSignal<String>,
    sessions: RwSignal<Vec<SessionSummary>>,
    slash_query: Memo<Option<String>>,
    status: RwSignal<String>,
    todo_collapsed: RwSignal<bool>,
    token: RwSignal<String>,
    usage: RwSignal<UsageView>,
    visible_presets: Memo<Vec<PresetOption>>,
    send: Callback<()>,
    cancel: Callback<()>,
    save_permission: Callback<()>,
) -> impl IntoView {
    let node_rows =
        move || crate::ui::chat::node_rows(&current.get().unwrap_or_default(), &nodes.get());
    let show_preset_menu = move || preset_menu_open.get() || slash_query.get().is_some();
    let send = move || send.run(());
    let cancel = move || cancel.run(());
    let save_permission = move || save_permission.run(());

    view! {
            <main class="app-main">
                <button
                    type="button"
                    class="chat-resize chat-resize-left"
                    title="Drag to resize the output (double-click to reset)"
                    on:pointerdown=move |event: web_sys::PointerEvent| {
                        event.prevent_default();
                        chat_resize_side.set(-1);
                        chat_resize_start_x.set(event.client_x());
                        chat_resize_start_width.set(chat_width.get_untracked());
                    }
                    on:dblclick=move |_| {
                        chat_width.set(920);
                        store_chat_width(920);
                    }
                />
                <button
                    type="button"
                    class="chat-resize chat-resize-right"
                    title="Drag to resize the output (double-click to reset)"
                    on:pointerdown=move |event: web_sys::PointerEvent| {
                        event.prevent_default();
                        chat_resize_side.set(1);
                        chat_resize_start_x.set(event.client_x());
                        chat_resize_start_width.set(chat_width.get_untracked());
                    }
                    on:dblclick=move |_| {
                        chat_width.set(920);
                        store_chat_width(920);
                    }
                />
                <section id="chat" class="conversation">
                    <div class="conversation-head">
                        <div class="conversation-heading">
                            <div class="conversation-title">{move || {
                                let session_id = current.get();
                                sessions
                                    .get()
                                    .into_iter()
                                    .find(|summary| Some(&summary.id) == session_id.as_ref())
                                    .and_then(|summary| summary.title)
                                    .filter(|title| !title.trim().is_empty())
                                    .unwrap_or_else(|| "New session".to_owned())
                            }}</div>
                            <div class="conversation-meta">{move || {
                                let session_id = current.get();
                                sessions
                                    .get()
                                    .into_iter()
                                    .find(|summary| Some(&summary.id) == session_id.as_ref())
                                    .map(|summary| {
                                        let tokens = usage.get().total_tokens();
                                        if tokens == 0 {
                                            format!("{} · {} turns", summary.model, summary.turns)
                                        } else {
                                            format!(
                                                "{} · {} turns · {} tokens",
                                                summary.model,
                                                summary.turns,
                                                format_tokens(tokens),
                                            )
                                        }
                                    })
                                    .unwrap_or_else(|| "Select or create a session".to_owned())
                            }}</div>
                        </div>
                        <SlotRegion region="conversation.header" />
                    </div>
                    {chat_feed(node_rows, current, at_bottom)}
                {queue_dock(
                    queue,
                    current,
                    prompt,
                    preset,
                    access,
                    attachments,
                    attachment_note,
                )}
                {move || {
                    let todos = current_todos(&nodes.get());
                    if todos.is_empty() {
                        return None;
                    }
                    let done = todos.iter().filter(|item| item.status == "completed").count();
                    let active = todos.iter().filter(|item| item.status == "in_progress").count();
                    let pending = todos.len() - done - active;
                    let progress = [
                        (done > 0).then(|| format!("{done} done")),
                        (active > 0).then(|| format!("{active} active")),
                        (pending > 0).then(|| format!("{pending} pending")),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                    let collapsed = todo_collapsed.get();
                    Some(view! {
                        <section class="todo-dock" data-testid="todo-panel" aria-label="Plan">
                            <button
                                type="button"
                                class="todo-dock-head"
                                aria-expanded=(!collapsed).to_string()
                                on:click=move |_| todo_collapsed.update(|value| *value = !*value)
                            >
                                <Icon name="checklist" />
                                <span class="todo-dock-title">"Plan"</span>
                                <span class="todo-dock-progress">{progress}</span>
                                <span class="todo-dock-chevron"><Icon name="chevron-down" /></span>
                            </button>
                            {(!collapsed).then(|| view! {
                                <ul class="todo-dock-list">
                                    {todos.into_iter().map(|item| {
                                        let status = item.status.clone();
                                        let label = match status.as_str() {
                                            "completed" => "done",
                                            "in_progress" => "in progress",
                                            _ => "pending",
                                        };
                                        view! {
                                            <li class="todo-dock-item" data-status=status>
                                                <span class="todo-dock-dot" title=label></span>
                                                <span class="todo-dock-content">{item.content}</span>
                                            </li>
                                        }
                                    }).collect_view()}
                                </ul>
                            })}
                        </section>
                    })
                }}
                {composer(
                    prompt,
                    attachments,
                    attachment_note,
                    attachment_next_id,
                    busy,
                    preset,
                    access,
                    preset_menu_open,
                    access_menu_open,
                    preset_index,
                    server_access,
                    full_access_confirm,
                    full_access_ack,
                    visible_presets,
                    slash_query,
                    providers,
                    enter_to_send,
                    active_model,
                    token,
                    status,
                    usage,
                    context_window,
                    show_preset_menu,
                    current,
                    sessions,
                    send,
                    cancel,
                    save_permission,
                )}
                {move || (!at_bottom.get()).then(|| view! {
                    <button
                        class="scroll-bottom"
                        title="Scroll to latest"
                        on:click=move |_| {
                            scroll_messages_to_bottom();
                            at_bottom.set(true);
                        }
                    ><Icon name="chevron-down" /></button>
                })}
                </section>
            </main>
    }
}
