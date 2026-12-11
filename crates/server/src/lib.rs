#![forbid(unsafe_code)]
//! HTTP/SSE server and embedded web UI.

use std::collections::HashMap;
use std::io::IsTerminal;
use std::net::SocketAddr;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::sync::RwLock;
use std::time::{Duration, Instant, UNIX_EPOCH};

mod auth;
mod config_forms;
mod fs_api;
mod models_api;
mod plugin_control;
mod plugin_market;
mod plugin_proxy;
mod plugin_registry;
mod plugin_web;
mod sessions_api;
mod turn_api;
mod turn_runtime;
mod web_assets;

use turn_runtime::Runtime;
mod settings_api;

use plugin_web::{AssetGrant, HostGrant};

use auth::RateLimit;
pub(crate) use auth::{authorize, authorize_service};
pub(crate) use settings_api::{read_user_config, search_settings};
mod skills_bridge;

pub use skills_bridge::{SidecarSkills, refresh_plugin_skills};

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::middleware;
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use dshr_agent::PermissionMode;
use dshr_core::DshrError;
use dshr_llm::LlmProvider;
use dshr_session_jsonl::SessionStore;
use dshr_tools::ToolRegistry;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex, broadcast};
use tokio_util::sync::CancellationToken;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tower_http::trace::TraceLayer;

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub bind: SocketAddr,
    pub token: String,
    pub workspace: PathBuf,
    pub mode: PermissionMode,
    pub system_prompt: String,
    pub max_steps: usize,
    pub max_tokens: u32,
    pub output_limit: usize,
    /// Requests per minute per bearer token; 0 disables the limiter.
    pub rate_limit_per_min: u32,
    /// Generate an LLM title for a session on its first turn.
    pub auto_title: bool,
    /// Home directory used by plugin install endpoints.
    pub home: PathBuf,
    /// Active profile used by plugin install endpoints.
    pub profile: String,
    /// Cordis plugins at startup (name, enabled).
    pub cordis_plugins: Vec<(String, bool)>,
    /// Live plugin supervisor; `None` in tests and one-shot embeddings.
    pub plugins: Option<Arc<dshr_cordis::CordisManager>>,
    /// Allow plugin host routes (C1) when the server binds a non-loopback
    /// address. Off by default: those routes are unauthenticated (like DSH), so
    /// a LAN-exposed server would publish them to the network.
    pub allow_plugin_routes_lan: bool,
    /// Allow `eval`/`new Function` in plugin host frames (`--allow-unsafe-eval`).
    /// Off by default: the CSP keeps `script-src` without `'unsafe-eval'`, so a
    /// bundle that needs it fails closed. Enabling it weakens only the sandboxed
    /// plugin frame, never the shell; the flag is logged at startup.
    pub allow_unsafe_eval: bool,
    /// Per-run secret for the C1.1 internal session-snapshot bridge. `None`
    /// disables the endpoint (tests/embeddings); `serve` generates one and
    /// publishes it to Cordis sidecars through `<home>/cordis/host.json`.
    pub internal_token: Option<String>,
    /// WASM plugin hot-reload manager.
    pub wasm: Option<Arc<dshr_wasm::WasmManager>>,
    /// UI language (`ru`/`en`) from `ui.language`, served so the web UI can
    /// pick its labels without a second round-trip.
    pub language: String,
}

/// How long a warm session list is served without re-reading the store.
const SESSION_LIST_TTL: Duration = Duration::from_secs(2);

/// Metadata-only session list cache. `publish_session`/`create_session` update
/// one entry after a turn, so the Web UI's post-turn refresh does not rescan
/// every journal.
struct SessionListCache {
    loaded_at: Instant,
    summaries: Vec<dshr_session::SessionSummary>,
}

/// Rebuilds the live provider from `config.yaml`, `models.yaml` and
/// `credentials.json`.
///
/// The CLI owns `provider_router`, so the server receives a closure instead of
/// depending on the CLI crate. Returning `Err` keeps the old provider alive and
/// surfaces the message to the Settings page; the files stay written.
pub type Reloader = Arc<dyn Fn() -> Result<Arc<dyn LlmProvider>, String> + Send + Sync>;

/// Result of applying a settings write to the running provider.
#[derive(Debug, Clone)]
pub(crate) struct ApplyReport {
    pub applied: bool,
    pub active_provider: String,
    pub apply_error: Option<String>,
}

#[derive(Clone)]
pub struct AppState {
    config: Arc<ServerConfig>,
    /// The provider is a replaceable slot: a turn snapshots one `Arc`, a new
    /// turn sees whatever the last successful reload installed.
    provider: Arc<RwLock<Arc<dyn LlmProvider>>>,
    reloader: Option<Reloader>,
    /// Serializes reloads: the settings writes themselves stay revision-fenced.
    settings: Arc<Mutex<()>>,
    /// Models-page feed: `providers` snapshots and `apply_error` diagnostics.
    provider_events: broadcast::Sender<Value>,
    /// Per-process cookie value for the loopback web shell. It is independent
    /// of the bearer token so an arbitrary `--token` never goes into a header.
    session_cookie: String,
    tools: Arc<ToolRegistry>,
    store: Arc<SessionStore>,
    sessions: Arc<Mutex<Option<SessionListCache>>>,
    runtimes: Arc<Mutex<HashMap<String, Arc<Runtime>>>>,
    rate_limit: Arc<RateLimit>,
    /// Capabilities that let one sandboxed frame read one plugin package.
    assets: Arc<std::sync::Mutex<HashMap<String, AssetGrant>>>,
    /// Short-lived capabilities that let a host frame be fetched without the
    /// bearer token in its URL (the shell's `nav=1` hand-off).
    host_caps: Arc<std::sync::Mutex<HashMap<String, HostGrant>>>,
    /// C5.3 live session feed: every session summary update is broadcast here,
    /// so plugin host halves keep `sessions` current without polling.
    feed: broadcast::Sender<Value>,
    /// Live agents of this server process, bridged to Cordis sidecars through
    /// `/v1/internal/agents` (round 121).
    agents: Arc<dshr_core::AgentRegistry>,
}

impl AppState {
    /// Live agent registry of this server (bridged to plugin host halves).
    #[must_use]
    pub fn agents(&self) -> &Arc<dshr_core::AgentRegistry> {
        &self.agents
    }

    /// Tool registry serving this server (plugin commands are `cmd__*` tools).
    #[must_use]
    pub fn tools(&self) -> &Arc<ToolRegistry> {
        &self.tools
    }

    #[must_use]
    pub fn new(
        config: ServerConfig,
        provider: Arc<dyn LlmProvider>,
        tools: Arc<ToolRegistry>,
        store: Arc<SessionStore>,
    ) -> Self {
        let rate_limit_per_min = config.rate_limit_per_min;
        let agents = Arc::new(dshr_core::AgentRegistry::new());
        // The stored Brave key applies to the running server without a restart.
        let (search_key, search_base) = search_settings(&config.home);
        if search_key.is_some() {
            tools.register(dshr_tools::WebSearchTool::new(
                search_key,
                search_base
                    .unwrap_or_else(|| "https://api.search.brave.com/res/v1/web/search".to_owned()),
            ));
        }
        Self {
            agents,
            config: Arc::new(config),
            provider: Arc::new(RwLock::new(provider)),
            reloader: None,
            settings: Arc::new(Mutex::new(())),
            provider_events: broadcast::channel(64).0,
            session_cookie: uuid::Uuid::new_v4().simple().to_string(),
            tools,
            store,
            sessions: Arc::new(Mutex::new(None)),
            runtimes: Arc::new(Mutex::new(HashMap::new())),
            rate_limit: Arc::new(RateLimit::new(rate_limit_per_min)),
            assets: Arc::new(std::sync::Mutex::new(HashMap::new())),
            host_caps: Arc::new(std::sync::Mutex::new(HashMap::new())),
            feed: broadcast::channel(256).0,
        }
    }

    /// The provider a new turn should use.
    ///
    /// A caller clones the `Arc` under a short read-lock, so an in-flight turn
    /// keeps the adapter it started with while the next turn can pick up a
    /// reloaded one.
    #[must_use]
    pub fn provider(&self) -> Arc<dyn LlmProvider> {
        self.provider
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Installs the reloader `serve` uses for settings writes and the poller.
    pub fn set_reloader(&mut self, reloader: Reloader) {
        self.reloader = Some(reloader);
    }

    /// Rebuilds the provider outside the async executor and swaps it in.
    ///
    /// The caller must hold [`Self::settings_lock`] so two reloads cannot swap
    /// in opposite order; settings files remain revision-fenced.
    pub(crate) async fn reload_provider(&self) -> Result<Arc<dyn LlmProvider>, String> {
        let Some(reloader) = self.reloader.clone() else {
            // Callers that construct `AppState` directly (tests, embeddings)
            // own the provider; there is nothing to rebuild.
            return Ok(self.provider());
        };
        let provider = tokio::task::spawn_blocking(move || reloader())
            .await
            .map_err(|error| format!("provider reload task: {error}"))??;
        *self
            .provider
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::clone(&provider);
        Ok(provider)
    }

    /// Drops a session runtime after its directory is deleted, so a later
    /// turn cannot reuse approval/cancel state tied to the old id.
    pub(crate) async fn forget_runtime(&self, id: &str) {
        self.runtimes.lock().await.remove(id);
    }

    pub(crate) async fn settings_lock(&self) -> tokio::sync::OwnedMutexGuard<()> {
        Arc::clone(&self.settings).lock_owned().await
    }

    pub(crate) fn broadcast_provider_event(&self, event: Value) {
        // No subscribers is the normal case when the Settings tab is closed.
        let _ = self.provider_events.send(event);
    }

    /// Watches the three settings files for external edits.
    ///
    /// `serve` starts this only when a reloader exists and
    /// `DSHR_SETTINGS_POLL_MS` is not `0`. The interval is deliberately coarse:
    /// the feed is a convenience, not a filesystem journal.
    pub fn spawn_settings_watch(&self, interval: Duration) {
        if self.reloader.is_none() {
            return;
        }
        let state = self.clone();
        let home = state.config.home.clone();
        tokio::spawn(async move {
            let mut seen = settings_fingerprint(&home);
            let mut ticker = tokio::time::interval(interval.max(Duration::from_millis(10)));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            // The first tick is immediate; the snapshot was taken just above.
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let next = settings_fingerprint(&home);
                if next == seen {
                    continue;
                }
                seen = next;
                models_api::apply_settings(&state).await;
            }
        });
    }

    /// Session summaries from the warm cache, or one metadata-only scan.
    async fn session_summaries(&self) -> dshr_core::Result<Vec<dshr_session::SessionSummary>> {
        {
            let cache = self.sessions.lock().await;
            if let Some(cache) = cache.as_ref()
                && cache.loaded_at.elapsed() < SESSION_LIST_TTL
            {
                return Ok(cache.summaries.clone());
            }
        }
        let store = Arc::clone(&self.store);
        let summaries = tokio::task::spawn_blocking(move || store.list())
            .await
            .map_err(|error| DshrError::config(format!("session list task: {error}")))?
            .map_err(|error| DshrError::config(error.to_string()))?;
        let mut cache = self.sessions.lock().await;
        *cache = Some(SessionListCache {
            loaded_at: Instant::now(),
            summaries: summaries.clone(),
        });
        Ok(summaries)
    }

    /// Drops one entry from the warm session list after a delete.
    async fn forget_session_summary(&self, id: &str) {
        let mut cache = self.sessions.lock().await;
        if let Some(cache) = cache.as_mut() {
            cache.summaries.retain(|summary| summary.id.as_str() != id);
        }
    }

    /// Updates one cached entry after a create/turn/title, if the list is warm.
    async fn cache_session(&self, summary: dshr_session::SessionSummary) {
        let mut cache = self.sessions.lock().await;
        let Some(cache) = cache.as_mut() else {
            return;
        };
        if let Some(existing) = cache
            .summaries
            .iter_mut()
            .find(|existing| existing.id == summary.id)
        {
            *existing = summary;
        } else {
            cache.summaries.push(summary);
        }
        cache
            .summaries
            .sort_by(|left, right| right.created_at.cmp(&left.created_at));
        cache.loaded_at = Instant::now();
    }

    async fn runtime(&self, id: &str) -> Arc<Runtime> {
        /// Idle runtimes beyond this many sessions are dropped; a busy one is
        /// never evicted (its cancel token and approval waiters are live).
        const MAX_IDLE_RUNTIMES: usize = 64;
        let mut runtimes = self.runtimes.lock().await;
        if runtimes.len() > MAX_IDLE_RUNTIMES {
            runtimes.retain(|_, runtime| runtime.busy.load(std::sync::atomic::Ordering::SeqCst));
        }
        Arc::clone(
            runtimes
                .entry(id.to_owned())
                .or_insert_with(|| Arc::new(Runtime::new())),
        )
    }
}

/// `mtime` and length of one settings file; missing files share a stamp.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct FileStamp {
    modified: u128,
    len: u64,
}

fn file_stamp(path: &FsPath) -> FileStamp {
    let Ok(metadata) = std::fs::metadata(path) else {
        return FileStamp::default();
    };
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |duration| duration.as_nanos());
    FileStamp {
        modified,
        len: metadata.len(),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct SettingsFingerprint {
    config: FileStamp,
    models: FileStamp,
    credentials: FileStamp,
}

fn settings_fingerprint(home: &FsPath) -> SettingsFingerprint {
    SettingsFingerprint {
        config: file_stamp(&home.join("config.yaml")),
        models: file_stamp(&dshr_config::models::ModelsDocument::path(home)),
        credentials: file_stamp(&dshr_config::credentials::CredentialsDocument::path(home)),
    }
}

fn settings_poll_interval() -> Duration {
    let millis = std::env::var("DSHR_SETTINGS_POLL_MS")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(2_000);
    Duration::from_millis(millis)
}

/// CORS for the shell and the sandboxed plugin frames: an opaque origin
/// (`null`) and loopback pages may read answers, a foreign website may not.
/// Non-browser clients send no `Origin` and are unaffected. The old
/// `CorsLayer::permissive()` answered `*` to everyone, which let any page read
/// loopback plugin routes.
fn shell_cors() -> CorsLayer {
    CorsLayer::new()
        .allow_origin(AllowOrigin::predicate(|origin, _parts| {
            let Ok(value) = origin.to_str() else {
                return false;
            };
            value == "null"
                || value == "http://127.0.0.1"
                || value.starts_with("http://127.0.0.1:")
                || value == "http://localhost"
                || value.starts_with("http://localhost:")
                || value == "http://[::1]"
                || value.starts_with("http://[::1]:")
        }))
        .allow_methods(Any)
        .allow_headers(Any)
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(web_assets::index))
        .route("/dshr-web-ui.js", get(web_assets::web_js))
        .route("/dshr-web-ui_bg.wasm", get(web_assets::web_wasm))
        .route("/style.css", get(web_assets::style_css))
        .route("/tokens.css", get(web_assets::tokens_css))
        .route("/layout.css", get(web_assets::layout_css))
        .route("/chat.css", get(web_assets::chat_css))
        .route("/composer.css", get(web_assets::composer_css))
        .route("/settings.css", get(web_assets::settings_css))
        .route("/openapi.json", get(web_assets::openapi))
        .route("/manifest.webmanifest", get(web_assets::manifest))
        .route("/icon-192.png", get(web_assets::icon_192))
        .route("/icon-512.png", get(web_assets::icon_512))
        .route("/v1/health", get(health))
        .route("/v1/tools", get(list_tools))
        .route(
            "/v1/config/model",
            get(settings_api::get_model_config).post(settings_api::set_model_config),
        )
        .route(
            "/v1/config/search",
            get(settings_api::get_search_config).post(settings_api::set_search_config),
        )
        .route(
            "/v1/config/ui",
            get(settings_api::get_ui_config).post(settings_api::set_ui_config),
        )
        .route("/v1/config/providers", get(models_api::get_providers))
        .route(
            "/v1/config/providers/events",
            get(sessions_api::provider_events_feed),
        )
        .route(
            "/v1/config/providers/discover",
            post(models_api::discover_provider),
        )
        .route(
            "/v1/config/providers/welcome",
            post(models_api::acknowledge_welcome),
        )
        .route(
            "/v1/credentials/describe",
            post(models_api::describe_credentials),
        )
        .route(
            "/v1/credentials/{reference}",
            put(models_api::store_credential).delete(models_api::delete_credential),
        )
        .route(
            "/v1/config/providers/{id}",
            put(models_api::put_provider).delete(models_api::delete_provider),
        )
        .route("/v1/plugins/search", get(plugin_market::search_plugins))
        .route("/v1/plugins/info", get(plugin_registry::plugin_info))
        .route("/v1/plugins/catalog", get(plugin_market::plugin_catalog))
        .route(
            "/v1/plugins/catalog/{name}",
            get(plugin_market::plugin_catalog_entry),
        )
        .route("/v1/plugins/ratings", get(plugin_market::plugin_ratings))
        .route("/v1/plugins/rate", post(plugin_market::rate_plugin))
        .route("/v1/plugins/reviews", get(plugin_market::plugin_reviews))
        .route("/v1/plugins/review", post(plugin_market::add_review))
        .route("/v1/plugins/install", post(plugin_registry::install_plugin))
        .route(
            "/v1/plugins/installed",
            get(plugin_registry::installed_plugins),
        )
        .route("/v1/plugins/status", get(plugin_control::plugin_status))
        .route(
            "/v1/plugin-settings",
            get(plugin_control::plugin_settings).post(plugin_control::update_plugin_settings),
        )
        .route("/v1/plugins/reload", post(plugin_control::reload_plugins))
        .route("/v1/plugins/clients", get(plugin_registry::plugin_clients))
        .route(
            "/v1/plugins/{name}/client.js",
            get(plugin_registry::plugin_client_bundle),
        )
        .route(
            "/v1/plugins/{name}/host",
            get(plugin_web::plugin_client_host),
        )
        .route("/v1/runtime/{file}", get(plugin_web::shared_runtime))
        .route(
            "/v1/config-forms/{entry}",
            get(config_forms::read_config_form).post(config_forms::mutate_config_form),
        )
        .route(
            "/v1/internal/session-snapshot",
            get(sessions_api::internal_session_snapshot),
        )
        .route(
            "/v1/internal/session-events",
            get(sessions_api::internal_session_events),
        )
        .route("/v1/internal/agents", get(sessions_api::internal_agents))
        .route("/v1/commands", get(list_commands))
        .route("/v1/commands/{name}", post(run_command))
        .fallback(plugin_proxy::plugin_http_proxy)
        .route(
            "/v1/plugins/{name}/asset/{capability}/{*path}",
            get(plugin_web::plugin_client_asset),
        )
        .route("/v1/plugins/toggle", post(plugin_registry::toggle_plugin))
        .route("/v1/plugins/remove", post(plugin_registry::remove_plugin))
        .route("/v1/plugins/update", post(plugin_registry::update_plugin))
        .route("/v1/plugins/updates", get(plugin_registry::plugin_updates))
        .route("/v1/desktop/update", get(settings_api::desktop_update))
        .route("/v1/workspace/file", get(fs_api::workspace_file))
        .route("/v1/fs/dirs", get(fs_api::list_dirs))
        .route(
            "/v1/sessions",
            get(sessions_api::list_sessions).post(sessions_api::create_session),
        )
        .route(
            "/v1/sessions/{id}",
            get(sessions_api::get_session)
                .patch(sessions_api::rename_session)
                .delete(sessions_api::delete_session),
        )
        .route(
            "/v1/sessions/{id}/export",
            get(sessions_api::export_session),
        )
        .route(
            "/v1/sessions/{id}/turns",
            post(turn_api::start_turn).layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route(
            "/v1/sessions/{id}/permission",
            get(turn_api::session_permission).put(turn_api::set_session_permission),
        )
        .route(
            "/v1/sessions/{id}/queue",
            get(turn_api::get_session_queue)
                .put(turn_api::set_session_queue)
                .layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route(
            "/v1/sessions/{id}/queue/drain",
            post(turn_api::drain_session_queue),
        )
        .route("/v1/sessions/events", get(sessions_api::session_feed))
        .route("/v1/sessions/{id}/events", get(turn_api::session_events))
        .route("/v1/sessions/{id}/cancel", post(turn_api::cancel_turn))
        .route(
            "/v1/sessions/{id}/approvals/{approval_id}",
            post(turn_api::resolve_approval),
        )
        .route(
            "/v1/sessions/{id}/questions/{question_id}",
            post(turn_api::resolve_question),
        )
        .route("/v1/rpc", post(turn_api::rpc))
        .layer(shell_cors())
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth::rate_limit,
        ))
        .with_state(state)
}

pub async fn serve(
    config: ServerConfig,
    provider: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    store: Arc<SessionStore>,
) -> Result<(), String> {
    serve_with_reloader(config, provider, None, tools, store).await
}

/// [`serve`] with live settings application.
///
/// `reloader` rebuilds the provider after a Models write or an external file
/// change; `DSHR_SETTINGS_POLL_MS` controls the poller (default 2000 ms,
/// `0` disables). Without a reloader the server keeps the startup provider,
/// which is what tests and embeddings want.
pub async fn serve_with_reloader(
    mut config: ServerConfig,
    provider: Arc<dyn LlmProvider>,
    reloader: Option<Reloader>,
    tools: Arc<ToolRegistry>,
    store: Arc<SessionStore>,
) -> Result<(), String> {
    let bind = config.bind;
    let token = config.token.clone();
    if config.internal_token.is_none() {
        config.internal_token = Some(uuid::Uuid::new_v4().to_string());
    }
    let internal_token = config.internal_token.clone().unwrap_or_default();
    let mut state = AppState::new(config, provider, tools, store);
    if let Some(reloader) = reloader {
        state.set_reloader(reloader);
        let interval = settings_poll_interval();
        if !interval.is_zero() {
            state.spawn_settings_watch(interval);
        }
    }
    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|error| format!("bind {bind}: {error}"))?;
    let address = listener.local_addr().map_err(|error| error.to_string())?;
    plugin_web::write_host_bridge(&state.config.home, &address, &internal_token);
    println!("dshr server listening on http://{address}");
    if std::io::stdout().is_terminal() {
        println!("token: {token}");
    } else {
        println!("token: <hidden; pass --token or read it from your config>");
    }
    axum::serve(listener, router(state))
        .await
        .map_err(|error| error.to_string())
}

async fn list_tools(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let tools: Vec<Value> = state
        .tools
        .definitions()
        .into_iter()
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "input_schema": tool.input_schema
            })
        })
        .collect();
    Ok(Json(json!({"tools": tools})))
}

/// Plugin commands exposed by Cordis sidecars (`cmd__<plugin>__<name>` tools).
async fn list_commands(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let commands: Vec<Value> = state
        .tools
        .definitions()
        .into_iter()
        .filter(|tool| tool.name.starts_with("cmd__"))
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "input_schema": tool.input_schema,
            })
        })
        .collect();
    Ok(Json(json!({ "commands": commands })))
}

#[derive(Debug, Deserialize)]
struct CommandRequest {
    #[serde(default)]
    args: String,
    #[serde(default)]
    session_id: Option<String>,
}

/// Runs one plugin command; the sidecar executes the plugin handler.
async fn run_command(
    State(state): State<AppState>,
    Path(name): Path<String>,
    headers: HeaderMap,
    Json(body): Json<CommandRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !name.starts_with("cmd__") {
        return Err(StatusCode::BAD_REQUEST);
    }
    let tool = state.tools.get(&name).ok_or(StatusCode::NOT_FOUND)?;
    let session_id = match body.session_id {
        Some(ref value) => value.parse().map_err(|_| StatusCode::BAD_REQUEST)?,
        None => dshr_core::SessionId::new(),
    };
    let ctx = dshr_tools::ToolCtx {
        cwd: state.config.workspace.clone(),
        session_id,
        output_limit: state.config.output_limit,
        spill_dir: state.config.workspace.join(".dshr/spills"),
        cancel: CancellationToken::new(),
        prompt: None,
    };
    let outcome = tool
        .execute(&ctx, json!({ "args": body.args }))
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({
        "output": outcome.content,
        "is_error": outcome.is_error,
        "files": outcome.files,
    })))
}

/// Round 121: live agent tree for a plugin host half.
///
/// Only metadata is exposed (ids, parentage, session, model, start time); a
/// plugin learns that an agent exists, not what it is working on.
fn valid_plugin_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "@/_.-".contains(ch))
}

fn valid_package_name(name: &str) -> bool {
    let name = name.strip_prefix('@').unwrap_or(name);
    let (scope, package) = name.split_once('/').unwrap_or(("", name));
    let valid = |value: &str| {
        !value.is_empty()
            && value.len() <= 100
            && value
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
    };
    if name.contains('/') {
        valid(scope) && valid(package)
    } else {
        valid(package)
    }
}

fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push_str("%20"),
            other => out.push_str(&format!("%{other:02X}")),
        }
    }
    out
}

async fn health(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let config = read_user_config(&state.config.home);
    // The Desktop shell sets the marker on the server it spawns: its own
    // Settings window owns the account/key surface, so the web onboarding and
    // welcome notice stay out of the way.
    let desktop =
        std::env::var("DSHR_DESKTOP").is_ok_and(|value| !value.is_empty() && value != "0");
    let credential_onboarding = config["ui"]["credential_onboarding"]
        .as_bool()
        .unwrap_or(true);
    // Read `ui.language` live: Settings writes it without restarting the
    // server, and the next handshake (or reload) must see the new value.
    let language = config["ui"]["language"]
        .as_str()
        .unwrap_or(&state.config.language);
    // The handshake stays public for the initial page, but the local identity
    // (absolute paths, profile) is only for an authenticated caller: a LAN
    // client must not learn the filesystem layout from /v1/health.
    let authorized = authorize(&state, &headers, None).is_ok();
    let mut body = json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "language": language,
        "desktop": desktop,
        "credential_onboarding": credential_onboarding,
        // The new-session default lives in the user layer like the language, so
        // the shell applies it on the next handshake without a restart.
        "default_preset": config["ui"]["default_preset"].as_str().unwrap_or("coding"),
        "enter_to_send": config["ui"]["enter_to_send"].as_bool().unwrap_or(true),
        "permission_mode": state.config.mode.key(),
        // Opt-in frame CSP relaxation; the shell never gets it.
        "unsafe_eval": state.config.allow_unsafe_eval,
    });
    if authorized {
        // The Account section is the local identity of this dshr home; dshr has
        // no cloud account, so these are the fields it can honestly report.
        body["home"] = json!(state.config.home.display().to_string());
        body["workspace"] = json!(state.config.workspace.display().to_string());
        body["profile"] = json!(&state.config.profile);
        body["license"] = json!(env!("CARGO_PKG_LICENSE"));
    }
    Json(body)
}

fn not_found(error: DshrError) -> StatusCode {
    match error.kind() {
        dshr_core::ErrorKind::NotFound => StatusCode::NOT_FOUND,
        dshr_core::ErrorKind::InvalidInput | dshr_core::ErrorKind::Config => {
            StatusCode::BAD_REQUEST
        }
        dshr_core::ErrorKind::Io => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

/// The web shell. A loopback server drops an HttpOnly session cookie so the
/// local browser (and the desktop webview) can talk to the API without the
/// generated token; a LAN bind keeps the bearer requirement and sets no cookie.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::turn_runtime::{BroadcastObserver, HttpApprover, ServerEvent};
    use axum::http::header;
    use dshr_agent::{AgentObserver, ApprovalRequest, Approver};
    use std::sync::atomic::AtomicU64;
    use tokio::sync::oneshot;

    #[test]
    fn tool_end_event_carries_content() {
        let value = serde_json::to_value(ServerEvent::ToolEnd {
            name: "read".into(),
            ok: true,
            content: "hello".into(),
        })
        .expect("json");
        assert_eq!(value["type"], "tool_end");
        assert_eq!(value["name"], "read");
        assert_eq!(value["content"], "hello");
    }

    #[tokio::test]
    async fn question_observer_waits_for_the_answer() {
        let (tx, mut receiver) = broadcast::channel(8);
        let questions = Arc::new(Mutex::new(HashMap::new()));
        let counter = Arc::new(AtomicU64::new(1));
        let observer = BroadcastObserver {
            tx,
            questions: Arc::clone(&questions),
            counter,
        };
        let pending = tokio::spawn(async move {
            observer
                .on_question("Which file?", &["a.rs".to_owned(), "b.rs".to_owned()])
                .await
        });
        let event = receiver.recv().await.expect("event");
        let ServerEvent::Question {
            id,
            question,
            options,
        } = event
        else {
            panic!("expected a question event");
        };
        assert_eq!(question, "Which file?");
        assert_eq!(options, vec!["a.rs", "b.rs"]);
        questions
            .lock()
            .await
            .remove(&id)
            .expect("question")
            .send("a.rs".to_owned())
            .expect("answer");
        assert_eq!(pending.await.expect("task"), Some("a.rs".to_owned()));
    }
    #[test]
    fn a_session_runs_in_its_recorded_folder() {
        let fallback = std::path::PathBuf::from("/fallback");
        let recorded = tempfile::tempdir().expect("recorded folder");
        let mut header = dshr_session::SessionHeader {
            version: 1,
            id: dshr_core::SessionId::new(),
            created_at: "2026-12-09T00:00:00Z".into(),
            provider: "deepseek".into(),
            model: "deepseek-flash".into(),
            // A real absolute directory: `/tmp` is not absolute on Windows.
            cwd: recorded.path().display().to_string(),
            title: None,
            preset: None,
            access: None,
        };
        let session = dshr_session::Session::empty(header.clone(), std::env::temp_dir());
        assert_eq!(
            turn_api::session_workspace(&session, &fallback),
            recorded.path().to_path_buf()
        );
        header.cwd = "/definitely/missing/folder".into();
        let missing = dshr_session::Session::empty(header, std::env::temp_dir());
        assert_eq!(turn_api::session_workspace(&missing, &fallback), fallback);
    }

    fn capability_state() -> AppState {
        let dir =
            std::env::temp_dir().join(format!("dshr-server-cap-{}", uuid::Uuid::new_v4().simple()));
        let provider = Arc::new(dshr_llm_mock::ScriptedProvider::new("test", Vec::new()));
        AppState::new(
            ServerConfig {
                bind: "127.0.0.1:0".parse().expect("addr"),
                token: "token".into(),
                workspace: dir.clone(),
                mode: PermissionMode::WorkspaceWrite,
                system_prompt: String::new(),
                max_steps: 1,
                max_tokens: 16,
                output_limit: 1024,
                rate_limit_per_min: 0,
                auto_title: false,
                home: dir.clone(),
                profile: "default".into(),
                cordis_plugins: Vec::new(),
                plugins: None,
                allow_plugin_routes_lan: false,
                allow_unsafe_eval: false,
                internal_token: None,
                wasm: None,
                language: "ru".into(),
            },
            provider,
            Arc::new(ToolRegistry::new()),
            Arc::new(SessionStore::new(dir.join("sessions"))),
        )
    }

    #[test]
    fn capability_is_scoped_to_one_plugin_and_expires() {
        let state = capability_state();
        let capability = plugin_web::grant_assets(&state, "demo");

        assert!(plugin_web::capability_granted(&state, "demo", &capability));
        // Scope: another plugin cannot use the capability.
        assert!(!plugin_web::capability_granted(
            &state,
            "other",
            &capability
        ));
        // Malformed and unknown capabilities fail closed.
        assert!(!plugin_web::capability_granted(&state, "demo", "short"));
        assert!(!plugin_web::capability_granted(
            &state,
            "demo",
            &"0".repeat(32)
        ));

        // Expiry: a grant in the past is rejected and pruned.
        {
            let mut grants = state.assets.lock().expect("assets");
            grants.get_mut(&capability).expect("grant").expires =
                Instant::now() - Duration::from_secs(1);
        }
        assert!(!plugin_web::capability_granted(&state, "demo", &capability));
        assert!(state.assets.lock().expect("assets").is_empty());
    }

    #[test]
    fn host_header_cannot_inject_into_the_asset_csp() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            axum::http::HeaderValue::from_static("evil.test; script-src *"),
        );
        let origin = plugin_web::request_origin(&headers);
        assert_eq!(origin, "http://127.0.0.1");
        let csp = plugin_web::asset_host_csp(&origin, false);
        assert!(!csp.contains("script-src *"), "{csp}");
        assert!(
            csp.contains("script-src 'unsafe-inline' http://127.0.0.1"),
            "{csp}"
        );

        // A normal host is kept, and only http/https schemes are honoured.
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            axum::http::HeaderValue::from_static("127.0.0.1:8080"),
        );
        headers.insert(
            "x-forwarded-proto",
            axum::http::HeaderValue::from_static("javascript"),
        );
        assert_eq!(
            plugin_web::request_origin(&headers),
            "http://127.0.0.1:8080"
        );
    }

    #[tokio::test]
    async fn cancel_clears_every_pending_question() {
        let runtime = Runtime::new();
        let (sender, receiver) = oneshot::channel::<String>();
        runtime
            .questions
            .lock()
            .await
            .insert("question_1".into(), sender);
        assert_eq!(turn_api::clear_pending_questions(&runtime).await, 1);
        assert!(receiver.await.is_err());
        assert!(runtime.questions.lock().await.is_empty());
    }

    /// Switching to Full access mid-turn releases a parked approval instead of
    /// leaving the running turn blocked on a dialog the new policy would skip.
    #[tokio::test]
    async fn full_access_releases_pending_approvals() {
        let runtime = Runtime::new();
        let (sender, receiver) = oneshot::channel::<bool>();
        runtime
            .approvals
            .lock()
            .await
            .insert("approval_1".into(), sender);
        turn_api::approve_pending(&runtime).await;
        assert!(receiver.await.expect("decision"));
        assert!(runtime.approvals.lock().await.is_empty());
    }

    /// A cancelled turn drops the approval future before the normal removal;
    /// the RAII slot must still clean the map (no stale approve-able id).
    #[tokio::test]
    async fn dropping_a_pending_http_approval_removes_its_slot() {
        let runtime = Runtime::new();
        let approver = HttpApprover {
            tx: runtime.tx.clone(),
            approvals: Arc::clone(&runtime.approvals),
            counter: Arc::clone(&runtime.approval_counter),
        };
        let mut approval = Box::pin(approver.approve(ApprovalRequest {
            tool: "bash".into(),
            summary: "echo hi".into(),
            input: json!({"command": "echo hi"}),
            reason: "test".into(),
        }));
        tokio::select! {
            _ = &mut approval => panic!("approval completed without a decision"),
            _ = tokio::task::yield_now() => {}
        }
        assert!(!runtime.approvals.lock().await.is_empty());
        drop(approval);
        tokio::task::yield_now().await;
        assert!(runtime.approvals.lock().await.is_empty());
    }

    /// AGT-08: a cancel request must resolve every waiter, so the HTTP
    /// approver cannot leave the turn blocked on a UI that already cancelled.
    #[tokio::test]
    async fn cancel_denies_every_pending_approval() {
        let runtime = Runtime::new();
        let (first_tx, first_rx) = oneshot::channel();
        let (second_tx, second_rx) = oneshot::channel();
        {
            let mut approvals = runtime.approvals.lock().await;
            approvals.insert("appr_1".into(), first_tx);
            approvals.insert("appr_2".into(), second_tx);
        }
        assert_eq!(turn_api::deny_pending_approvals(&runtime).await, 2);
        assert_eq!(first_rx.await, Ok(false));
        assert_eq!(second_rx.await, Ok(false));
        assert!(runtime.approvals.lock().await.is_empty());
    }
}

#[cfg(test)]
mod queue_export_tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

    #[test]
    fn the_self_request_uses_the_bound_interface() {
        let host = |ip: std::net::IpAddr| turn_api::self_base_host(SocketAddr::new(ip, 8080));
        assert_eq!(
            host(Ipv4Addr::UNSPECIFIED.into()).as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(host(Ipv6Addr::UNSPECIFIED.into()).as_deref(), Some("[::1]"));
        assert_eq!(
            host(Ipv4Addr::LOCALHOST.into()).as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(host(Ipv6Addr::LOCALHOST.into()).as_deref(), Some("[::1]"));
        assert_eq!(
            host(Ipv4Addr::new(192, 168, 1, 5).into()).as_deref(),
            Some("192.168.1.5")
        );
        assert!(turn_api::self_base_host(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 0)).is_none());
    }

    #[test]
    fn export_clips_long_tool_output() {
        assert_eq!(sessions_api::clip_for_export("abcd", 4), "abcd");
        let clipped = sessions_api::clip_for_export(&"x".repeat(10), 4);
        assert!(clipped.starts_with("xxxx"), "{clipped}");
        assert!(clipped.ends_with("(truncated)"), "{clipped}");
    }
}
