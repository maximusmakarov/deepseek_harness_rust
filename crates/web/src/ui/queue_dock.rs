//! The queued-messages dock shown above the composer.
//!
//! The state stays in the shell; the dock receives the signals it edits, so the
//! handlers, classes and `data-queue-id` attributes are unchanged.

use leptos::prelude::*;

use crate::ui::events::{QueuedTurn, UiAttachment};
use crate::ui::icons::Icon;
use crate::ui::modes::preset_label;
use crate::ui::net::save_draft;

/// Renders the queue list, or nothing when it is empty.
#[allow(clippy::too_many_arguments)]
pub(crate) fn queue_dock(
    queue: RwSignal<Vec<QueuedTurn>>,
    current: RwSignal<Option<String>>,
    prompt: RwSignal<String>,
    preset: RwSignal<String>,
    access: RwSignal<String>,
    attachments: RwSignal<Vec<UiAttachment>>,
    attachment_note: RwSignal<String>,
) -> impl IntoView {
    view! {
        {move || {
            let items = queue.get();
            if items.is_empty() {
                return None;
            }
            let count = items.len();
            Some(view! {
                <section class="queue-dock" data-testid="queue-dock" aria-label="Queued messages">
                    <div class="queue-dock-head">
                        <Icon name="queue" />
                        <span class="queue-dock-title">{format!("Queued ({count})")}</span>
                        <span class="queue-dock-note">"Sent when the current turn finishes"</span>
                        <button
                            type="button"
                            class="queue-dock-clear"
                            on:click=move |_| queue.set(Vec::new())
                        >"Clear"</button>
                    </div>
                    <ul class="queue-dock-list">
                        {items.into_iter().enumerate().map(|(position, item)| {
                            let id = item.id;
                            let last = count.saturating_sub(1);
                            let images = item
                                .attachments
                                .iter()
                                .filter(|attachment| attachment.media_type.starts_with("image/"))
                                .count();
                            let files = item.attachments.len() - images;
                            let preview = if item.text.trim().is_empty() {
                                if images > 0 {
                                    "Image attachment".to_owned()
                                } else {
                                    "File attachment".to_owned()
                                }
                            } else {
                                item.text.clone()
                            };
                            let mode = preset_label(&item.preset);
                            view! {
                                <li class="queue-dock-item" data-queue-id=id.to_string()>
                                    <span class="queue-dock-mode">{mode}</span>
                                    <span class="queue-dock-text">{preview}</span>
                                    {(images > 0).then(|| view! {
                                        <span class="queue-dock-files">{format!("{images} img")}</span>
                                    })}
                                    {(files > 0).then(|| view! {
                                        <span class="queue-dock-files">{format!("{files} file")}</span>
                                    })}
                                    <button
                                        type="button"
                                        class="queue-dock-move"
                                        title="Move up"
                                        disabled=position == 0
                                        on:click=move |_| {
                                            queue.update(|list| {
                                                if position > 0 {
                                                    list.swap(position, position - 1);
                                                }
                                            });
                                        }
                                    ><Icon name="chevron-up" /></button>
                                    <button
                                        type="button"
                                        class="queue-dock-move"
                                        title="Move down"
                                        disabled=position == last
                                        on:click=move |_| {
                                            queue.update(|list| {
                                                if position < list.len().saturating_sub(1) {
                                                    list.swap(position, position + 1);
                                                }
                                            });
                                        }
                                    ><Icon name="chevron-down" /></button>
                                    <button
                                        type="button"
                                        class="queue-dock-edit"
                                        title="Edit queued message"
                                        on:click=move |_| {
                                            let mut taken = None;
                                            queue.update(|list| {
                                                if let Some(position) = list
                                                    .iter()
                                                    .position(|entry| entry.id == id)
                                                {
                                                    taken = Some(list.remove(position));
                                                }
                                            });
                                            if let Some(entry) = taken {
                                                if let Some(session) = current.get_untracked() {
                                                    save_draft(&session, &entry.text);
                                                }
                                                prompt.set(entry.text);
                                                preset.set(entry.preset);
                                                access.set(entry.access);
                                                attachments.set(entry.attachments);
                                                attachment_note.set(String::new());
                                            }
                                        }
                                    ><Icon name="edit" /></button>
                                    <button
                                        type="button"
                                        class="queue-dock-remove"
                                        title="Remove queued message"
                                        on:click=move |_| {
                                            queue.update(|list| list.retain(|entry| entry.id != id));
                                        }
                                    ><Icon name="x" /></button>
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                </section>
            })
        }}
    }
}
