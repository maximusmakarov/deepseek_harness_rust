//! Shell modals: full-access confirmation, project-folder prompt, session rename
//! and delete confirmation. Extracted from the App view.

use leptos::prelude::*;

use crate::ui::api::*;
use crate::ui::icons::Icon;
use crate::ui::modes::store_access;

use std::collections::BTreeSet;

#[component]
pub(crate) fn FullAccessModal(
    access: RwSignal<String>,
    approval: RwSignal<Option<ApprovalInfo>>,
    full_access_ack: RwSignal<bool>,
    full_access_confirm: RwSignal<bool>,
    save_permission: Callback<()>,
) -> impl IntoView {
    let save_permission = move || save_permission.run(());
    move || {
        full_access_confirm.get().then(|| view! {
            <div class="modal-mask" on:click=move |_| full_access_confirm.set(false)></div>
            <dialog open class="confirm-dialog" aria-modal="true">
                <h3><Icon name="alert" /><span>"Enable full access?"</span></h3>
                <p>
                    "Full access shortens the approval loop and lets the agent perform more actions directly, including sensitive operations, file changes and external commands. Use it only when you trust the current task."
                </p>
                <label class="confirm-check">
                    <input
                        type="checkbox"
                        prop:checked=move || full_access_ack.get()
                        on:change=move |event| full_access_ack.set(event_target_checked(&event))
                    />
                    <span>"I understand the risks and want to continue"</span>
                </label>
                <div class="confirm-actions">
                    <button on:click=move |_| full_access_confirm.set(false)>"Cancel"</button>
                    <button
                        class="primary"
                        disabled=move || !full_access_ack.get()
                        on:click=move |_| {
                            access.set("danger_full".to_owned());
                            store_access("danger_full");
                            save_permission();
                            // The server releases a parked tool approval when
                            // access becomes Full; its dialog is stale now.
                            approval.set(None);
                            full_access_confirm.set(false);
                            full_access_ack.set(false);
                        }
                    >"Enable full access"</button>
                </div>
            </dialog>
        })
    }
}

#[component]
pub(crate) fn FolderModal(
    adopt_workspace: Callback<String>,
    expand_tree: Callback<String>,
    folder_error: RwSignal<String>,
    folder_path: RwSignal<String>,
    folder_prompt: RwSignal<bool>,
    toggle_tree: Callback<String>,
    tree_expanded: RwSignal<BTreeSet<String>>,
    tree_rows: Memo<Vec<(usize, DirEntry)>>,
) -> impl IntoView {
    let adopt_workspace = move |path: String| adopt_workspace.run(path);
    let expand_tree = move |path: String| expand_tree.run(path);
    let toggle_tree = move |path: String| toggle_tree.run(path);
    move || {
        folder_prompt.get().then(|| view! {
            <div class="modal-mask" on:click=move |_| folder_prompt.set(false)></div>
            <dialog open class="confirm-dialog" aria-modal="true">
                <h3><Icon name="folder" /><span>"Project folder"</span></h3>
                <p>"Enter the absolute path of the project folder. New sessions will run there."</p>
                <input
                    class="input"
                    type="text"
                    style="width: 100%"
                    placeholder="/Users/you/project"
                    prop:value=move || folder_path.get()
                    on:input=move |event| folder_path.set(event_target_value(&event))
                />
                <div class="folder-tree">
                    <For
                        each=move || tree_rows.get()
                        key=|(_, entry)| entry.path.clone()
                        children=move |(depth, entry)| {
                            let path = entry.path.clone();
                            let name = entry.name.clone();
                            let toggle_for_button = path.clone();
                            let toggle_for_name = path.clone();
                            let select_path = path.clone();
                            let active_path = path.clone();
                            let expanded_path = path.clone();
                            view! {
                                <div
                                    class="folder-tree-row"
                                    style=format!("padding-left: {}px", 6 + depth * 14)
                                >
                                    <button
                                        class="folder-tree-toggle"
                                        title="Expand"
                                        on:click=move |_| toggle_tree(toggle_for_button.clone())
                                    >{move || if tree_expanded.get().contains(&expanded_path) { "▾" } else { "▸" }}</button>
                                    <button
                                        class="folder-tree-name"
                                        class:active=move || folder_path.get() == active_path
                                        on:click=move |_| {
                                            folder_path.set(select_path.clone());
                                            expand_tree(toggle_for_name.clone());
                                        }
                                    >{name}</button>
                                </div>
                            }
                        }
                    />
                </div>
                <p class="tool">{move || folder_error.get()}</p>
                <div class="confirm-actions">
                    <button on:click=move |_| folder_prompt.set(false)>"Cancel"</button>
                    <button
                        class="primary"
                        on:click=move |_| {
                            let path = folder_path.get_untracked().trim().to_owned();
                            if !path.starts_with('/') {
                                folder_error.set("Use an absolute path, for example /Users/you/project.".into());
                                return;
                            }
                            folder_prompt.set(false);
                            adopt_workspace(path);
                        }
                    >"Use folder"</button>
                </div>
            </dialog>
        })
    }
}

#[component]
pub(crate) fn RenameModal(
    perform_rename: Callback<()>,
    rename_target: RwSignal<Option<(String, String)>>,
    rename_value: RwSignal<String>,
) -> impl IntoView {
    let perform_rename = move || perform_rename.run(());
    move || {
        rename_target.get().map(|(id, _)| {
            view! {
                <div class="modal-mask" on:click=move |_| rename_target.set(None)></div>
                <dialog open class="confirm-dialog" aria-modal="true">
                    <h3><Icon name="edit" /><span>"Rename session"</span></h3>
                    <input
                        class="input"
                        type="text"
                        style="width: 100%"
                        prop:value=move || rename_value.get()
                        on:input=move |event| rename_value.set(event_target_value(&event))
                    />
                    <div class="confirm-actions">
                        <button on:click=move |_| rename_target.set(None)>"Cancel"</button>
                        <button class="primary" on:click=move |_| perform_rename()>"Rename"</button>
                    </div>
                    <span class="tool">{move || id.clone()}</span>
                </dialog>
            }
        })
    }
}

#[component]
pub(crate) fn DeleteModal(
    delete_target: RwSignal<Option<String>>,
    perform_delete: Callback<String>,
) -> impl IntoView {
    let perform_delete = move |id: String| perform_delete.run(id);
    move || {
        delete_target.get().map(|id| view! {
            <div class="modal-mask" on:click=move |_| delete_target.set(None)></div>
            <dialog open class="confirm-dialog" aria-modal="true">
                <h3><Icon name="alert" /><span>"Delete session?"</span></h3>
                <p>"This removes the session and its journal. The project folder is not touched."</p>
                <p class="tool">{id.clone()}</p>
                <div class="confirm-actions">
                    <button on:click=move |_| delete_target.set(None)>"Cancel"</button>
                    <button
                        class="primary"
                        on:click=move |_| {
                            delete_target.set(None);
                            perform_delete(id.clone());
                        }
                    >"Delete"</button>
                </div>
            </dialog>
        })
    }
}
