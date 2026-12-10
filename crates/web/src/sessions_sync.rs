//! Session refresh: one GET burst for sessions, health, providers, the plugin
//! catalog/ratings/reviews/clients and tools, applied to the shell signals.
//!
//! Extracted from the shell root; the two side effects it triggers (host-state
//! broadcast and panel opening) arrive as closures.

use leptos::prelude::*;
use wasm_bindgen_futures::spawn_local;

use crate::ui::api::*;
use crate::ui::health::{HealthSignals, apply_health};
use crate::ui::net::*;
use crate::ui::slots::*;

#[derive(Clone, Copy)]
pub(crate) struct RefreshCtx {
    pub(crate) token: RwSignal<String>,
    pub(crate) status: RwSignal<String>,
    pub(crate) sessions: RwSignal<Vec<SessionSummary>>,
    pub(crate) active_model: RwSignal<ActiveModel>,
    pub(crate) providers: RwSignal<Vec<ProviderInfo>>,
    pub(crate) installed_plugins: RwSignal<Vec<InstalledPlugin>>,
    pub(crate) featured: RwSignal<Vec<PackageHit>>,
    pub(crate) ratings: RwSignal<std::collections::BTreeMap<String, u8>>,
    pub(crate) reviews: RwSignal<std::collections::BTreeMap<String, ReviewSummary>>,
    pub(crate) clients: RwSignal<Vec<ClientHalfInfo>>,
    pub(crate) registry_frames: RwSignal<Vec<String>>,
    pub(crate) slots: RwSignal<Vec<ClientSlot>>,
    pub(crate) pending_panel: RwSignal<Option<String>>,
    pub(crate) live_plugins: RwSignal<Vec<LivePlugin>>,
    pub(crate) tools: RwSignal<Vec<ToolInfo>>,
    pub(crate) plugin_status: RwSignal<String>,
    pub(crate) health_signals: HealthSignals,
}

pub(crate) fn refresh(
    ctx: RefreshCtx,
    broadcast_host_state: impl Fn() + 'static,
    open_panel: impl Fn(ClientHalfInfo) + 'static,
) {
    let RefreshCtx {
        token,
        status,
        sessions,
        active_model,
        providers,
        installed_plugins,
        featured,
        ratings,
        reviews,
        clients,
        registry_frames,
        slots,
        pending_panel,
        live_plugins,
        tools,
        plugin_status,
        health_signals,
    } = ctx;
    let value = token.get_untracked();
    if !value.is_empty() {
        store_token(&value);
    }
    let status = status;
    spawn_local(async move {
        match get_json::<SessionsResponse>("/v1/sessions", &value).await {
            Ok(data) => {
                sessions.set(data.sessions);
                broadcast_host_state();
                if let Ok(health) = get_json::<HealthResponse>("/v1/health", &value).await {
                    apply_health(health, health_signals);
                }
                if let Ok(data) =
                    get_json::<ProvidersResponse>("/v1/config/providers", &value).await
                {
                    active_model.set(data.active);
                    providers.set(data.providers);
                }
                if let Ok(installed) =
                    get_json::<InstalledResponse>("/v1/plugins/installed", &value).await
                {
                    installed_plugins.set(installed.plugins);
                }
                if let Ok(catalog) =
                    get_json::<PackagesResponse>("/v1/plugins/catalog", &value).await
                {
                    featured.set(catalog.packages);
                }
                if let Ok(data) = get_json::<RatingsResponse>("/v1/plugins/ratings", &value).await {
                    ratings.set(data.ratings);
                }
                if let Ok(data) = get_json::<ReviewsResponse>("/v1/plugins/reviews", &value).await {
                    reviews.set(data.plugins);
                }
                if let Ok(list) = get_json::<ClientsResponse>("/v1/plugins/clients", &value).await {
                    let halves = list.clients;
                    apply_clients(clients, registry_frames, slots, halves.clone());
                    if let Some(name) = pending_panel.get_untracked()
                        && let Some(half) = halves.iter().find(|half| half.name == name).cloned()
                    {
                        pending_panel.set(None);
                        open_panel(half);
                    }
                }
                if let Ok(list) =
                    get_json::<PluginStatusResponse>("/v1/plugins/status", &value).await
                {
                    live_plugins.set(list.plugins);
                }
                match get_json::<ToolsResponse>("/v1/tools", &value).await {
                    Ok(list) => tools.set(list.tools),
                    Err(error) => plugin_status.set(format!("tools: {error}")),
                }
                status.set("connected".into());
            }
            Err(error) => status.set(format!("error: {error}")),
        }
    });
}
