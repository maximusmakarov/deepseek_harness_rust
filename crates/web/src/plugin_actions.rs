//! Plugin market/registry actions of the shell: reload, install, info,
//! updates, reviews and search. Extracted from the shell root; the context is
//! the set of signals these actions read.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::*;
use crate::ui::net::*;
use crate::ui::slots::{ClientSlot, refresh_plugin_views};

use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(crate) struct PluginCtx {
    pub(crate) token: RwSignal<String>,
    pub(crate) prompt: RwSignal<String>,
    pub(crate) version: RwSignal<String>,
    pub(crate) slots: RwSignal<Vec<ClientSlot>>,
    pub(crate) status: RwSignal<String>,
    pub(crate) plugin_query: RwSignal<String>,
    pub(crate) plugin_status: RwSignal<String>,
    pub(crate) plugin_hits: RwSignal<Vec<PackageHit>>,
    pub(crate) plugin_info: RwSignal<Option<PluginInfoView>>,
    pub(crate) plugin_updates: RwSignal<BTreeMap<String, PluginUpdate>>,
    pub(crate) checking_updates: RwSignal<bool>,
    pub(crate) live_plugins: RwSignal<Vec<LivePlugin>>,
    pub(crate) installed_plugins: RwSignal<Vec<InstalledPlugin>>,
    pub(crate) clients: RwSignal<Vec<ClientHalfInfo>>,
    pub(crate) registry_frames: RwSignal<Vec<String>>,
}

#[allow(unused_variables)]
pub(crate) fn reload_plugin(ctx: PluginCtx, bump_frame: impl Fn(&str) + 'static, name: String) {
    let PluginCtx {
        token,
        prompt,
        version,
        slots,
        status,
        plugin_query,
        plugin_status,
        plugin_hits,
        plugin_info,
        plugin_updates,
        checking_updates,
        live_plugins,
        installed_plugins,
        clients,
        registry_frames,
    } = ctx;

    let token_value = token.get_untracked();
    plugin_status.set(format!("reloading {name}…"));
    let reloaded = name.clone();
    spawn_local(async move {
        let body = serde_json::json!({"name": name});
        match post_json::<Value>("/v1/plugins/reload", &token_value, &body).await {
            Ok(value) => {
                let failures = value["errors"].as_array().map_or(0, Vec::len);
                plugin_status.set(if failures == 0 {
                    "reloaded".into()
                } else {
                    format!("reload failed: {value}")
                });
                if failures == 0 {
                    bump_frame(&reloaded);
                }
            }
            Err(error) => plugin_status.set(format!("reload error: {error}")),
        }
        refresh_plugin_views(token_value, live_plugins, clients, registry_frames, slots);
    });
}

#[allow(unused_variables)]
pub(crate) fn install_package(ctx: PluginCtx, name: String) {
    let PluginCtx {
        token,
        prompt,
        version,
        slots,
        status,
        plugin_query,
        plugin_status,
        plugin_hits,
        plugin_info,
        plugin_updates,
        checking_updates,
        live_plugins,
        installed_plugins,
        clients,
        registry_frames,
    } = ctx;

    let token_value = token.get_untracked();
    plugin_status.set(format!("installing {name}…"));
    spawn_local(async move {
        let body = serde_json::json!({"name": name});
        let request = with_auth(
            gloo_net::http::Request::post("/v1/plugins/install"),
            &token_value,
        )
        .header("Content-Type", "application/json")
        .body(body.to_string());
        let result = match request {
            Ok(request) => request.send().await,
            Err(error) => {
                plugin_status.set(format!("install error: {error}"));
                return;
            }
        };
        match result {
            Ok(response) if response.ok() => {
                plugin_status.set(format!(
                    "installed {name} — it will appear once the config watcher reloads"
                ));
                refresh_plugin_views(token_value, live_plugins, clients, registry_frames, slots);
            }
            Ok(response) => {
                plugin_status.set(format!("install failed: HTTP {}", response.status()))
            }
            Err(error) => plugin_status.set(format!("install error: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn show_info(ctx: PluginCtx, name: String) {
    let PluginCtx {
        token,
        prompt,
        version,
        slots,
        status,
        plugin_query,
        plugin_status,
        plugin_hits,
        plugin_info,
        plugin_updates,
        checking_updates,
        live_plugins,
        installed_plugins,
        clients,
        registry_frames,
    } = ctx;

    let token_value = token.get_untracked();
    plugin_status.set(format!("loading {name}…"));
    spawn_local(async move {
        let encoded = js_sys::encode_uri_component(&name);
        let url = format!("/v1/plugins/info?name={encoded}");
        match get_json::<PluginInfoView>(&url, &token_value).await {
            Ok(info) => {
                plugin_status.set(format!(
                    "{}@{} — {}",
                    info.name, info.version, info.description
                ));
                plugin_info.set(Some(info));
            }
            Err(error) => plugin_status.set(format!("info error: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn check_updates(ctx: PluginCtx) {
    let PluginCtx {
        token,
        prompt,
        version,
        slots,
        status,
        plugin_query,
        plugin_status,
        plugin_hits,
        plugin_info,
        plugin_updates,
        checking_updates,
        live_plugins,
        installed_plugins,
        clients,
        registry_frames,
    } = ctx;

    let token_value = token.get_untracked();
    let status = plugin_status;
    plugin_updates.set(BTreeMap::new());
    checking_updates.set(true);
    spawn_local(async move {
        // The server resolves the newest version that still satisfies each
        // wrapper range, so `^1.0.0` is never offered a 2.0.0 update.
        match get_json::<PluginUpdatesResponse>("/v1/plugins/updates", &token_value).await {
            Ok(response) => {
                let checked = response.plugins.len();
                let found = response
                    .plugins
                    .into_iter()
                    .map(|entry| {
                        (
                            entry.name,
                            PluginUpdate {
                                latest: entry.latest,
                                error: entry.error,
                            },
                        )
                    })
                    .collect();
                plugin_updates.set(found);
                status.set(format!("checked {checked} plugin update(s)"));
            }
            Err(error) => status.set(format!("update check error: {error}")),
        }
        checking_updates.set(false);
    });
}

#[allow(unused_variables)]
pub(crate) fn update_plugin(ctx: PluginCtx, name: String) {
    let PluginCtx {
        token,
        prompt,
        version,
        slots,
        status,
        plugin_query,
        plugin_status,
        plugin_hits,
        plugin_info,
        plugin_updates,
        checking_updates,
        live_plugins,
        installed_plugins,
        clients,
        registry_frames,
    } = ctx;

    let token_value = token.get_untracked();
    plugin_status.set(format!("updating {name}…"));
    spawn_local(async move {
        let body = serde_json::json!({"name": name.clone()});
        match post_json::<Value>("/v1/plugins/update", &token_value, &body).await {
            Ok(value) => {
                let ok = value["ok"].as_bool().unwrap_or(false);
                let version = value["version"].as_str().unwrap_or_default().to_owned();
                if ok {
                    plugin_status.set(if version.is_empty() {
                        format!("updated {name}")
                    } else {
                        format!("updated {name} to v{version}")
                    });
                } else {
                    plugin_status.set(format!(
                        "update failed: {}",
                        value["output"].as_str().unwrap_or_default()
                    ));
                }
                plugin_updates.update(|map| {
                    map.remove(&name);
                });
                refresh_plugin_views(
                    token_value.clone(),
                    live_plugins,
                    clients,
                    registry_frames,
                    slots,
                );
                if let Ok(installed) =
                    get_json::<InstalledResponse>("/v1/plugins/installed", &token_value).await
                {
                    installed_plugins.set(installed.plugins);
                }
            }
            Err(error) => plugin_status.set(format!("update error: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn write_review(ctx: PluginCtx, name: String) {
    let PluginCtx {
        token,
        prompt,
        version,
        slots,
        status,
        plugin_query,
        plugin_status,
        plugin_hits,
        plugin_info,
        plugin_updates,
        checking_updates,
        live_plugins,
        installed_plugins,
        clients,
        registry_frames,
    } = ctx;

    let rating = js_sys::eval("window.prompt('Rating 1-5', '5')")
        .ok()
        .and_then(|value| value.as_string())
        .and_then(|value| value.trim().parse::<u8>().ok());
    let Some(rating) = rating.filter(|rating| (1..=5).contains(rating)) else {
        return;
    };
    let text = js_sys::eval("window.prompt('Review (optional)', '')")
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default();
    let token_value = token.get_untracked();
    spawn_local(async move {
        let body = serde_json::json!({"name": name, "rating": rating, "text": text});
        if let Ok(request) = with_auth(
            gloo_net::http::Request::post("/v1/plugins/review"),
            &token_value,
        )
        .header("Content-Type", "application/json")
        .body(body.to_string())
        {
            let _ = request.send().await;
            plugin_status.set("review saved".into());
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn plugin_action(ctx: PluginCtx, path: &'static str, body: serde_json::Value) {
    let PluginCtx {
        token,
        prompt,
        version,
        slots,
        status,
        plugin_query,
        plugin_status,
        plugin_hits,
        plugin_info,
        plugin_updates,
        checking_updates,
        live_plugins,
        installed_plugins,
        clients,
        registry_frames,
    } = ctx;

    let token_value = token.get_untracked();
    plugin_status.set("working…".into());
    spawn_local(async move {
        let request = with_auth(gloo_net::http::Request::post(path), &token_value)
            .header("Content-Type", "application/json")
            .body(body.to_string());
        match request {
            Ok(request) => match request.send().await {
                Ok(response) if response.ok() => {
                    plugin_status.set("done".into());
                    refresh_plugin_views(
                        token_value.clone(),
                        live_plugins,
                        clients,
                        registry_frames,
                        slots,
                    );
                }
                Ok(response) => {
                    plugin_status.set(format!("failed: HTTP {}", response.status()));
                }
                Err(error) => plugin_status.set(format!("failed: {error}")),
            },
            Err(error) => plugin_status.set(format!("failed: {error}")),
        }
    });
}

#[allow(unused_variables)]
pub(crate) fn search_plugins(ctx: PluginCtx) {
    let PluginCtx {
        token,
        prompt,
        version,
        slots,
        status,
        plugin_query,
        plugin_status,
        plugin_hits,
        plugin_info,
        plugin_updates,
        checking_updates,
        live_plugins,
        installed_plugins,
        clients,
        registry_frames,
    } = ctx;

    let query = plugin_query.get_untracked();
    if query.trim().is_empty() {
        return;
    }
    let token_value = token.get_untracked();
    plugin_status.set("searching…".into());
    spawn_local(async move {
        let url = format!(
            "/v1/plugins/search?q={}",
            js_sys::encode_uri_component(&query)
        );
        match get_json::<PackagesResponse>(&url, &token_value).await {
            Ok(data) => {
                let count = data.packages.len();
                plugin_hits.set(data.packages);
                plugin_status.set(format!("{count} package(s)"));
            }
            Err(error) => plugin_status.set(format!("error: {error}")),
        }
    });
}
