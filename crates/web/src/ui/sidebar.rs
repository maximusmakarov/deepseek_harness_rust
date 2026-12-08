//! Sidebar session list.
//!
//! Renders the filtered sessions grouped by day, each row carrying the
//! `sidebar.session.action` seat. Moved out of the shell view tree; the markup,
//! classes and the slot occurrence are unchanged.

use leptos::prelude::*;

use crate::ui::api::SessionSummary;
use crate::ui::icons::Icon;
use crate::ui::layout::session_day;
use crate::ui::slots::SlotRegion;

/// One day-separated session list.
#[allow(clippy::needless_pass_by_value)]
pub(crate) fn session_list(
    visible: Memo<Vec<SessionSummary>>,
    sessions: RwSignal<Vec<SessionSummary>>,
    current: RwSignal<Option<String>>,
    wide: Memo<bool>,
    open: impl Fn(String) + Copy + Send + Sync + 'static,
    rename: impl Fn(String, String) + Copy + Send + Sync + 'static,
    delete: impl Fn(String) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let _ = sessions;
    view! {
        <For
                    each=move || {
                        let mut groups = Vec::new();
                        let mut previous = String::new();
                        for session in visible.get() {
                            let day = session_day(&session.created_at);
                            let header = (day != previous).then(|| day.clone());
                            previous = day;
                            groups.push((header, session));
                        }
                        groups
                    }
                    // The title is part of the key: renaming a session must
                    // re-render the row (For reuses children by key).
                    key=|(_, session)| (session.id.clone(), session.title.clone())
                    children=move |(header, session)| {
                        let id = session.id.clone();
                        let occurrence = session.id.clone();
                        let title = session
                            .title
                            .clone()
                            .filter(|title| !title.trim().is_empty())
                            .unwrap_or_else(|| session.id[..session.id.len().min(8)].to_owned());
                        let meta = format!("{} · {} turns", session.model, session.turns);
                        let rename_id = id.clone();
                        let rename_title = title.clone();
                        let delete_id = id.clone();
                        let active = current.get().as_deref() == Some(session.id.as_str());
                        let context = serde_json::json!({ "session": session.id }).to_string();
                        view! {
                            {header.map(|day| view! { <div class="session-group">{day}</div> })}
                            <div class="session-row">
                                <button
                                    class="session"
                                    class:active=active
                                    on:click=move |_| open(id.clone())
                                >
                                    <span class="session-title">{title}</span>
                                    <span class="session-meta">{meta}</span>
                                </button>
                                <button
                                    class="session-rename"
                                    title="Rename session"
                                    on:click=move |_| rename(rename_id.clone(), rename_title.clone())
                                ><Icon name="edit" /></button>
                                <button
                                    class="session-delete"
                                    title="Delete session"
                                    on:click=move |_| delete(delete_id.clone())
                                ><Icon name="trash" /></button>
                                {move || {
                                    let owner = if wide.get() {
                                        "{\"wide\":true}"
                                    } else {
                                        "{\"wide\":false}"
                                    };
                                    view! {
                                        <SlotRegion
                                            region="sidebar.session.action"
                                            occurrence=occurrence.clone()
                                            context=context.clone()
                                            owner_props=owner.to_string()
                                        />
                                    }
                                }}
                            </div>
                        }
                    }
                />
    }
}
