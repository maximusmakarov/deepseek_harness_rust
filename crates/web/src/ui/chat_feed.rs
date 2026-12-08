//! The chat feed: the scrolling `#messages` list with the flow seat and the
//! per-node rows. Extracted from the shell view tree; the scroll handler, the
//! empty hero and the slot occurrences are unchanged.

use leptos::prelude::*;
use wasm_bindgen::JsCast;

use crate::ui::chat::ChatRow;
use crate::ui::chat_node::{ChatNodeRow, ChatTurnTail};
use crate::ui::slots::SlotRegion;

/// Renders the message list for the current session.
pub(crate) fn chat_feed(
    rows: impl Fn() -> Vec<ChatRow> + Copy + Send + Sync + 'static,
    current: RwSignal<Option<String>>,
    at_bottom: RwSignal<bool>,
) -> impl IntoView {
    view! {
            <div
                id="messages"
                on:scroll=move |event: web_sys::Event| {
                    if let Some(target) = event
                        .current_target()
                        .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
                    {
                        let distance = target.scroll_height()
                            - target.scroll_top()
                            - target.client_height();
                        at_bottom.set(distance < 120);
                    }
                }
            >
            {move || current.get().is_none().then(|| view! {
                <div class="empty-hero">
                    <h2>"What can I help you with?"</h2>
                    <p>"Ask anything, or start a new session from the sidebar."</p>
                </div>
            })}
            <SlotRegion
                region="chat.flow"
                occurrence="flow".to_string()
                context="{}".to_string()
            />
            <For
                each=rows
                key=|row| (row.session.clone(), row.key.clone())
                children=move |row| {
                    view! {
                        <ChatNodeRow index=row.index />
                        {row.tail.then(|| view! {
                            <ChatTurnTail
                                turn=row.turn
                                seq=row.seq
                                message_id=row.message_id
                            />
                        })}
                    }
                }
            />
        </div>
    }
}
