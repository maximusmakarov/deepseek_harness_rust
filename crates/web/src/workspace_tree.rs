//! Workspace tree and project-folder pickers of the shell sidebar.
//!
//! Extracted from the shell root: the tree map, expansion state and the folder
//! modal are read through one context, so the functions stay independent.

use std::collections::{BTreeMap, BTreeSet};

use leptos::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};

use crate::shell::tauri_invoke;
use crate::ui::api::{DirEntry, DirListing};
use crate::ui::net::get_json;

#[derive(Clone, Copy)]
pub(crate) struct WorkspaceCtx {
    pub(crate) token: RwSignal<String>,
    pub(crate) workspace: RwSignal<String>,
    pub(crate) recent_workspaces: RwSignal<Vec<String>>,
    pub(crate) next_cwd: RwSignal<Option<String>>,
    pub(crate) tree_children: RwSignal<BTreeMap<String, Vec<DirEntry>>>,
    pub(crate) tree_expanded: RwSignal<BTreeSet<String>>,
    pub(crate) folder_path: RwSignal<String>,
    pub(crate) folder_error: RwSignal<String>,
    pub(crate) folder_prompt: RwSignal<bool>,
}

#[allow(unused_variables)]
pub(crate) fn load_tree_dir(ctx: WorkspaceCtx, path: String) {
    let WorkspaceCtx {
        token,
        workspace,
        recent_workspaces,
        next_cwd,
        tree_children,
        tree_expanded,
        folder_path,
        folder_error,
        folder_prompt,
    } = ctx;

    let token_value = token.get_untracked();
    spawn_local(async move {
        let encoded = js_sys::encode_uri_component(&path);
        if let Ok(listing) =
            get_json::<DirListing>(&format!("/v1/fs/dirs?path={encoded}"), &token_value).await
        {
            tree_children.update(|children| {
                children.insert(path, listing.entries);
            });
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn load_tree_root(ctx: WorkspaceCtx) {
    let WorkspaceCtx {
        token,
        workspace,
        recent_workspaces,
        next_cwd,
        tree_children,
        tree_expanded,
        folder_path,
        folder_error,
        folder_prompt,
    } = ctx;

    tree_children.set(BTreeMap::new());
    tree_expanded.set(BTreeSet::new());
    let token_value = token.get_untracked();
    spawn_local(async move {
        let mut children = BTreeMap::new();
        let mut expanded = BTreeSet::new();
        let mut roots = Vec::new();
        if let Ok(root) = get_json::<DirListing>("/v1/fs/dirs?path=%2F", &token_value).await {
            children.insert("/".to_owned(), root.entries);
        }
        if let Ok(home) = get_json::<DirListing>("/v1/fs/dirs?path=~", &token_value).await {
            let home_path = home.path.clone();
            children.insert(home_path.clone(), home.entries);
            expanded.insert(home_path.clone());
            roots.push(DirEntry {
                name: "Home".to_owned(),
                path: home_path,
            });
        }
        roots.push(DirEntry {
            name: "/".to_owned(),
            path: "/".to_owned(),
        });
        children.insert(String::new(), roots);
        expanded.insert(String::new());
        tree_children.set(children);
        tree_expanded.set(expanded);
    });
}

#[allow(unused_variables)]
pub(crate) fn expand_tree(ctx: WorkspaceCtx, path: String) {
    let WorkspaceCtx {
        token,
        workspace,
        recent_workspaces,
        next_cwd,
        tree_children,
        tree_expanded,
        folder_path,
        folder_error,
        folder_prompt,
    } = ctx;

    if tree_expanded.get_untracked().contains(&path) {
        return;
    }
    tree_expanded.update(|expanded| {
        expanded.insert(path.clone());
    });
    if !tree_children.get_untracked().contains_key(&path) {
        load_tree_dir(ctx, path);
    }
}

#[allow(unused_variables)]
pub(crate) fn toggle_tree(ctx: WorkspaceCtx, path: String) {
    let WorkspaceCtx {
        token,
        workspace,
        recent_workspaces,
        next_cwd,
        tree_children,
        tree_expanded,
        folder_path,
        folder_error,
        folder_prompt,
    } = ctx;

    if tree_expanded.get_untracked().contains(&path) {
        tree_expanded.update(|expanded| {
            expanded.remove(&path);
        });
        return;
    }
    tree_expanded.update(|expanded| {
        expanded.insert(path.clone());
    });
    if !tree_children.get_untracked().contains_key(&path) {
        load_tree_dir(ctx, path);
    }
}

#[allow(unused_variables)]
pub(crate) fn adopt_workspace(ctx: WorkspaceCtx, path: String, new_session: impl Fn() + 'static) {
    let WorkspaceCtx {
        token,
        workspace,
        recent_workspaces,
        next_cwd,
        tree_children,
        tree_expanded,
        folder_path,
        folder_error,
        folder_prompt,
    } = ctx;

    workspace.set(path.clone());
    recent_workspaces.update(|paths| {
        if !paths.contains(&path) {
            paths.push(path.clone());
            if paths.len() > 8 {
                paths.remove(0);
            }
        }
    });
    next_cwd.set(Some(path));
    new_session();
}

#[allow(unused_variables)]
pub(crate) fn open_folder_modal(ctx: WorkspaceCtx) {
    let WorkspaceCtx {
        token,
        workspace,
        recent_workspaces,
        next_cwd,
        tree_children,
        tree_expanded,
        folder_path,
        folder_error,
        folder_prompt,
    } = ctx;

    folder_path.set(workspace.get_untracked());
    folder_error.set(String::new());
    folder_prompt.set(true);
    load_tree_root(ctx);
}

#[allow(unused_variables)]
pub(crate) fn choose_workspace(ctx: WorkspaceCtx, new_session: impl Fn() + 'static) {
    let WorkspaceCtx {
        token,
        workspace,
        recent_workspaces,
        next_cwd,
        tree_children,
        tree_expanded,
        folder_path,
        folder_error,
        folder_prompt,
    } = ctx;

    if let Some(promise) = tauri_invoke("pick_project_folder") {
        spawn_local(async move {
            match JsFuture::from(promise).await {
                Ok(value) => {
                    // null means the user cancelled the native dialog.
                    if let Some(path) = value.as_string().filter(|path| !path.trim().is_empty()) {
                        adopt_workspace(ctx, path, new_session);
                    }
                }
                Err(_) => open_folder_modal(ctx),
            }
        });
    } else {
        open_folder_modal(ctx);
    }
}

#[allow(unused_variables)]
pub(crate) fn select_workspace(ctx: WorkspaceCtx, path: String) {
    let WorkspaceCtx {
        token,
        workspace,
        recent_workspaces,
        next_cwd,
        tree_children,
        tree_expanded,
        folder_path,
        folder_error,
        folder_prompt,
    } = ctx;

    workspace.set(path);
}
