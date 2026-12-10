#![forbid(unsafe_code)]
//! HTTP/SSE server and embedded web UI.

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::convert::Infallible;
use std::hash::{Hash, Hasher};
use std::net::SocketAddr;
use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;
use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, UNIX_EPOCH};

mod models_api;
mod skills_bridge;

pub use skills_bridge::{SidecarSkills, refresh_plugin_skills};

use async_trait::async_trait;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use base64::Engine as _;
use dshr_agent::{
    Agent, AgentConfig, AgentObserver, ApprovalPolicy, ApprovalRequest, Approver, NullObserver,
    PermissionMode, ReviewAudit, ReviewDecision, ReviewRecord, Reviewer, SubagentRunner,
    SubagentTool, ToolCallInfo, TurnPreset,
};
use dshr_cordis::SettingsError;
use dshr_cordis::client::{FrameMode, FrameSpec, PageRuntime};
use dshr_core::DshrError;
use dshr_llm::{
    ContentBlock, LlmProvider, Message, Request as LlmRequest, Role, StreamChunk, Usage,
};
use dshr_npm::{Packument, Registry, Requirement};
use dshr_sandbox::{NetworkMode, Sandbox, SandboxMode, SandboxPolicy};
use dshr_session_jsonl::SessionStore;
use dshr_tools::{BashTool, ToolOutcome, ToolRegistry, UserPrompt};
use futures_util::StreamExt;
use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, broadcast, oneshot};
use tokio_util::sync::CancellationToken;
use tower_http::cors::CorsLayer;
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
    /// C5.3 live session feed: every session summary update is broadcast here,
    /// so plugin host halves keep `sessions` current without polling.
    feed: broadcast::Sender<Value>,
    /// Live agents of this server process, bridged to Cordis sidecars through
    /// `/v1/internal/agents` (round 121).
    agents: Arc<dshr_core::AgentRegistry>,
}

/// Time-limited read capability over a plugin's package files.
struct AssetGrant {
    plugin: String,
    expires: Instant,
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
        let mut runtimes = self.runtimes.lock().await;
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

struct Runtime {
    tx: broadcast::Sender<ServerEvent>,
    cancel: Mutex<Option<CancellationToken>>,
    approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    approval_counter: Arc<AtomicU64>,
    questions: Arc<Mutex<HashMap<String, oneshot::Sender<String>>>>,
    question_counter: Arc<AtomicU64>,
    busy: AtomicBool,
    /// One self-POST drain at a time; the busy flag flips only when that
    /// request reaches start_turn, which leaves a small race window.
    draining: AtomicBool,
    /// Last preset/access chosen for this session; a turn without explicit
    /// fields inherits them, so a reload or a second client keeps the mode.
    preset: Mutex<Option<TurnPreset>>,
    access: Mutex<Option<PermissionMode>>,
    /// Sync mirror of `access` for the agent's per-tool-call policy reader:
    /// changing access mid-turn must take effect without waiting for the next
    /// `start_turn` snapshot.
    live_access: Arc<RwLock<Option<PermissionMode>>>,
}

impl Runtime {
    fn new() -> Self {
        let (tx, _) = broadcast::channel(512);
        Self {
            tx,
            cancel: Mutex::new(None),
            approvals: Arc::new(Mutex::new(HashMap::new())),
            approval_counter: Arc::new(AtomicU64::new(1)),
            questions: Arc::new(Mutex::new(HashMap::new())),
            question_counter: Arc::new(AtomicU64::new(1)),
            busy: AtomicBool::new(false),
            draining: AtomicBool::new(false),
            preset: Mutex::new(None),
            access: Mutex::new(None),
            live_access: Arc::new(RwLock::new(None)),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerEvent {
    Text {
        text: String,
    },
    ToolStart {
        name: String,
        summary: String,
        /// Tool input as JSON, so the UI can render a diff preview for
        /// `edit`/`write`/`apply_patch` without re-reading the session log.
        #[serde(default)]
        input: String,
    },
    ToolEnd {
        name: String,
        ok: bool,
        content: String,
    },
    Approval {
        id: String,
        tool: String,
        summary: String,
        reason: String,
    },
    /// One `auto_review` decision: the reviewer replaced the human approver.
    Review {
        tool: String,
        summary: String,
        allow: bool,
        reason: String,
    },
    Question {
        id: String,
        question: String,
        options: Vec<String>,
    },
    /// The persisted follow-up queue changed (a queued turn was started or
    /// restored); the shell re-reads it instead of guessing.
    Queue {
        session_id: String,
        queued: usize,
    },
    /// A server-started (queued) turn began: the shell appends the user node it
    /// never saw a local send for.
    TurnStarted {
        prompt: String,
        images: Vec<String>,
    },
    Done {
        session_id: String,
        text: String,
        usage: Usage,
        steps: usize,
        tool_calls: usize,
    },
    Cancelled {
        session_id: String,
    },
    Error {
        message: String,
    },
}

struct BroadcastObserver {
    tx: broadcast::Sender<ServerEvent>,
    questions: Arc<Mutex<HashMap<String, oneshot::Sender<String>>>>,
    counter: Arc<AtomicU64>,
}

struct HttpPrompt {
    tx: broadcast::Sender<ServerEvent>,
    questions: Arc<Mutex<HashMap<String, oneshot::Sender<String>>>>,
    counter: Arc<AtomicU64>,
}

#[async_trait]
impl dshr_tools::UserPrompt for HttpPrompt {
    async fn ask(&self, question: &str, options: &[String]) -> Option<String> {
        let id = format!("q_{}", self.counter.fetch_add(1, Ordering::SeqCst));
        let (respond, answer) = oneshot::channel();
        self.questions.lock().await.insert(id.clone(), respond);
        let _ = self.tx.send(ServerEvent::Question {
            id: id.clone(),
            question: question.to_owned(),
            options: options.to_vec(),
        });
        let answer = tokio::time::timeout(Duration::from_secs(300), answer)
            .await
            .ok()
            .and_then(Result::ok);
        self.questions.lock().await.remove(&id);
        answer
    }
}

#[async_trait]
impl AgentObserver for BroadcastObserver {
    async fn on_text(&self, text: &str) {
        let _ = self.tx.send(ServerEvent::Text {
            text: text.to_owned(),
        });
    }

    async fn on_tool_start(&self, call: &ToolCallInfo) {
        let summary = call.input.to_string();
        let _ = self.tx.send(ServerEvent::ToolStart {
            name: call.name.clone(),
            summary: summary.chars().take(160).collect(),
            input: summary.chars().take(4000).collect(),
        });
    }

    async fn on_tool_end(&self, call: &ToolCallInfo, outcome: &ToolOutcome) {
        let _ = self.tx.send(ServerEvent::ToolEnd {
            name: call.name.clone(),
            ok: !outcome.is_error,
            content: outcome.content.chars().take(2000).collect(),
        });
    }

    async fn on_question(&self, question: &str, options: &[String]) -> Option<String> {
        HttpPrompt {
            tx: self.tx.clone(),
            questions: Arc::clone(&self.questions),
            counter: Arc::clone(&self.counter),
        }
        .ask(question, options)
        .await
    }

    fn prompt(&self) -> Option<Arc<dyn dshr_tools::UserPrompt>> {
        Some(Arc::new(HttpPrompt {
            tx: self.tx.clone(),
            questions: Arc::clone(&self.questions),
            counter: Arc::clone(&self.counter),
        }))
    }
}

struct HttpApprover {
    tx: broadcast::Sender<ServerEvent>,
    approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    counter: Arc<AtomicU64>,
}

/// RAII slot for one pending HTTP approval.  The agent may drop the approval
/// future when the turn is cancelled; the normal removal after `answer.await`
/// then never runs, so the slot removes itself on drop (falling back to a
/// spawned cleanup if the async mutex is held elsewhere).
struct ApprovalSlot {
    approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    id: String,
}

impl Drop for ApprovalSlot {
    fn drop(&mut self) {
        if let Ok(mut approvals) = self.approvals.try_lock() {
            approvals.remove(&self.id);
            return;
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let approvals = Arc::clone(&self.approvals);
            let id = self.id.clone();
            handle.spawn(async move {
                approvals.lock().await.remove(&id);
            });
        }
    }
}

#[async_trait]
impl Approver for HttpApprover {
    async fn approve(&self, request: ApprovalRequest) -> bool {
        let id = format!("appr_{}", self.counter.fetch_add(1, Ordering::SeqCst));
        let (respond, answer) = oneshot::channel();
        let slot = ApprovalSlot {
            approvals: Arc::clone(&self.approvals),
            id: id.clone(),
        };
        self.approvals.lock().await.insert(id.clone(), respond);
        let _ = self.tx.send(ServerEvent::Approval {
            id,
            tool: request.tool,
            summary: request.summary,
            reason: request.reason,
        });
        let approved = answer.await.unwrap_or(false);
        drop(slot);
        approved
    }
}

/// System prompt of the `auto_review` reviewer: one short call per would-be
/// approval, strict JSON back, deny on anything ambiguous.
const REVIEW_TIMEOUT: Duration = Duration::from_secs(30);

const REVIEW_SYSTEM: &str = "You are the auto-review gate of a coding agent. \
Decide whether exactly one tool call may run without a human approval. \
Allow reads and ordinary edits inside the workspace. Deny destructive or \
irreversible shell commands (rm -rf, git reset --hard, force push), credential \
or secret access, network exfiltration and writes outside the workspace. \
Reply with only a JSON object: {\"decision\":\"allow\"|\"deny\",\"reason\":\"short reason\"}";

struct LlmReviewer {
    provider: Arc<dyn LlmProvider>,
}

impl LlmReviewer {
    fn new(provider: Arc<dyn LlmProvider>) -> Self {
        Self { provider }
    }
}

#[async_trait]
impl Reviewer for LlmReviewer {
    async fn review(&self, request: &ApprovalRequest) -> ReviewDecision {
        let input = request.input.to_string();
        let input = if input.chars().count() > 4000 {
            let head: String = input.chars().take(4000).collect();
            format!("{head}…")
        } else {
            input
        };
        let prompt = format!(
            "Tool: {}\nWhy it needs approval: {}\nSummary: {}\nInput JSON: {}",
            request.tool, request.reason, request.summary, input
        );
        let llm_request = LlmRequest {
            model: self.provider.model().to_owned(),
            system: Some(REVIEW_SYSTEM.to_owned()),
            messages: vec![Message::user(prompt)],
            max_tokens: 256,
            ..LlmRequest::default()
        };
        // A stalled provider must not hang the approval forever: fail closed
        // on timeout, like every other reviewer failure.
        let reviewed = tokio::time::timeout(REVIEW_TIMEOUT, async {
            let Ok(mut stream) = self
                .provider
                .stream(llm_request, CancellationToken::new())
                .await
            else {
                return ReviewDecision::deny("reviewer unavailable");
            };
            let mut text = String::new();
            while let Some(chunk) = stream.next().await {
                match chunk {
                    Ok(StreamChunk::TextDelta { text: delta }) => text.push_str(&delta),
                    Ok(StreamChunk::Done { .. }) => break,
                    Ok(_) => {}
                    Err(error) => {
                        return ReviewDecision::deny(format!("reviewer failed: {error}"));
                    }
                }
            }
            parse_review(&text)
        })
        .await;
        reviewed.unwrap_or_else(|_| ReviewDecision::deny("reviewer timed out"))
    }
}

/// Parses the reviewer reply; anything that is not an explicit allow denies.
fn parse_review(text: &str) -> ReviewDecision {
    let Some(start) = text.find('{') else {
        return ReviewDecision::deny("reviewer returned no JSON verdict");
    };
    let Some(end) = text.rfind('}') else {
        return ReviewDecision::deny("reviewer returned no JSON verdict");
    };
    let Ok(value) = serde_json::from_str::<Value>(&text[start..=end]) else {
        return ReviewDecision::deny("reviewer returned malformed JSON");
    };
    let decision = value["decision"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let reason = value["reason"]
        .as_str()
        .unwrap_or_default()
        .trim()
        .to_owned();
    match decision.as_str() {
        "allow" | "allowed" | "approve" | "approved" => {
            ReviewDecision::allow(if reason.is_empty() {
                "reviewer allowed".to_owned()
            } else {
                reason
            })
        }
        "deny" | "denied" | "reject" | "rejected" => ReviewDecision::deny(if reason.is_empty() {
            "reviewer denied".to_owned()
        } else {
            reason
        }),
        _ => ReviewDecision::deny(format!("reviewer returned an unknown verdict '{decision}'")),
    }
}

/// Durable audit: one JSON line per decision under `<home>/review-audit.jsonl`
/// plus the same record on the live session feed.
struct FileReviewAudit {
    path: PathBuf,
    session: String,
    tx: broadcast::Sender<ServerEvent>,
}

impl ReviewAudit for FileReviewAudit {
    fn record(&self, record: &ReviewRecord) {
        let entry = json!({
            "at": dshr_session::now_rfc3339(),
            "session": self.session,
            "tool": record.tool,
            "summary": record.summary,
            "allow": record.allow,
            "reason": record.reason,
        });
        let mut options = std::fs::OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        match options.open(&self.path) {
            Ok(mut file) => {
                use std::io::Write as _;
                if let Err(error) = writeln!(file, "{entry}") {
                    tracing::error!(path = %self.path.display(), %error, "review audit write failed");
                }
            }
            Err(error) => {
                tracing::error!(path = %self.path.display(), %error, "review audit open failed");
            }
        }
        let _ = self.tx.send(ServerEvent::Review {
            tool: record.tool.clone(),
            summary: record.summary.clone(),
            allow: record.allow,
            reason: record.reason.clone(),
        });
    }
}

struct RateLimit {
    limit: u32,
    buckets: std::sync::Mutex<HashMap<u64, Bucket>>,
}
struct Bucket {
    window: Instant,
    count: u32,
}

impl RateLimit {
    fn new(limit: u32) -> Self {
        Self {
            limit,
            buckets: std::sync::Mutex::new(HashMap::new()),
        }
    }

    fn allow(&self, key: &str) -> bool {
        if self.limit == 0 {
            return true;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut hasher);
        let key = hasher.finish();
        let now = Instant::now();
        let mut buckets = self.buckets.lock().expect("rate limiter poisoned");
        let bucket = buckets.entry(key).or_insert(Bucket {
            window: now,
            count: 0,
        });
        if now.duration_since(bucket.window) >= Duration::from_secs(60) {
            bucket.window = now;
            bucket.count = 0;
        }
        if bucket.count >= self.limit {
            return false;
        }
        bucket.count += 1;
        true
    }
}

async fn rate_limit(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if !path.starts_with("/v1/") || path == "/v1/health" || state.config.rate_limit_per_min == 0 {
        return next.run(request).await;
    }
    let headers = request.headers();
    let key = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .or_else(|| session_cookie(headers))
        .unwrap_or("anonymous");
    if state.rate_limit.allow(key) {
        next.run(request).await
    } else {
        (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, "60")],
            Json(json!({"error": "rate limit exceeded"})),
        )
            .into_response()
    }
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/", get(index))
        .route("/dshr-web-ui.js", get(web_js))
        .route("/dshr-web-ui_bg.wasm", get(web_wasm))
        .route("/style.css", get(style_css))
        .route("/tokens.css", get(tokens_css))
        .route("/layout.css", get(layout_css))
        .route("/chat.css", get(chat_css))
        .route("/composer.css", get(composer_css))
        .route("/settings.css", get(settings_css))
        .route("/openapi.json", get(openapi))
        .route("/manifest.webmanifest", get(manifest))
        .route("/icon-192.png", get(icon_192))
        .route("/icon-512.png", get(icon_512))
        .route("/v1/health", get(health))
        .route("/v1/tools", get(list_tools))
        .route(
            "/v1/config/model",
            get(get_model_config).post(set_model_config),
        )
        .route(
            "/v1/config/search",
            get(get_search_config).post(set_search_config),
        )
        .route("/v1/config/ui", get(get_ui_config).post(set_ui_config))
        .route("/v1/config/providers", get(models_api::get_providers))
        .route("/v1/config/providers/events", get(provider_events_feed))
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
        .route("/v1/plugins/search", get(search_plugins))
        .route("/v1/plugins/info", get(plugin_info))
        .route("/v1/plugins/catalog", get(plugin_catalog))
        .route("/v1/plugins/catalog/{name}", get(plugin_catalog_entry))
        .route("/v1/plugins/ratings", get(plugin_ratings))
        .route("/v1/plugins/rate", post(rate_plugin))
        .route("/v1/plugins/reviews", get(plugin_reviews))
        .route("/v1/plugins/review", post(add_review))
        .route("/v1/plugins/install", post(install_plugin))
        .route("/v1/plugins/installed", get(installed_plugins))
        .route("/v1/plugins/status", get(plugin_status))
        .route(
            "/v1/plugin-settings",
            get(plugin_settings).post(update_plugin_settings),
        )
        .route("/v1/plugins/reload", post(reload_plugins))
        .route("/v1/plugins/clients", get(plugin_clients))
        .route("/v1/plugins/{name}/client.js", get(plugin_client_bundle))
        .route("/v1/plugins/{name}/host", get(plugin_client_host))
        .route("/v1/runtime/{file}", get(shared_runtime))
        .route(
            "/v1/config-forms/{entry}",
            get(read_config_form).post(mutate_config_form),
        )
        .route(
            "/v1/internal/session-snapshot",
            get(internal_session_snapshot),
        )
        .route("/v1/internal/session-events", get(internal_session_events))
        .route("/v1/internal/agents", get(internal_agents))
        .route("/v1/commands", get(list_commands))
        .route("/v1/commands/{name}", post(run_command))
        .fallback(plugin_http_proxy)
        .route(
            "/v1/plugins/{name}/asset/{capability}/{*path}",
            get(plugin_client_asset),
        )
        .route("/v1/plugins/toggle", post(toggle_plugin))
        .route("/v1/plugins/remove", post(remove_plugin))
        .route("/v1/plugins/update", post(update_plugin))
        .route("/v1/plugins/updates", get(plugin_updates))
        .route("/v1/desktop/update", get(desktop_update))
        .route("/v1/workspace/file", get(workspace_file))
        .route("/v1/fs/dirs", get(list_dirs))
        .route("/v1/sessions", get(list_sessions).post(create_session))
        .route(
            "/v1/sessions/{id}",
            get(get_session)
                .patch(rename_session)
                .delete(delete_session),
        )
        .route("/v1/sessions/{id}/export", get(export_session))
        .route(
            "/v1/sessions/{id}/turns",
            post(start_turn).layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route(
            "/v1/sessions/{id}/permission",
            get(session_permission).put(set_session_permission),
        )
        .route(
            "/v1/sessions/{id}/queue",
            get(get_session_queue)
                .put(set_session_queue)
                .layer(DefaultBodyLimit::max(64 * 1024 * 1024)),
        )
        .route("/v1/sessions/{id}/queue/drain", post(drain_session_queue))
        .route("/v1/sessions/events", get(session_feed))
        .route("/v1/sessions/{id}/events", get(session_events))
        .route("/v1/sessions/{id}/cancel", post(cancel_turn))
        .route(
            "/v1/sessions/{id}/approvals/{approval_id}",
            post(resolve_approval),
        )
        .route(
            "/v1/sessions/{id}/questions/{question_id}",
            post(resolve_question),
        )
        .route("/v1/rpc", post(rpc))
        .layer(CorsLayer::permissive())
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn_with_state(state.clone(), rate_limit))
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
    write_host_bridge(&state.config.home, &address, &internal_token);
    println!("dshr server listening on http://{address}");
    println!("token: {token}");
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

#[derive(Debug, Deserialize)]
struct PluginSearch {
    q: String,
}

async fn search_plugins(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PluginSearch>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let text = percent_encode(query.q.trim());
    if text.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let url = format!("https://registry.npmjs.org/-/v1/search?text={text}&size=20");
    let response = reqwest::Client::new()
        .get(url)
        .header("User-Agent", "dshr-server")
        .send()
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    if !response.status().is_success() {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let value: Value = response.json().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    let objects: Vec<Value> = value["objects"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|object| {
            let package = &object["package"];
            Some(json!({
                "name": package["name"].as_str()?,
                "version": package["version"].as_str().unwrap_or(""),
                "description": package["description"].as_str().unwrap_or("")
            }))
        })
        .collect();
    Ok(Json(json!({"packages": objects})))
}

const PLUGIN_CATALOG: &str = include_str!("catalog.json");

async fn plugin_ratings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let ratings = load_ratings(&state.config.home);
    Ok(Json(json!({"ratings": ratings})))
}

#[derive(Debug, Deserialize)]
struct RatePlugin {
    name: String,
    rating: u8,
}

async fn rate_plugin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RatePlugin>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !valid_package_name(&body.name) || !(1..=5).contains(&body.rating) {
        return Err(StatusCode::BAD_REQUEST);
    }
    save_rating(&state.config.home, &body.name, body.rating)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Review {
    rating: u8,
    text: String,
    at: u64,
}

fn reviews_path(home: &std::path::Path) -> PathBuf {
    home.join("plugin-reviews.json")
}

fn load_reviews(home: &std::path::Path) -> BTreeMap<String, Vec<Review>> {
    std::fs::read_to_string(reviews_path(home))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_review(
    home: &std::path::Path,
    name: &str,
    rating: u8,
    text: &str,
) -> std::io::Result<(f64, usize)> {
    let mut reviews = load_reviews(home);
    reviews.entry(name.to_owned()).or_default().push(Review {
        rating,
        text: text.chars().take(2000).collect(),
        at: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0),
    });
    let json = serde_json::to_string_pretty(&reviews)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    std::fs::write(reviews_path(home), json)?;
    Ok(summarize(
        reviews.get(name).map(Vec::as_slice).unwrap_or_default(),
    ))
}

fn summarize(reviews: &[Review]) -> (f64, usize) {
    let count = reviews.len();
    if count == 0 {
        return (0.0, 0);
    }
    let total: u32 = reviews.iter().map(|review| u32::from(review.rating)).sum();
    (f64::from(total) / count as f64, count)
}

#[derive(Debug, Deserialize)]
struct ReviewsQuery {
    name: Option<String>,
}

async fn plugin_reviews(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ReviewsQuery>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let reviews = load_reviews(&state.config.home);
    if let Some(name) = query.name {
        if !valid_package_name(&name) {
            return Err(StatusCode::BAD_REQUEST);
        }
        let list = reviews.get(&name).cloned().unwrap_or_default();
        let (average, count) = summarize(&list);
        return Ok(Json(json!({
            "average": average,
            "count": count,
            "reviews": list
        })));
    }
    let mut plugins = serde_json::Map::new();
    for (name, list) in reviews {
        let (average, count) = summarize(&list);
        plugins.insert(
            name,
            json!({"average": average, "count": count, "reviews": list}),
        );
    }
    Ok(Json(json!({"plugins": plugins})))
}

#[derive(Debug, Deserialize)]
struct AddReview {
    name: String,
    rating: u8,
    #[serde(default)]
    text: String,
}

async fn add_review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<AddReview>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !valid_package_name(&body.name)
        || !(1..=5).contains(&body.rating)
        || body.text.chars().count() > 2000
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let (average, count) = save_review(&state.config.home, &body.name, body.rating, &body.text)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(
        json!({"ok": true, "average": average, "count": count}),
    ))
}

fn ratings_path(home: &std::path::Path) -> PathBuf {
    home.join("plugin-ratings.json")
}

fn load_ratings(home: &std::path::Path) -> BTreeMap<String, u8> {
    std::fs::read_to_string(ratings_path(home))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_rating(home: &std::path::Path, name: &str, rating: u8) -> std::io::Result<()> {
    let mut ratings = load_ratings(home);
    ratings.insert(name.to_owned(), rating);
    let text = serde_json::to_string_pretty(&ratings)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    std::fs::write(ratings_path(home), text)
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct CatalogEntry {
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    verified: bool,
}

impl CatalogEntry {
    fn matches(&self, query: &str) -> bool {
        let query = query.to_ascii_lowercase();
        self.name.to_ascii_lowercase().contains(&query)
            || self.description.to_ascii_lowercase().contains(&query)
            || self.tags.iter().any(|tag| tag.contains(&query))
    }
}

fn catalog_entries() -> Vec<CatalogEntry> {
    serde_json::from_str(PLUGIN_CATALOG).unwrap_or_default()
}

fn catalog_categories(entries: &[CatalogEntry]) -> Vec<Value> {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for entry in entries {
        if !entry.category.is_empty() {
            *counts.entry(entry.category.as_str()).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .map(|(category, count)| json!({"name": category, "count": count}))
        .collect()
}

#[derive(Debug, Deserialize)]
struct CatalogQuery {
    q: Option<String>,
    category: Option<String>,
    limit: Option<usize>,
}

async fn plugin_catalog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<CatalogQuery>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let entries = catalog_entries();
    let categories = catalog_categories(&entries);
    let needle = query.q.unwrap_or_default();
    let category = query.category.unwrap_or_default();
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let mut packages: Vec<CatalogEntry> = entries
        .into_iter()
        .filter(|entry| needle.is_empty() || entry.matches(needle.trim()))
        .filter(|entry| category.is_empty() || entry.category == category)
        .collect();
    packages.truncate(limit);
    let total = packages.len();
    Ok(Json(json!({
        "packages": packages,
        "total": total,
        "categories": categories,
    })))
}

async fn plugin_catalog_entry(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !valid_package_name(&name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let Some(entry) = catalog_entries()
        .into_iter()
        .find(|entry| entry.name == name)
    else {
        return Err(StatusCode::NOT_FOUND);
    };
    let reviews = load_reviews(&state.config.home);
    let list = reviews.get(&name).cloned().unwrap_or_default();
    let (average, count) = summarize(&list);
    let ratings = load_ratings(&state.config.home);
    let installed = state
        .config
        .cordis_plugins
        .iter()
        .any(|(plugin, enabled)| plugin == &name && *enabled);
    Ok(Json(json!({
        "package": entry,
        "rating": ratings.get(&name).copied().unwrap_or(0),
        "reviews": {"average": average, "count": count},
        "installed": installed,
    })))
}

/// Provider routes the CLI can build; the settings screen may only pick one.
const PROVIDER_ROUTES: [&str; 6] = [
    "deepseek",
    "deepseek-account",
    "deepseek-official",
    "openai",
    "openai-compatible",
    "routerai",
];

fn user_config_path(home: &std::path::Path) -> PathBuf {
    home.join("config.yaml")
}

pub(crate) fn read_user_config(home: &std::path::Path) -> Value {
    std::fs::read_to_string(user_config_path(home))
        .ok()
        .and_then(|text| serde_saphyr::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn write_user_config(home: &std::path::Path, value: &Value) -> std::io::Result<()> {
    std::fs::create_dir_all(home)?;
    let path = user_config_path(home);
    let text =
        serde_saphyr::to_string(value).map_err(|error| std::io::Error::other(error.to_string()))?;
    // Write through a sibling temp file so a reader never sees a partial config.
    let temp = path.with_extension("yaml.tmp");
    std::fs::write(&temp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&temp, &path)?;
    Ok(())
}

fn valid_model(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && !value
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
}

fn valid_base_url(value: &str) -> bool {
    value.len() <= 2048
        && (value.starts_with("https://") || value.starts_with("http://"))
        && !value.chars().any(char::is_whitespace)
}

/// Rejects a level the selected model does not declare.
///
/// The profile is the only place that knows which levels a model offers, so a
/// model it does not describe can only be checked against the tool-wide level
/// list. Refusing here means an unsupported level never reaches a restart that
/// would fail to start the server.
fn validate_reasoning_level(
    document: &dshr_config::ModelsDocument,
    provider: &str,
    model: &str,
    level: &str,
) -> Result<(), StatusCode> {
    let Some(entry) = document
        .providers
        .get(provider)
        .and_then(|profile| profile.models.iter().find(|entry| entry.id == model))
    else {
        return if dshr_config::REASONING_LEVELS.contains(&level) {
            Ok(())
        } else {
            Err(StatusCode::BAD_REQUEST)
        };
    };
    entry
        .reasoning_effort_value(Some(level))
        .map(|_| ())
        .map_err(|_| StatusCode::BAD_REQUEST)
}

async fn get_model_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let config = read_user_config(&state.config.home);
    let base_url = config["model"]["base_url"].as_str().map(str::to_owned);
    // `provider` is the route persisted in the user layer (editable); the live
    // process may run another one, e.g. the replay provider behind a cassette.
    let configured = config["model"]["provider"].as_str().unwrap_or_default();
    let provider = if PROVIDER_ROUTES.contains(&configured) {
        configured
    } else {
        ""
    };
    // The stored level, not its wire value: `models.yaml` owns the mapping and
    // only `dshr serve` resolves it against the profile.
    let reasoning_effort = config["model"]["reasoning_effort"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned);
    let active = state.provider();
    Ok(Json(json!({
        "provider": provider,
        "active_provider": active.name(),
        "model": active.model(),
        "base_url": base_url,
        "reasoning_effort": reasoning_effort,
        "routes": PROVIDER_ROUTES,
        "note": "credentials are read from the environment; a route, model or key change applies without a restart",
    })))
}

#[derive(Debug, Deserialize)]
struct ModelConfigRequest {
    provider: String,
    model: String,
    #[serde(default)]
    base_url: Option<String>,
    /// Selected reasoning level, or absent/empty for the provider's default.
    #[serde(default)]
    reasoning_effort: Option<String>,
}

async fn set_model_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ModelConfigRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let document = dshr_config::ModelsDocument::load(&state.config.home)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // A catalog route is always selectable; a hand-declared one (or any route
    // with a stored profile) is selectable because the runtime can resolve it.
    if (!PROVIDER_ROUTES.contains(&body.provider.as_str())
        && !document.providers.contains_key(&body.provider))
        || !valid_model(&body.model)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    // A non-empty model list is the provider's contract: the active model must
    // be one of its rows, so a removed model cannot be activated by a stale page.
    if let Some(profile) = document.providers.get(&body.provider)
        && !profile.models.is_empty()
        && !profile.models.iter().any(|model| model.id == body.model)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if let Some(url) = body.base_url.as_deref()
        && !url.is_empty()
        && !valid_base_url(url)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let reasoning_effort = body
        .reasoning_effort
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    if let Some(level) = reasoning_effort.as_deref() {
        validate_reasoning_level(&document, &body.provider, &body.model, level)?;
    }
    let mut config = read_user_config(&state.config.home);
    let model = config["model"].as_object_mut();
    let model = match model {
        Some(model) => model,
        None => {
            config["model"] = json!({});
            config["model"].as_object_mut().expect("just inserted")
        }
    };
    model.insert("provider".into(), json!(body.provider));
    model.insert("name".into(), json!(body.model));
    match body.base_url.filter(|url| !url.is_empty()) {
        Some(url) => model.insert("base_url".into(), json!(url)),
        None => model.remove("base_url"),
    };
    match reasoning_effort {
        Some(level) => model.insert("reasoning_effort".into(), json!(level)),
        None => model.remove("reasoning_effort"),
    };
    write_user_config(&state.config.home, &config)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let apply = models_api::apply_settings(&state).await;
    Ok(Json(json!({
        "ok": true,
        // Kept for older clients; live reload means a restart is never needed.
        "restart_required": false,
        "applied": apply.applied,
        "active_provider": apply.active_provider,
        "apply_error": apply.apply_error,
        "provider": config["model"]["provider"],
        "model": config["model"]["name"],
        "reasoning_effort": config["model"]["reasoning_effort"],
    })))
}

/// Brave Search settings for the `web_search` tool. The environment wins over
/// the stored key, exactly like the provider from_env paths.
#[derive(Debug, Deserialize)]
struct SearchConfigRequest {
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
}

fn search_settings(home: &std::path::Path) -> (Option<String>, Option<String>) {
    let env_key = std::env::var("BRAVE_SEARCH_API_KEY")
        .ok()
        .filter(|value| !value.trim().is_empty());
    let config = read_user_config(home);
    let stored_key = config["search"]["api_key"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned);
    let stored_base = config["search"]["base_url"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .map(str::to_owned);
    (env_key.or(stored_key), stored_base)
}

fn mask_secret(value: &str) -> String {
    if value.is_empty() {
        String::new()
    } else if value.len() <= 8 {
        "•".repeat(value.len())
    } else {
        format!("{}…{}", &value[..4], &value[value.len() - 4..])
    }
}

async fn get_search_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let env_configured = std::env::var("BRAVE_SEARCH_API_KEY")
        .ok()
        .is_some_and(|value| !value.trim().is_empty());
    let config = read_user_config(&state.config.home);
    let stored = config["search"]["api_key"].as_str().unwrap_or_default();
    Ok(Json(json!({
        "configured": env_configured || !stored.trim().is_empty(),
        "source": if env_configured { "env" } else if !stored.trim().is_empty() { "config" } else { "" },
        "api_key_masked": mask_secret(stored),
        "base_url": config["search"]["base_url"].as_str().unwrap_or_default(),
        "env_override": env_configured,
    })))
}

async fn set_search_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SearchConfigRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let key = body.api_key.unwrap_or_default().trim().to_owned();
    if key.len() > 512 || key.chars().any(char::is_whitespace) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let base = body.base_url.unwrap_or_default().trim().to_owned();
    if !base.is_empty() && !valid_base_url(&base) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut config = read_user_config(&state.config.home);
    if !config.is_object() {
        config = json!({});
    }
    let search = config
        .as_object_mut()
        .expect("object")
        .entry("search")
        .or_insert_with(|| json!({}));
    let search = search.as_object_mut().ok_or(StatusCode::BAD_REQUEST)?;
    if key.is_empty() {
        search.remove("api_key");
    } else {
        search.insert("api_key".into(), json!(key));
    }
    if base.is_empty() {
        search.remove("base_url");
    } else {
        search.insert("base_url".into(), json!(base));
    }
    write_user_config(&state.config.home, &config)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let (key, base) = search_settings(&state.config.home);
    state.tools().register(dshr_tools::WebSearchTool::new(
        key,
        base.unwrap_or_else(|| "https://api.search.brave.com/res/v1/web/search".to_owned()),
    ));
    Ok(Json(json!({"ok": true})))
}

#[derive(Debug, Deserialize, Default)]
struct UiConfigRequest {
    language: Option<String>,
    credential_onboarding: Option<bool>,
    default_preset: Option<String>,
    enter_to_send: Option<bool>,
}

/// The General and Agent-presets sections read `ui.*` from the user layer; the
/// reply mirrors the same defaults the rest of the server applies.
async fn get_ui_config(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let config = read_user_config(&state.config.home);
    let ui = &config["ui"];
    Ok(Json(json!({
        "language": ui["language"].as_str().unwrap_or(&state.config.language),
        "credential_onboarding": ui["credential_onboarding"].as_bool().unwrap_or(true),
        "default_preset": ui["default_preset"].as_str().unwrap_or("coding"),
        "enter_to_send": ui["enter_to_send"].as_bool().unwrap_or(true),
    })))
}

/// Writes one or more `ui.*` fields through the user layer. The language and
/// preset are small closed sets; the onboarding flag stays additive so older
/// clients keep sending only the language.
async fn set_ui_config(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UiConfigRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if body.language.is_none()
        && body.credential_onboarding.is_none()
        && body.default_preset.is_none()
        && body.enter_to_send.is_none()
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    // Settings writes are read-modify-write; share the model settings lock so
    // two tabs cannot drop each other's fields.
    let _guard = state.settings_lock().await;
    let mut config = read_user_config(&state.config.home);
    if !config.is_object() {
        config = json!({});
    }
    let current = config["ui"]["language"]
        .as_str()
        .unwrap_or(&state.config.language)
        .to_owned();
    let current_preset = config["ui"]["default_preset"]
        .as_str()
        .unwrap_or("coding")
        .to_owned();
    let ui = config
        .as_object_mut()
        .expect("object")
        .entry("ui")
        .or_insert_with(|| json!({}));
    let ui = ui.as_object_mut().ok_or(StatusCode::BAD_REQUEST)?;
    let mut language = current;
    let mut default_preset = current_preset;
    if let Some(value) = body.language {
        let value = value.trim().to_ascii_lowercase();
        if value != "en" && value != "ru" {
            return Err(StatusCode::BAD_REQUEST);
        }
        ui.insert("language".into(), json!(value));
        language = value;
    }
    if let Some(flag) = body.credential_onboarding {
        ui.insert("credential_onboarding".into(), json!(flag));
    }
    if let Some(flag) = body.enter_to_send {
        ui.insert("enter_to_send".into(), json!(flag));
    }
    if let Some(value) = body.default_preset {
        let preset = TurnPreset::from_key(value.trim()).ok_or(StatusCode::BAD_REQUEST)?;
        ui.insert("default_preset".into(), json!(preset.key()));
        default_preset = preset.key().to_owned();
    }
    write_user_config(&state.config.home, &config)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({
        "ok": true,
        "language": language,
        "default_preset": default_preset,
    })))
}

/// Read-only view of the desktop shell's updater state. The desktop process
/// owns check/download/install; the web General only reports what it wrote to
/// `<home>/desktop-update-state.json`, so the two surfaces cannot disagree.
async fn desktop_update(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let status_path = state.config.home.join("desktop-update-state.json");
    let status = std::fs::read_to_string(&status_path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let channel = std::fs::read_to_string(state.config.home.join("desktop-update-channel"))
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| value == "stable" || value == "beta")
        .unwrap_or_else(|| "stable".to_owned());
    Ok(Json(json!({
        "available": status.is_some(),
        "channel": channel,
        "status": status,
    })))
}

#[derive(Debug, Deserialize)]
struct PluginInfoQuery {
    name: String,
}
async fn plugin_info(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PluginInfoQuery>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !valid_package_name(&query.name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let url = format!("https://registry.npmjs.org/{}", percent_encode(&query.name));
    let response = reqwest::Client::new()
        .get(url)
        .header("User-Agent", "dshr-server")
        .send()
        .await
        .map_err(|_| StatusCode::BAD_GATEWAY)?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Err(StatusCode::NOT_FOUND);
    }
    if !response.status().is_success() {
        return Err(StatusCode::BAD_GATEWAY);
    }
    let value: Value = response.json().await.map_err(|_| StatusCode::BAD_GATEWAY)?;
    let latest = value["dist-tags"]["latest"].as_str().unwrap_or("");
    let entry = &value["versions"][latest];
    Ok(Json(json!({
        "name": query.name,
        "version": latest,
        "description": entry["description"].as_str().or_else(|| value["description"].as_str()).unwrap_or(""),
        "homepage": entry["homepage"].as_str().or_else(|| value["homepage"].as_str()).unwrap_or(""),
        "repository": entry["repository"]["url"].as_str().unwrap_or("")
    })))
}

#[derive(Debug, Deserialize)]
struct InstallPlugin {
    name: String,
}

async fn install_plugin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<InstallPlugin>,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    if !valid_package_name(&body.name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let executable = std::env::current_exe().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let command = tokio::process::Command::new(executable)
        .args([
            "--home",
            &state.config.home.display().to_string(),
            "--profile",
            &state.config.profile,
            "plugin",
            "npm",
            "add",
            &body.name,
        ])
        .output();
    let output = tokio::time::timeout(Duration::from_secs(180), command)
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(Json(json!({
        "ok": output.status.success(),
        "output": text.chars().take(4000).collect::<String>()
    })))
}

async fn installed_plugins(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    // Prefer the live supervisor: it also knows plugins added or toggled while
    // the server was running (the config watcher reconciles them).
    let entries: Vec<(String, bool)> = match state.config.plugins.as_ref() {
        Some(manager) => manager
            .statuses()
            .into_iter()
            .map(|plugin| (plugin.name, plugin.enabled))
            .collect(),
        None => state.config.cordis_plugins.clone(),
    };
    let plugins: Vec<Value> = entries
        .into_iter()
        .map(|(name, enabled)| {
            installed_plugin_json(&state.config.home, &state.config.profile, &name, enabled)
        })
        .collect();
    Ok(Json(json!({"plugins": plugins})))
}

/// The installed view of one plugin: the wrapper manifest carries the npm
/// package name, and that package's own `package.json` carries the version.
/// File plugins have neither, so both fields stay null.
fn installed_plugin_json(
    home: &std::path::Path,
    profile: &str,
    name: &str,
    enabled: bool,
) -> Value {
    let manifest = plugin_manifest(home, profile, name);
    json!({
        "name": name,
        "enabled": enabled,
        "package": manifest.as_ref().map(|(package, _)| package.clone()),
        "version": manifest.map(|(_, version)| version),
    })
}

fn plugin_install_dir(
    home: &std::path::Path,
    profile: &str,
    name: &str,
) -> Option<std::path::PathBuf> {
    if name.is_empty()
        || name.starts_with('/')
        || name.contains('\\')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
    {
        return None;
    }
    let packages = home.join("cordis").join("packages");
    Some(if profile == "default" {
        packages.join(name)
    } else {
        packages.join(profile).join(name)
    })
}

/// Reads `(package, version)` from an npm-installed plugin: the wrapper
/// package.json lists exactly one dependency and the installed copy next to it
/// owns the concrete version.
fn plugin_manifest(home: &std::path::Path, profile: &str, name: &str) -> Option<(String, String)> {
    let dir = plugin_install_dir(home, profile, name)?;
    let body = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let value: Value = serde_json::from_str(&body).ok()?;
    let dependencies = value.get("dependencies")?.as_object()?;
    for package in dependencies.keys() {
        // The wrapper manifest is data, not a command: a crafted dependency key
        // must not walk out of node_modules.
        if !valid_package_name(package) {
            continue;
        }
        let manifest = dir.join("node_modules").join(package).join("package.json");
        let Ok(body) = std::fs::read_to_string(manifest) else {
            continue;
        };
        let Ok(value) = serde_json::from_str::<Value>(&body) else {
            continue;
        };
        if let Some(version) = value.get("version").and_then(Value::as_str) {
            return Some((package.clone(), version.to_owned()));
        }
    }
    None
}

fn plugin_configured(state: &AppState, name: &str) -> bool {
    read_user_config(&state.config.home)["plugins"]["cordis"]
        .as_array()
        .is_some_and(|list| {
            list.iter()
                .any(|plugin| plugin["name"].as_str() == Some(name))
        })
}

fn plugin_requirement(home: &std::path::Path, profile: &str, name: &str) -> Option<String> {
    let dir = plugin_install_dir(home, profile, name)?;
    let body = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let value: Value = serde_json::from_str(&body).ok()?;
    let (package, _) = plugin_manifest(home, profile, name)?;
    value["dependencies"][&package]
        .as_str()
        .map(ToOwned::to_owned)
}

/// The version `plugin npm update` would actually install: the newest one that
/// still satisfies the wrapper's range, not npm's `latest` dist-tag (a `^1.0.0`
/// plugin must not be offered a 2.0.0 update).
fn resolve_update(installed: &str, requirement: &str, packument: &Packument) -> Option<String> {
    let requirement = Requirement::parse(requirement);
    let meta = packument.resolve(&requirement).ok()?;
    let installed = Version::parse(installed).ok()?;
    (meta.version > installed).then(|| meta.version.to_string())
}

/// Installed plugins with the registry version their wrapper range resolves to.
/// Per-plugin registry failures stay local to that card.
async fn plugin_updates(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    let names: Vec<String> = match state.config.plugins.as_ref() {
        Some(manager) => manager
            .statuses()
            .into_iter()
            .map(|plugin| plugin.name)
            .collect(),
        None => state
            .config
            .cordis_plugins
            .iter()
            .map(|(name, _)| name.clone())
            .collect(),
    };
    let registry = Registry::for_home(&state.config.home);
    let mut plugins = Vec::new();
    for name in names {
        let Some((package, installed)) =
            plugin_manifest(&state.config.home, &state.config.profile, &name)
        else {
            continue;
        };
        let requirement = plugin_requirement(&state.config.home, &state.config.profile, &name)
            .unwrap_or_else(|| "latest".to_owned());
        let (latest, error) = match registry.packument(&package).await {
            Ok(packument) => (
                resolve_update(&installed, &requirement, &packument),
                String::new(),
            ),
            Err(error) => (None, error.to_string()),
        };
        let update_available = latest.is_some();
        plugins.push(json!({
            "name": name,
            "package": package,
            "installed": installed,
            "requirement": requirement,
            "latest": latest.clone().unwrap_or_else(|| installed.clone()),
            "update_available": update_available,
            "error": error,
        }));
    }
    Ok(Json(json!({"plugins": plugins})))
}

#[derive(Debug, Deserialize)]
struct UpdatePlugin {
    name: String,
}

/// Updates one plugin through the same resolver `plugin npm update` uses: it
/// keeps aliases intact, unlike re-installing the package name.
async fn update_plugin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpdatePlugin>,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    if !valid_plugin_name(&body.name)
        || plugin_install_dir(&state.config.home, &state.config.profile, &body.name).is_none()
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    if !plugin_configured(&state, &body.name) {
        return Err(StatusCode::NOT_FOUND);
    }
    let Json(mut value) = run_plugin_cli(&state, &["plugin", "npm", "update", &body.name]).await?;
    if let Some((package, version)) =
        plugin_manifest(&state.config.home, &state.config.profile, &body.name)
    {
        value["package"] = json!(package);
        value["version"] = json!(version);
    }
    Ok(Json(value))
}

#[derive(Debug, Deserialize)]
struct TogglePlugin {
    name: String,
    enabled: bool,
}

async fn toggle_plugin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<TogglePlugin>,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    if !valid_plugin_name(&body.name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let action = if body.enabled { "enable" } else { "disable" };
    run_plugin_cli(&state, &["plugin", "npm", action, &body.name]).await
}

#[derive(Debug, Deserialize)]
struct RemovePlugin {
    name: String,
}

async fn remove_plugin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<RemovePlugin>,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    if !valid_plugin_name(&body.name) {
        return Err(StatusCode::BAD_REQUEST);
    }
    run_plugin_cli(&state, &["plugin", "npm", "remove", &body.name]).await
}

/// C5.6a: the settings store behind `configForms`.
///
/// One JSON document per entry under `<home>/cordis/config-forms/<entry>.json`
/// (the directory plugin host halves already use), served with a numeric
/// revision so a stale form cannot overwrite a newer one.
/// Percent-encode one config-form entry the way `encodeURIComponent` does in
/// the sidecar and the web shell, so every writer addresses the same file.
///
/// Entry ids are plugin ids and may be scoped (`@scope/name`); the old
/// `[A-Za-z0-9._:-]` allowlist rejected them while the sidecar stored them under
/// an encoded name, so the browser relay could never reach the host half's
/// document. Encoding the whole id keeps `/` and `@` inside one safe filename
/// and makes traversal impossible without rejecting legitimate ids.
fn config_form_file_name(name: &str) -> Option<String> {
    if name.is_empty()
        || name.len() > 256
        || name.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let mut encoded = String::with_capacity(name.len());
    for byte in name.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if keep {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(format!("{encoded}.json"))
}

fn config_form_path(state: &AppState, entry: &str) -> Option<std::path::PathBuf> {
    let file = config_form_file_name(entry)?;
    Some(
        state
            .config
            .home
            .join("cordis")
            .join("config-forms")
            .join(file),
    )
}

fn read_config_form_document(path: &std::path::Path) -> (Value, u64) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (json!({}), 0);
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return (json!({}), 0);
    };
    // Host halves write `{value, revision}`; a bare object is a legacy form.
    if value.get("value").is_some() {
        // Older sidecars persisted the revision as a string; accept both so an
        // existing document keeps its fence instead of resetting to zero.
        let revision = value["revision"]
            .as_u64()
            .or_else(|| {
                value["revision"]
                    .as_str()
                    .and_then(|text| text.parse().ok())
            })
            .unwrap_or(0);
        (value["value"].clone(), revision)
    } else {
        (value, 0)
    }
}

fn config_form_snapshot(value: &Value, revision: u64) -> Value {
    json!({
        "status": "ready",
        "value": value,
        "base": {},
        "user": value,
        "revision": revision,
        "writable": true,
    })
}

fn write_config_form_document(
    path: &std::path::Path,
    value: &Value,
    revision: u64,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let document = json!({"value": value, "revision": revision});
    let temporary = path.with_extension("json.tmp");
    std::fs::write(
        &temporary,
        serde_json::to_vec_pretty(&document).unwrap_or_default(),
    )?;
    std::fs::rename(temporary, path)
}

async fn read_config_form(
    State(state): State<AppState>,
    Path(entry): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    let path = config_form_path(&state, &entry).ok_or(StatusCode::NOT_FOUND)?;
    let (value, revision) = read_config_form_document(&path);
    Ok(Json(config_form_snapshot(&value, revision)))
}

#[derive(Debug, Deserialize)]
struct ConfigFormMutate {
    #[serde(default)]
    ops: Vec<ConfigFormOp>,
    #[serde(default)]
    expected_revision: Option<u64>,
}

#[derive(Debug, Deserialize)]
struct ConfigFormOp {
    op: String,
    path: Value,
    #[serde(default)]
    value: Value,
}

fn config_form_segments(path: &Value) -> Option<Vec<String>> {
    let segments: Vec<String> = match path {
        Value::String(path) => path
            .split('.')
            .filter(|segment| !segment.is_empty())
            .map(str::to_owned)
            .collect(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part.as_str().map(str::to_owned))
            .collect(),
        _ => return None,
    };
    (!segments.is_empty()).then_some(segments)
}

fn apply_config_form_ops(value: &mut Value, ops: &[ConfigFormOp]) -> bool {
    for operation in ops {
        let Some(segments) = config_form_segments(&operation.path) else {
            return false;
        };
        let mut cursor = &mut *value;
        for segment in &segments[..segments.len() - 1] {
            if !cursor.is_object() {
                *cursor = json!({});
            }
            let object = cursor.as_object_mut().expect("object");
            cursor = object.entry(segment.clone()).or_insert_with(|| json!({}));
        }
        let last = segments.last().expect("segment");
        match operation.op.as_str() {
            "set" => {
                if !cursor.is_object() {
                    *cursor = json!({});
                }
                cursor
                    .as_object_mut()
                    .expect("object")
                    .insert(last.clone(), operation.value.clone());
            }
            "unset" => {
                if let Some(object) = cursor.as_object_mut() {
                    object.remove(last);
                }
            }
            _ => return false,
        }
    }
    true
}

/// Guard for the cross-process config-form writer lock (`<file>.lock`).
///
/// The sidecar host half and the server relay are two writers of one document;
/// without a shared lock a read-modify-write pair can lose an update even with
/// the revision field. The lock is a `create_new` sentinel: a contender waits,
/// then gives up with `503` rather than overwriting. A crashed writer leaves a
/// stale lock, which is an operator concern — age cannot distinguish a crash
/// from a paused writer, so the file is never removed automatically.
struct ConfigFormLock {
    path: std::path::PathBuf,
}

impl Drop for ConfigFormLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

async fn acquire_config_form_lock(path: &std::path::Path) -> Result<ConfigFormLock, StatusCode> {
    let lock_path = path.with_extension("json.lock");
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut file) => {
                use std::io::Write as _;
                let _ = write!(file, "{}", std::process::id());
                return Ok(ConfigFormLock { path: lock_path });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if Instant::now() >= deadline {
                    return Err(StatusCode::SERVICE_UNAVAILABLE);
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Err(_) => return Err(StatusCode::INTERNAL_SERVER_ERROR),
        }
    }
}

async fn mutate_config_form(
    State(state): State<AppState>,
    Path(entry): Path<String>,
    headers: HeaderMap,
    Json(body): Json<ConfigFormMutate>,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    let path = config_form_path(&state, &entry).ok_or(StatusCode::NOT_FOUND)?;
    // Read-modify-write must be serialized against the sidecar's direct write.
    let _lock = acquire_config_form_lock(&path).await?;
    let (mut value, revision) = read_config_form_document(&path);
    if let Some(expected) = body.expected_revision
        && expected != revision
    {
        return Err(StatusCode::CONFLICT);
    }
    if !apply_config_form_ops(&mut value, &body.ops) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let next = revision.saturating_add(1);
    write_config_form_document(&path, &value, next)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(config_form_snapshot(&value, next)))
}

/// Cordis plugin control: live status and hot reload.
///
/// Reloading restarts one sidecar (or all of them) and swaps its tools in the
/// serving registry; agent sessions that are already running pick up the new
/// generation on their next tool call, because they hold the same registry.
async fn plugin_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let plugins = state
        .config
        .plugins
        .as_ref()
        .map(|manager| manager.statuses())
        .unwrap_or_default();
    Ok(Json(json!({"plugins": plugins})))
}

/// Settings namespaces exposed by running plugins (C5.6c).
///
/// The web shell renders one generated page per namespace from this descriptor
/// set; secrets are already stripped by the sidecar, so the payload is safe to
/// hand to the page. Writes go back through [`update_plugin_settings`] with the
/// revision the page rendered.
async fn plugin_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let manager = state
        .config
        .plugins
        .as_ref()
        .ok_or(StatusCode::NOT_IMPLEMENTED)?;
    let namespaces = manager.settings_namespaces().await;
    Ok(Json(json!({"namespaces": namespaces})))
}

#[derive(Debug, Deserialize)]
struct UpdatePluginSettings {
    plugin: String,
    ns: String,
    #[serde(default)]
    patch: Value,
    /// Revision the page rendered; `None` writes without a fence (CLI/tests).
    #[serde(default)]
    revision: Option<u64>,
}

async fn update_plugin_settings(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<UpdatePluginSettings>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    authorize(&state, &headers, None)
        .map_err(|status| (status, Json(json!({"error": "unauthorized"}))))?;
    let manager = state.config.plugins.as_ref().ok_or((
        StatusCode::NOT_IMPLEMENTED,
        Json(json!({"error": "no plugin supervisor is attached to this server"})),
    ))?;
    match manager
        .update_settings(&body.plugin, &body.ns, body.patch, body.revision)
        .await
    {
        Ok(namespace) => Ok(Json(json!({"namespace": namespace}))),
        Err(SettingsError::UnknownPlugin(plugin)) => Err((
            StatusCode::NOT_FOUND,
            Json(json!({"error": format!("plugin '{plugin}' is not running")})),
        )),
        Err(SettingsError::UnknownNamespace(ns)) => Err((
            StatusCode::NOT_FOUND,
            Json(json!({"error": format!("settings namespace '{ns}' is not registered")})),
        )),
        Err(SettingsError::Revision(current)) => Err((
            StatusCode::CONFLICT,
            Json(json!({"error": "settings moved to a newer revision", "revision": current})),
        )),
        Err(SettingsError::Rejected(message)) => {
            Err((StatusCode::BAD_REQUEST, Json(json!({"error": message}))))
        }
        Err(SettingsError::Transport(message)) => {
            Err((StatusCode::BAD_GATEWAY, Json(json!({"error": message}))))
        }
    }
}

#[derive(Debug, Deserialize, Default)]
struct ReloadPlugins {
    #[serde(default)]
    name: Option<String>,
}

async fn reload_plugins(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<ReloadPlugins>,
) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    authorize(&state, &headers, None)
        .map_err(|status| (status, Json(json!({"error": "unauthorized"}))))?;
    if state.config.plugins.is_none() && state.config.wasm.is_none() {
        return Err((
            StatusCode::NOT_IMPLEMENTED,
            Json(json!({"error": "no plugin supervisor is attached to this server"})),
        ));
    }
    let errors = if let Some(manager) = state.config.plugins.as_ref() {
        match body.name.clone() {
            Some(name) => {
                if !valid_plugin_name(&name) {
                    return Err((
                        StatusCode::BAD_REQUEST,
                        Json(json!({"error": "invalid plugin name"})),
                    ));
                }
                match manager.reload(&name).await {
                    Ok(()) => Vec::new(),
                    Err(dshr_cordis::CordisError::NotConfigured(_)) => {
                        return Err((
                            StatusCode::NOT_FOUND,
                            Json(json!({"error": format!("plugin '{name}' is not configured")})),
                        ));
                    }
                    Err(error) => vec![json!({"plugin": name, "error": error.to_string()})],
                }
            }
            None => manager
                .reload_all()
                .await
                .into_iter()
                .map(|(plugin, error)| json!({"plugin": plugin, "error": error}))
                .collect(),
        }
    } else {
        Vec::new()
    };
    let wasm_tools = match state.config.wasm.as_ref() {
        Some(wasm) => wasm.sync().await,
        None => 0,
    };
    let status = if errors.is_empty() {
        StatusCode::OK
    } else {
        StatusCode::BAD_GATEWAY
    };
    let statuses = state
        .config
        .plugins
        .as_ref()
        .map(|manager| manager.statuses())
        .unwrap_or_default();
    let payload = json!({"plugins": statuses, "errors": errors, "wasm_tools": wasm_tools});
    if status == StatusCode::OK {
        Ok(Json(payload))
    } else {
        Err((status, Json(payload)))
    }
}

/// Client halves (`dsh.client`) of the configured plugins.
async fn plugin_clients(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let (clients, errors) = state
        .config
        .plugins
        .as_ref()
        .map(|manager| manager.client_halves())
        .unwrap_or_default();
    Ok(Json(json!({
        "clients": clients,
        "errors": errors.into_iter().map(|(plugin, error)| json!({"plugin": plugin, "error": error})).collect::<Vec<_>>()
    })))
}

/// Serves the plugin bundle for debugging; the host page inlines it instead.
async fn plugin_client_bundle(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, StatusCode> {
    authorize(&state, &headers, query.get("token").map(String::as_str))?;
    let manager = state.config.plugins.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    let half = manager
        .client_half(&name)
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let bytes = tokio::fs::read(&half.path)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "no-store"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

#[derive(Debug, Deserialize, Default)]
struct ClientHostQuery {
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    token: Option<String>,
    /// Opaque shell frame token echoed in every bridge message.
    #[serde(default)]
    frame: Option<String>,
    /// `registry` (default) or `slot`.
    #[serde(default)]
    mode: Option<String>,
    /// Slot name (DSH slot key) rendered by a slot frame.
    #[serde(default)]
    slot: Option<String>,
    /// Registration id rendered by a slot frame.
    #[serde(default)]
    id: Option<String>,
    /// URL-encoded JSON object handed to the slot render props.
    #[serde(default)]
    context: Option<String>,
    /// URL-encoded JSON object of shell render-site owner props (reference
    /// `renderSlot` owner share), passed through to the frame config.
    #[serde(default, rename = "ownerProps")]
    owner_props: Option<String>,
}

/// Maximum length of the URL-encoded JSON `context` a slot frame accepts.
const FRAME_CONTEXT_MAX_CHARS: usize = 4096;
/// Maximum length of the opaque frame token the shell echoes back.
const FRAME_TOKEN_MAX_CHARS: usize = 120;
/// Maximum length of a slot name or registration id.
const FRAME_NAME_MAX_CHARS: usize = 80;

fn host_query_error(message: impl Into<String>) -> (StatusCode, Json<Value>) {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": message.into() })),
    )
}

/// Validates the host-page query and builds the bridge's v1.2 frame config.
///
/// A missing `mode` means `registry` for backwards compatibility; slot frames
/// additionally need the slot name and registration id they render. `frame`,
/// `slot`, `id` and `context` are valid charset-wise whenever they are present
/// — a malformed shell URL should fail loudly instead of silently shrinking to
/// a registry frame. Only slot mode actually forwards the slot fields.
fn frame_spec(query: &ClientHostQuery) -> Result<FrameSpec, (StatusCode, Json<Value>)> {
    let mode = match query.mode.as_deref() {
        None => FrameMode::Registry,
        Some("registry") => FrameMode::Registry,
        Some("slot") => FrameMode::Slot,
        Some(other) => {
            return Err(host_query_error(format!(
                "invalid mode '{other}' (expected 'registry' or 'slot')"
            )));
        }
    };

    let frame = query.frame.as_deref().unwrap_or_default();
    if frame.chars().count() > FRAME_TOKEN_MAX_CHARS
        || !frame
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "._:-".contains(ch))
    {
        return Err(host_query_error(format!("invalid frame token '{frame}'")));
    }

    let slot = query.slot.as_deref().unwrap_or_default();
    if !slot.is_empty()
        && (slot.chars().count() > FRAME_NAME_MAX_CHARS
            || !slot
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "._-".contains(ch)))
    {
        return Err(host_query_error(format!("invalid slot name '{slot}'")));
    }

    let id = query.id.as_deref().unwrap_or_default();
    if !id.is_empty()
        && (id.chars().count() > FRAME_NAME_MAX_CHARS
            || !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "._:-".contains(ch)))
    {
        return Err(host_query_error(format!("invalid registration id '{id}'")));
    }

    let context = query.context.as_deref().unwrap_or_default();
    let owner_props = query.owner_props.as_deref().unwrap_or_default();
    if !owner_props.is_empty() {
        if owner_props.chars().count() > FRAME_CONTEXT_MAX_CHARS {
            return Err(host_query_error(format!(
                "ownerProps is larger than {FRAME_CONTEXT_MAX_CHARS} characters"
            )));
        }
        if !matches!(
            serde_json::from_str::<Value>(owner_props),
            Ok(Value::Object(_))
        ) {
            return Err(host_query_error("ownerProps must be a JSON object"));
        }
    }
    if !context.is_empty() {
        if context.chars().count() > FRAME_CONTEXT_MAX_CHARS {
            return Err(host_query_error(format!(
                "context is larger than {FRAME_CONTEXT_MAX_CHARS} characters"
            )));
        }
        if !matches!(serde_json::from_str::<Value>(context), Ok(Value::Object(_))) {
            return Err(host_query_error("context must be a JSON object"));
        }
    }

    if mode == FrameMode::Slot {
        if slot.is_empty() {
            return Err(host_query_error("slot is required in slot mode"));
        }
        if id.is_empty() {
            return Err(host_query_error("id is required in slot mode"));
        }
    }

    let (slot, id, context) = if mode == FrameMode::Slot {
        (slot.to_owned(), id.to_owned(), context.to_owned())
    } else {
        (String::new(), String::new(), String::new())
    };
    Ok(FrameSpec {
        frame: frame.to_owned(),
        mode,
        slot,
        id,
        context,
        owner_props: owner_props.to_owned(),
        theme: match query.theme.as_deref() {
            Some("light") => "light".to_owned(),
            _ => "dark".to_owned(),
        },
    })
}

/// Publishes the internal bridge endpoint to Cordis sidecars (C1.1): the URL of
/// this server plus the per-run internal token. Sidecars read it lazily, so a
/// stale file from a previous run is overwritten on every start.
fn write_host_bridge(home: &std::path::Path, address: &SocketAddr, internal_token: &str) {
    let directory = home.join("cordis");
    if std::fs::create_dir_all(&directory).is_err() {
        return;
    }
    let payload = json!({
        "url": format!("http://{address}"),
        "token": internal_token,
    });
    let _ = std::fs::write(
        directory.join("host.json"),
        serde_json::to_string(&payload).unwrap_or_default(),
    );
}

/// Round 121: live agent tree for a plugin host half.
///
/// Only metadata is exposed (ids, parentage, session, model, start time); a
/// plugin learns that an agent exists, not what it is working on.
async fn internal_agents(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    internal_token_matches(&state, &headers)?;
    let (agents, revision) = state.agents.snapshot();
    Ok(Json(json!({ "agents": agents, "revision": revision })))
}

/// C1.1: one snapshot of dshr sessions for a plugin host half.
///
/// The sidecar builds `sessions`/`sessionProjections` services from this
/// payload; only recent sessions and usage fields are sent — prompts and
/// message content stay on the server.
async fn internal_session_snapshot(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    internal_token_matches(&state, &headers)?;
    let summaries = state
        .session_summaries()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let store = Arc::clone(&state.store);
    let sessions = tokio::task::spawn_blocking(move || {
        summaries
            .iter()
            .take(50)
            .filter_map(|summary| {
                store
                    .open(summary.id.as_str())
                    .ok()
                    .map(|session| session_summary_entry(&session))
            })
            .collect::<Vec<Value>>()
    })
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "sessions": sessions })))
}

/// C5.3: one session entry in the internal snapshot shape.
fn session_summary_entry(session: &dshr_session::Session) -> Value {
    let mut usage_events = Vec::new();
    let mut llm_ms = 0_u64;
    let mut turns_detail: Vec<Value> = Vec::new();
    for event in &session.events {
        if let dshr_session::SessionEvent::AssistantMessage {
            seq,
            at,
            turn,
            usage,
            latency_ms,
            ..
        } = event
        {
            let latency = latency_ms.unwrap_or(0);
            llm_ms = llm_ms.saturating_add(latency);
            usage_events.push(json!({
                "seq": seq,
                "at": at,
                "turn": turn.as_str(),
                "input_tokens": usage.input_tokens,
                "output_tokens": usage.output_tokens,
                "cache_creation_input_tokens": usage.cache_creation_input_tokens,
                "cache_read_input_tokens": usage.cache_read_input_tokens,
                "latency_ms": latency,
            }));
            // C5.4b: per-turn history, so projections do not lose the turn
            // boundaries when several steps belong to one turn.
            let key = turn.as_str();
            match turns_detail
                .iter_mut()
                .find(|entry| entry["turn"].as_str() == Some(key))
            {
                Some(entry) => {
                    entry["steps"] = json!(entry["steps"].as_u64().unwrap_or(0) + 1);
                    entry["llm_ms"] = json!(entry["llm_ms"].as_u64().unwrap_or(0) + latency);
                    entry["input_tokens"] =
                        json!(entry["input_tokens"].as_u64().unwrap_or(0) + usage.input_tokens);
                    entry["output_tokens"] =
                        json!(entry["output_tokens"].as_u64().unwrap_or(0) + usage.output_tokens);
                }
                None => turns_detail.push(json!({
                    "turn": key,
                    "steps": 1,
                    "llm_ms": latency,
                    "input_tokens": usage.input_tokens,
                    "output_tokens": usage.output_tokens,
                })),
            }
        }
    }
    json!({
        "id": session.header.id.as_str(),
        "title": session.header.title,
        "created_at": session.header.created_at,
        "model": session.header.model,
        "turns": session.turn_count(),
        "steps": usage_events.len(),
        "llm_ms": llm_ms,
        "turns_detail": turns_detail,
        "usage_events": usage_events,
    })
}

/// C5.3: pushes the current summary of one session to every listener.
///
/// Called after a session is created, renamed or finishes a turn, so the
/// internal feed carries the same shape as the snapshot and the sidecar can
/// apply it incrementally.
async fn publish_session(state: &AppState, id: &str) {
    let store = Arc::clone(&state.store);
    let id = id.to_owned();
    let Ok(Some((summary, entry))) = tokio::task::spawn_blocking(move || {
        let session = store.open(&id).ok()?;
        Some((session.summary(), session_summary_entry(&session)))
    })
    .await
    else {
        return;
    };
    state.cache_session(summary).await;
    let _ = state
        .feed
        .send(json!({"type": "session", "session": entry}));
}

/// C5.5: service calls from a plugin host half carry the per-run internal token
/// instead of the user's bearer token.
fn authorize_service(state: &AppState, headers: &HeaderMap) -> Result<(), StatusCode> {
    if state.config.internal_token.is_some() && internal_token_matches(state, headers).is_ok() {
        return Ok(());
    }
    authorize(state, headers, None)
}

fn internal_token_matches(state: &AppState, headers: &HeaderMap) -> Result<(), StatusCode> {
    let Some(expected) = state.config.internal_token.as_deref() else {
        return Err(StatusCode::NOT_FOUND);
    };
    let presented = headers
        .get("x-dshr-internal-token")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if presented.is_empty() || presented != expected {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(())
}

/// C5.3: live internal session feed (SSE).
///
/// Same token as the snapshot; `resync` is emitted when a listener fell behind,
/// so it can hydrate again instead of losing updates silently.
async fn internal_session_events(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    internal_token_matches(&state, &headers)?;
    Ok(Sse::new(session_feed_stream(state.feed.subscribe())).keep_alive(KeepAlive::default()))
}

/// C5.4: the same feed for the shell, under the ordinary bearer token.
async fn session_feed(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    authorize(&state, &headers, query.get("token").map(String::as_str))?;
    Ok(Sse::new(session_feed_stream(state.feed.subscribe())).keep_alive(KeepAlive::default()))
}

/// Models-page live feed: `providers` snapshots, `apply_error` diagnostics and
/// a `resync` marker when a slow listener missed events.
async fn provider_events_feed(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    authorize(&state, &headers, query.get("token").map(String::as_str))?;
    Ok(
        Sse::new(provider_feed_stream(state.provider_events.subscribe()))
            .keep_alive(KeepAlive::default()),
    )
}

fn provider_feed_stream(
    mut receiver: broadcast::Receiver<Value>,
) -> impl futures_util::Stream<Item = Result<Event, Infallible>> {
    async_stream::stream! {
        loop {
            match receiver.recv().await {
                Ok(value) => {
                    let name = value
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("providers");
                    yield Ok(Event::default().event(name).data(value.to_string()));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    yield Ok(Event::default().event("resync").data("{\"reason\":\"lagged\"}"));
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
}

/// One stream shape for both feeds: `session` frames plus a `resync` marker when
/// a slow listener missed events, so it can hydrate again.
fn session_feed_stream(
    mut receiver: broadcast::Receiver<Value>,
) -> impl futures_util::Stream<Item = Result<Event, Infallible>> {
    async_stream::stream! {
        loop {
            match receiver.recv().await {
                Ok(value) => {
                    yield Ok(Event::default().event("session").data(value.to_string()));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    yield Ok(Event::default().event("resync").data("{\"reason\":\"lagged\"}"));
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
}

/// Paths owned by the dshr HTTP API/embedded UI: a plugin route must never
/// shadow them, even if a sidecar somehow registered one.
fn reserved_plugin_path(path: &str) -> bool {
    const RESERVED: [&str; 8] = [
        "/v1",
        "/dshr",
        "/openapi",
        "/manifest.webmanifest",
        "/style.css",
        "/icon-192.png",
        "/icon-512.png",
        "/",
    ];
    path.is_empty()
        || RESERVED
            .iter()
            .any(|prefix| path == *prefix || path.starts_with(&format!("{prefix}/")))
}

/// Rejects cross-site browser requests to plugin routes. Sandboxed frames send
/// `Origin: null`; same-origin pages send a loopback origin; non-browser clients
/// send no `Origin` at all. Anything else is a foreign page.
fn plugin_route_origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    else {
        return true;
    };
    if origin == "null" {
        return true;
    }
    ["http://127.0.0.1", "http://localhost", "http://[::1]"]
        .iter()
        .any(|prefix| origin == *prefix || origin.starts_with(&format!("{prefix}:")))
}

fn plugin_proxy_error(status: StatusCode, message: &str) -> Response {
    let body = Json(json!({ "ok": false, "error": message })).into_response();
    let mut response = body;
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        header::HeaderValue::from_static("*"),
    );
    response
}

fn with_plugin_cors(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        header::HeaderValue::from_static("*"),
    );
    response
}

/// Tunnels one plugin upgrade (WebSocket or any other protocol) to its sidecar.
///
/// The upgraded socket is opaque to dshr: the sidecar's `registerUpgrade` handler
/// owns negotiation, so the proxy forwards the request head, replays the
/// upstream handshake response, then copies bytes in both directions. Allowlist
/// and loopback rules mirror the HTTP proxy; upgrades are exact-path only, like
/// the reference table.
async fn plugin_upgrade_proxy(state: AppState, mut request: Request) -> Response {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let path = request.uri().path().to_owned();
    let query = request
        .uri()
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    if reserved_plugin_path(&path) {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    }
    if !state.config.bind.ip().is_loopback() && !state.config.allow_plugin_routes_lan {
        return plugin_proxy_error(
            StatusCode::FORBIDDEN,
            "plugin routes are loopback-only; serve on 127.0.0.1 or pass --allow-lan-plugin-routes",
        );
    }
    let Some(manager) = state.config.plugins.as_ref() else {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    };
    let Some(target) = manager.http_upgrade(&path) else {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    };
    let Ok(mut upstream) = tokio::net::TcpStream::connect(("127.0.0.1", target.port)).await else {
        return plugin_proxy_error(StatusCode::BAD_GATEWAY, "sidecar unavailable");
    };

    // Forward the browser's request head; the sidecar token is the proxy's own
    // credential, never one the browser sent.
    let mut head = format!("{} {}{} HTTP/1.1\r\n", request.method(), path, query);
    for (name, value) in request.headers() {
        if name == header::HOST || name.as_str() == "x-dshr-sidecar-token" {
            continue;
        }
        let Ok(value) = value.to_str() else {
            continue;
        };
        head.push_str(name.as_str());
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("x-dshr-sidecar-token: ");
    head.push_str(&target.token);
    head.push_str("\r\n\r\n");
    if upstream.write_all(head.as_bytes()).await.is_err() {
        return plugin_proxy_error(StatusCode::BAD_GATEWAY, "sidecar write failed");
    }

    // Read the upstream handshake response head before upgrading the browser
    // side: the accept headers must reach the browser unchanged.
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    let head_end = loop {
        if let Some(end) = find_head_end(&buffer) {
            break end;
        }
        if buffer.len() > 16 * 1024 {
            return plugin_proxy_error(StatusCode::BAD_GATEWAY, "sidecar handshake too large");
        }
        match tokio::time::timeout_at(deadline, upstream.read(&mut chunk)).await {
            Ok(Ok(0)) => return plugin_proxy_error(StatusCode::BAD_GATEWAY, "sidecar closed"),
            Ok(Ok(read)) => buffer.extend_from_slice(&chunk[..read]),
            Ok(Err(_)) | Err(_) => {
                return plugin_proxy_error(StatusCode::BAD_GATEWAY, "sidecar handshake failed");
            }
        }
    };
    let Some((status, headers)) = parse_upgrade_head(&buffer[..head_end]) else {
        return plugin_proxy_error(StatusCode::BAD_GATEWAY, "invalid sidecar handshake");
    };
    if status != StatusCode::SWITCHING_PROTOCOLS.as_u16() {
        return plugin_proxy_error(
            StatusCode::BAD_GATEWAY,
            &format!("plugin refused the upgrade with status {status}"),
        );
    }
    let trailing = buffer[head_end..].to_vec();
    let on_upgrade = hyper::upgrade::on(&mut request);
    tokio::spawn(async move {
        let Ok(upgraded) = on_upgrade.await else {
            return;
        };
        let mut upgraded = hyper_util::rt::TokioIo::new(upgraded);
        if !trailing.is_empty() {
            let _ = upgraded.write_all(&trailing).await;
        }
        let _ = tokio::io::copy_bidirectional(&mut upgraded, &mut upstream).await;
    });

    let mut response = Response::new(axum::body::Body::empty());
    *response.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    for (name, value) in headers {
        response.headers_mut().append(name, value);
    }
    if !response.headers().contains_key(header::CONNECTION) {
        response.headers_mut().insert(
            header::CONNECTION,
            header::HeaderValue::from_static("upgrade"),
        );
    }
    if !response.headers().contains_key(header::UPGRADE) {
        response.headers_mut().insert(
            header::UPGRADE,
            header::HeaderValue::from_static("websocket"),
        );
    }
    response
}

fn find_head_end(buffer: &[u8]) -> Option<usize> {
    buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|index| index + 4)
}

fn parse_upgrade_head(
    head: &[u8],
) -> Option<(u16, Vec<(header::HeaderName, header::HeaderValue)>)> {
    let text = std::str::from_utf8(head).ok()?;
    let mut lines = text.split("\r\n");
    let code: u16 = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let headers: Vec<(header::HeaderName, header::HeaderValue)> = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            let name = header::HeaderName::from_bytes(name.trim().as_bytes()).ok()?;
            let value = header::HeaderValue::from_str(value.trim()).ok()?;
            Some((name, value))
        })
        .collect();
    Some((code, headers))
}

/// C1: proxy a plugin host-half HTTP route to its sidecar.
///
/// A Cordis host half registers plain Node `(req, res)` routes; the sidecar
/// serves them on loopback with a per-process token. dshr exposes only paths
/// present in the live allowlist (no wildcard), keeps the request/response size
/// bounded and adds permissive CORS because plugin frames have an opaque origin.
async fn plugin_http_proxy(State(state): State<AppState>, request: Request) -> Response {
    // `webServer.registerUpgrade`: a socket protocol owner. dshr tunnels the
    // upgraded connection to the sidecar, which owns negotiation.
    if request
        .headers()
        .get(header::UPGRADE)
        .is_some_and(|value| !value.is_empty())
    {
        return plugin_upgrade_proxy(state, request).await;
    }
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    if reserved_plugin_path(&path) {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    }
    // Plugin frames are sandboxed without `allow-same-origin`, so they cannot
    // carry the bearer token or a cookie; the boundary is the browser origin:
    // only an opaque origin (`Origin: null`, a sandboxed frame) or a loopback
    // page may drive plugin routes. Another website's page is rejected.
    if !plugin_route_origin_allowed(request.headers()) {
        return plugin_proxy_error(StatusCode::FORBIDDEN, "cross-origin plugin request");
    }
    // A non-loopback bind still needs the explicit opt-in: the cookie is sent by
    // the frame, but the route reaches the plugin's HTTP surface.
    if !state.config.bind.ip().is_loopback() && !state.config.allow_plugin_routes_lan {
        return plugin_proxy_error(
            StatusCode::FORBIDDEN,
            "plugin routes are loopback-only; serve on 127.0.0.1 or pass --allow-lan-plugin-routes",
        );
    }
    let Some(manager) = state.config.plugins.as_ref() else {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    };
    // The reference webServer has one fallback seat; a plugin may claim it for
    // every path dshr does not own (SPA-like routes). Reserved dshr paths never
    // reach the fallback because they are rejected above.
    let Some(target) = manager
        .http_route(&path)
        .or_else(|| manager.http_fallback())
    else {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    };
    // Browser CORS preflight for plugin routes that send JSON bodies.
    if method == axum::http::Method::OPTIONS {
        let mut response = StatusCode::NO_CONTENT.into_response();
        let headers = response.headers_mut();
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            header::HeaderValue::from_static("*"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            header::HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE, OPTIONS"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            header::HeaderValue::from_static("content-type, accept"),
        );
        headers.insert(
            header::ACCESS_CONTROL_MAX_AGE,
            header::HeaderValue::from_static("600"),
        );
        return response;
    }
    let query = request
        .uri()
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let content_type = request.headers().get(header::CONTENT_TYPE).cloned();
    let accept = request.headers().get(header::ACCEPT).cloned();
    let body = match axum::body::to_bytes(request.into_body(), 1024 * 1024).await {
        Ok(body) => body,
        Err(_) => {
            return plugin_proxy_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "plugin request body too large",
            );
        }
    };
    // Server-sent events must not be cut by the buffered-response timeout.
    let wants_stream = accept
        .as_ref()
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("text/event-stream"));
    let mut builder = reqwest::Client::builder().no_proxy();
    if !wants_stream {
        builder = builder.timeout(Duration::from_secs(15));
    }
    let client = match builder.build() {
        Ok(client) => client,
        Err(_) => return plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin proxy unavailable"),
    };
    let Ok(reqwest_method) = reqwest::Method::from_bytes(method.as_str().as_bytes()) else {
        return plugin_proxy_error(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    };
    let url = format!("http://127.0.0.1:{}{path}{query}", target.port);
    let mut outgoing = client
        .request(reqwest_method, &url)
        .header("x-dshr-sidecar-token", &target.token);
    if let Some(value) = content_type {
        outgoing = outgoing.header("content-type", value.as_bytes());
    }
    if let Some(value) = accept {
        outgoing = outgoing.header("accept", value.as_bytes());
    }
    if !body.is_empty() {
        outgoing = outgoing.body(body);
    }
    let response = match outgoing.send().await {
        Ok(response) => response,
        Err(error) => {
            tracing::warn!(plugin = %target.plugin, path = %path, %error, "plugin route proxy failed");
            return plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin route failed");
        }
    };
    let status =
        StatusCode::from_u16(response.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();
    let cache_control = response
        .headers()
        .get(reqwest::header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned);
    // SSE (or any chunked body) is forwarded incrementally, so a plugin can push
    // events; ordinary responses keep the buffered path and its 8 MiB guard.
    let streamable = wants_stream
        || response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("text/event-stream"))
        || response
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .is_none();
    if streamable {
        let stream =
            futures_util::TryStreamExt::map_err(response.bytes_stream(), std::io::Error::other);
        let mut builder = Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CACHE_CONTROL, "no-store");
        if let Some(cache_control) = cache_control {
            builder = builder.header(header::CACHE_CONTROL, cache_control);
        }
        return builder
            .body(Body::from_stream(stream))
            .map(with_plugin_cors)
            .unwrap_or_else(|_| {
                plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin route failed")
            });
    }
    let bytes = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(_) => return plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin route failed"),
    };
    if bytes.len() > 8 * 1024 * 1024 {
        return plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin response too large");
    }
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    if let Some(cache_control) = cache_control {
        builder = builder.header(header::CACHE_CONTROL, cache_control);
    }
    builder
        .body(Body::from(bytes))
        .map(with_plugin_cors)
        .unwrap_or_else(|_| plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin route failed"))
}

/// Versioned module-table artifact shared by every opt-in client frame of a page
/// (tier B PoC). Public like a static asset: it contains no secrets, and a
/// sandboxed opaque-origin frame could not authenticate anyway.
async fn shared_runtime(Path(file): Path<String>) -> Result<Response, StatusCode> {
    let expected = format!("react-{}.js", dshr_cordis::client::HOST_RUNTIME_VERSION);
    if file != expected {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::HeaderName::from_static("cross-origin-resource-policy"),
                "cross-origin",
            ),
        ],
        shared_runtime_body(),
    )
        .into_response())
}

/// The concatenated host runtime (React UMD + ReactDOM UMD + our module-table
/// glue). Built once; the route serves the same bytes forever per version.
fn shared_runtime_body() -> &'static [u8] {
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BODY.get_or_init(|| {
        let mut body = Vec::with_capacity(160 * 1024);
        body.extend_from_slice(include_bytes!(
            "../assets/runtime/react-18.3.1.production.min.js"
        ));
        body.push(b'\n');
        body.extend_from_slice(include_bytes!(
            "../assets/runtime/react-dom-18.3.1.production.min.js"
        ));
        body.push(b'\n');
        body.extend_from_slice(include_bytes!("../assets/runtime/bootstrap.js"));
        body.push(b'\n');
        // Partial, independently implemented design-system shim (C-lite).
        body.extend_from_slice(include_bytes!("../assets/runtime/primitives.js"));
        body.push(b'\n');
        body.extend_from_slice(include_bytes!("../assets/runtime/markdown.js"));
        body
    })
}

/// Serves the sandboxed host page that runs one client half.
///
/// Single-file bundles are inlined base64 into a network-free page. Bundles
/// with relative imports get a short-lived read capability and load their
/// module graph from the asset route instead. The query also carries the frame
/// config: a registry frame by default, or a slot frame bound to one
/// registration and its occurrence context.
async fn plugin_client_host(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Query(query): Query<ClientHostQuery>,
) -> Result<Response, (StatusCode, Json<Value>)> {
    authorize(&state, &headers, query.token.as_deref())
        .map_err(|status| (status, Json(json!({ "error": "unauthorized" }))))?;
    let spec = frame_spec(&query)?;
    let manager = state.config.plugins.as_ref().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no plugin supervisor is attached to this server" })),
        )
    })?;
    let half = manager.client_half(&name).map_err(|_| {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("plugin '{name}' has no client half") })),
        )
    })?;
    // Optional plugin-provided runtime script (`dsh.client.runtime`): raw JS that
    // runs before the bundle and may publish `window.__DSHR_MODULES__`. The host
    // page injects it as a classic script, so a `</script>` in it would escape the
    // element and execute outside the sandboxed frame contract.
    // One versioned artifact per page: a half that declares
    // `dsh.client.host_modules` gets the shared module table instead of shipping
    // its own copy. The URL is same-origin, so the frame CSP below opens exactly
    // the server origin for scripts and nothing else.
    let shared_runtime = if half.host_modules.is_empty() {
        None
    } else {
        Some(dshr_cordis::client::host_runtime_url())
    };
    let runtime = match half.runtime_path.as_ref() {
        Some(path) => {
            let metadata = tokio::fs::metadata(path).await.map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "failed to read the plugin runtime" })),
                )
            })?;
            if metadata.len() as usize > ASSET_MAX_BYTES {
                return Err((
                    StatusCode::PAYLOAD_TOO_LARGE,
                    Json(json!({ "error": "the plugin runtime is larger than 8 MiB" })),
                ));
            }
            let bytes = tokio::fs::read(path).await.map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "failed to read the plugin runtime" })),
                )
            })?;
            if contains_script_close(&bytes) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "error": "the plugin runtime contains an unescaped </script>"
                    })),
                ));
            }
            Some(bytes)
        }
        None => None,
    };
    let (page, csp) = match half.bundle {
        dshr_cordis::client::BundleMode::Inline => {
            let bundle = tokio::fs::read(&half.path).await.map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "failed to read the plugin bundle" })),
                )
            })?;
            (
                dshr_cordis::client::host_page(
                    &half,
                    &bundle,
                    &spec,
                    PageRuntime {
                        shared: shared_runtime.as_deref(),
                        plugin: runtime.as_deref(),
                    },
                ),
                client_host_csp(
                    &request_origin(&headers),
                    shared_runtime.is_some(),
                    !half.host_modules.is_empty(),
                    state.config.allow_unsafe_eval,
                ),
            )
        }
        dshr_cordis::client::BundleMode::Assets => {
            let capability = grant_assets(&state, &half.name);
            let base = format!(
                "/v1/plugins/{}/asset/{capability}",
                percent_encode(&half.name)
            );
            let origin = request_origin(&headers);
            (
                dshr_cordis::client::host_page_assets(
                    &half,
                    &base,
                    &spec,
                    PageRuntime {
                        shared: shared_runtime.as_deref(),
                        plugin: runtime.as_deref(),
                    },
                ),
                asset_host_csp(&origin, state.config.allow_unsafe_eval),
            )
        }
    };
    Ok((
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_SECURITY_POLICY, csp.as_str()),
            (
                header::HeaderName::from_static("x-frame-options"),
                "SAMEORIGIN",
            ),
        ],
        page,
    )
        .into_response())
}

/// The inline host page runs with an opaque origin and must stay network-free:
/// the bundle arrives base64-inlined and executes from a blob URL.
const CLIENT_HOST_CSP: &str = "default-src 'none'; script-src 'unsafe-inline' blob:; style-src 'unsafe-inline'; img-src data: blob:; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'";

/// CSP for an inline host page that opts into the shared host module table. The
/// only new permission is loading classic scripts from this server origin (the
/// versioned `/v1/runtime/react-<ver>.js` artifact); connect/img/style stay as
/// locked down as the network-free page, so no token or plugin data can leave.
fn client_host_csp(
    origin: &str,
    shared_runtime: bool,
    allow_connect: bool,
    allow_unsafe_eval: bool,
) -> String {
    if !shared_runtime && !allow_connect && !allow_unsafe_eval {
        return CLIENT_HOST_CSP.to_owned();
    }
    let mut script = String::from("'unsafe-inline' blob:");
    if shared_runtime {
        script.push(' ');
        script.push_str(origin);
    }
    if allow_unsafe_eval {
        // Opt-in only (`--allow-unsafe-eval`): eval-based legacy bundles. The
        // shell never gets this; only the sandboxed plugin frame.
        script.push_str(" 'unsafe-eval'");
    }
    // Real plugins fetch their own host-half routes (`ctx.inject(['webServer'])`).
    // Opening connect-src to the server origin is the C1 trade-off: no external
    // network, but the frame may reach same-origin plugin routes (like DSH does).
    let connect = if allow_connect { origin } else { "'none'" };
    format!(
        "default-src 'none'; script-src {script}; style-src 'unsafe-inline'; \
         img-src data: blob:; connect-src {connect}; base-uri 'none'; form-action 'none'; frame-ancestors 'self'"
    )
}

/// Case-insensitive search for a closing script tag in plugin-provided JS. The
/// runtime is injected as a raw classic script, so it must not be able to close
/// the element and escape into the rest of the host page.
fn contains_script_close(bytes: &[u8]) -> bool {
    const NEEDLE: &[u8] = b"</script";
    bytes.windows(NEEDLE.len()).any(|window| {
        window
            .iter()
            .zip(NEEDLE)
            .all(|(left, right)| left.eq_ignore_ascii_case(right))
    })
}

/// Capability TTL: long enough to open a panel, short enough to be useless if
/// it leaks into a log.
const ASSET_TTL: Duration = Duration::from_secs(3600);
const ASSET_MAX_BYTES: usize = 8 * 1024 * 1024;

fn grant_assets(state: &AppState, plugin: &str) -> String {
    let capability = uuid::Uuid::new_v4().simple().to_string();
    let mut grants = state
        .assets
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let now = Instant::now();
    grants.retain(|_, grant| grant.expires > now);
    grants.insert(
        capability.clone(),
        AssetGrant {
            plugin: plugin.to_owned(),
            expires: now + ASSET_TTL,
        },
    );
    capability
}

/// `http://<host>` of the request, used for the asset-mode CSP so the frame can
/// load its module graph from this server only.
fn request_origin(headers: &HeaderMap) -> String {
    let scheme = match headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
    {
        Some("https") => "https",
        _ => "http",
    };
    // The Host header is attacker-controlled and ends up inside the CSP, so a
    // strict charset is enforced; anything else falls back to loopback.
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let valid = !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | ':' | '[' | ']'));
    if valid {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://127.0.0.1")
    }
}

fn asset_host_csp(origin: &str, allow_unsafe_eval: bool) -> String {
    let eval = if allow_unsafe_eval {
        " 'unsafe-eval'"
    } else {
        ""
    };
    format!(
        "default-src 'none'; script-src 'unsafe-inline' {origin}{eval}; style-src 'unsafe-inline' {origin}; \
         img-src {origin} data: blob:; font-src {origin}; connect-src {origin}; \
         media-src {origin}; base-uri 'none'; form-action 'none'; frame-ancestors 'self'"
    )
}

fn capability_granted(state: &AppState, plugin: &str, capability: &str) -> bool {
    if capability.len() != 32 || !capability.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return false;
    }
    let mut grants = state
        .assets
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let now = Instant::now();
    grants.retain(|_, grant| grant.expires > now);
    grants
        .get(capability)
        .is_some_and(|grant| grant.plugin == plugin)
}

fn asset_content_type(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
    {
        "js" | "mjs" | "cjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Serves one file of a plugin package under a capability derived from the host
/// page request. The iframe is sandboxed, so this is the only way for a
/// multi-file bundle to resolve `./chunk.js` without exposing the shell token.
async fn plugin_client_asset(
    State(state): State<AppState>,
    Path((name, capability, path)): Path<(String, String, String)>,
) -> Result<Response, StatusCode> {
    if !capability_granted(&state, &name, &capability) {
        return Err(StatusCode::FORBIDDEN);
    }
    let manager = state.config.plugins.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    let half = manager
        .client_half(&name)
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let file =
        dshr_cordis::client::resolve_asset(&half, &path).map_err(|_| StatusCode::NOT_FOUND)?;
    let metadata = tokio::fs::metadata(&file)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if metadata.len() as usize > ASSET_MAX_BYTES {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let bytes = tokio::fs::read(&file)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((
        [
            (header::CONTENT_TYPE, asset_content_type(&file)),
            (header::CACHE_CONTROL, "no-store"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::HeaderName::from_static("cross-origin-resource-policy"),
                "cross-origin",
            ),
        ],
        bytes,
    )
        .into_response())
}

async fn run_plugin_cli(state: &AppState, arguments: &[&str]) -> Result<Json<Value>, StatusCode> {
    let executable = std::env::current_exe().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut command = tokio::process::Command::new(executable);
    command.args([
        "--home",
        &state.config.home.display().to_string(),
        "--profile",
        &state.config.profile,
    ]);
    command.args(arguments);
    let output = tokio::time::timeout(Duration::from_secs(180), command.output())
        .await
        .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    Ok(Json(json!({
        "ok": output.status.success(),
        "output": text.chars().take(4000).collect::<String>()
    })))
}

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

#[derive(Debug, Deserialize, Default)]
struct CreateSessionRequest {
    title: Option<String>,
    /// Project folder for the new session; defaults to the server workspace.
    #[serde(default)]
    cwd: Option<String>,
}

async fn create_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateSessionRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let cwd = match body
        .cwd
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
    {
        Some(path) => {
            let folder = std::path::PathBuf::from(path);
            if !folder.is_absolute() || !folder.is_dir() {
                return Err(StatusCode::BAD_REQUEST);
            }
            folder.display().to_string()
        }
        None => state.config.workspace.display().to_string(),
    };
    let provider = state.provider();
    let mut session = state
        .store
        .create(provider.name(), provider.model(), &cwd)
        .map_err(not_found)?;
    // New sessions inherit the home's default role even when the client is not
    // the web shell (the shell would apply it later through /permission).
    let default_preset = read_user_config(&state.config.home)["ui"]["default_preset"]
        .as_str()
        .and_then(TurnPreset::from_key)
        .unwrap_or(TurnPreset::Coding);
    session = state
        .store
        .set_permission(session.header.id.as_str(), Some(default_preset.key()), None)
        .map_err(not_found)?;
    if let Some(title) = &body.title {
        session = state
            .store
            .set_title(session.header.id.as_str(), title)
            .map_err(not_found)?;
    }
    let _ = state.runtime(session.header.id.as_str()).await;
    publish_session(&state, session.header.id.as_str()).await;
    Ok(Json(json!({"session": session.header})))
}

#[derive(Debug, Deserialize)]
struct RenameSessionRequest {
    title: String,
}

/// Renames a session; the title lives in the journal header and the sidebar
/// feed receives the updated summary.
async fn rename_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<RenameSessionRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let title = body.title.trim();
    if title.is_empty() || title.chars().count() > 200 || title.chars().any(char::is_control) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let session = state.store.set_title(&id, title).map_err(not_found)?;
    publish_session(&state, &id).await;
    Ok(Json(json!({ "session": session.header })))
}

fn clip_for_export(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut clipped: String = text.chars().take(limit).collect();
    clipped.push_str("\n… (truncated)");
    clipped
}

/// Markdown transcript: readable text, reasoning in a disclosure, tool calls
/// and results as fenced blocks. Images are referenced, not inlined.
fn session_markdown(session: &dshr_session::Session) -> String {
    let title = session
        .header
        .title
        .as_deref()
        .filter(|title| !title.trim().is_empty())
        .unwrap_or("Session");
    let mut out = format!(
        "# {title}\n\n- **Session:** `{}`\n- **Created:** {}\n- **Model:** `{}` / `{}`\n- **Turns:** {}\n\n---\n\n",
        session.header.id,
        session.header.created_at,
        session.header.provider,
        session.header.model,
        session.turn_count(),
    );
    for message in session.derive_messages() {
        let who = match message.role {
            Role::System => "System",
            Role::User => "User",
            Role::Assistant => "Assistant",
            Role::Tool => "Tool",
        };
        out.push_str(&format!("## {who}\n\n"));
        for block in message.content {
            match block {
                ContentBlock::Text { text } => out.push_str(&format!("{text}\n\n")),
                ContentBlock::Thinking { text } => out.push_str(&format!(
                    "<details><summary>Reasoning</summary>\n\n{text}\n\n</details>\n\n"
                )),
                ContentBlock::ToolUse { name, input, .. } => {
                    let input =
                        serde_json::to_string_pretty(&input).unwrap_or_else(|_| input.to_string());
                    out.push_str(&format!("**Tool `{name}`**\n\n```json\n{input}\n```\n\n"));
                }
                ContentBlock::ToolResult {
                    content, is_error, ..
                } => {
                    let label = if is_error {
                        "Tool result (error)"
                    } else {
                        "Tool result"
                    };
                    out.push_str(&format!(
                        "**{label}**\n\n```\n{}\n```\n\n",
                        clip_for_export(&content, 4000)
                    ));
                }
                ContentBlock::Image { media_type, .. } => {
                    out.push_str(&format!("_[image: {media_type}]_\n\n"));
                }
                ContentBlock::Audio { media_type, .. } => {
                    out.push_str(&format!("_[audio: {media_type}]_\n\n"));
                }
            }
        }
    }
    out
}

async fn export_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, StatusCode> {
    authorize(&state, &headers, query.get("token").map(String::as_str))?;
    let session = state.store.open(&id).map_err(not_found)?;
    let markdown = session_markdown(&session);
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/markdown; charset=utf-8")
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{id}.md\""),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(markdown))
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn delete_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<StatusCode, StatusCode> {
    authorize(&state, &headers, None)?;
    let runtime = state.runtime(&id).await;
    if runtime.busy.load(Ordering::SeqCst) {
        return Err(StatusCode::CONFLICT);
    }
    state.store.delete(&id).map_err(not_found)?;
    state.forget_runtime(&id).await;
    state.forget_session_summary(&id).await;
    // Tell attached shells to drop the row without a full refresh.
    let _ = state.feed.send(json!({ "removed": id }));
    Ok(StatusCode::NO_CONTENT)
}

async fn list_sessions(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let sessions = state
        .session_summaries()
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({"sessions": sessions})))
}

/// Immediate subdirectories of `path`, for the project-folder tree. Local
/// only: exposing the filesystem over a LAN bind would leak the host layout.
async fn list_dirs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !state.config.bind.ip().is_loopback() {
        return Err(StatusCode::FORBIDDEN);
    }
    let requested = query.get("path").map(String::as_str).unwrap_or("/");
    let folder = if requested == "~" {
        std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or(StatusCode::BAD_REQUEST)?
    } else {
        std::path::PathBuf::from(requested)
    };
    if !folder.is_absolute() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let folder = tokio::fs::canonicalize(&folder)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if !folder.is_dir() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut entries = Vec::new();
    let mut reader = tokio::fs::read_dir(&folder)
        .await
        .map_err(|_| StatusCode::FORBIDDEN)?;
    while let Some(entry) = reader
        .next_entry()
        .await
        .map_err(|_| StatusCode::FORBIDDEN)?
    {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        entries.push(json!({
            "name": entry.file_name().to_string_lossy(),
            "path": path.display().to_string(),
        }));
    }
    entries.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .cmp(&b["name"].as_str().unwrap_or_default().to_ascii_lowercase())
    });
    entries.truncate(500);
    Ok(Json(json!({
        "path": folder.display().to_string(),
        "entries": entries,
    })))
}

/// One workspace file for the shell's file inspector (`openFile` owner callback).
///
/// Read-only, workspace-confined (after canonicalization), capped at 64 KiB so a
/// plugin cannot use `openFile` to pull an unbounded payload into the UI.
async fn workspace_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let requested = query
        .get("path")
        .map(String::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if requested.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let candidate = std::path::Path::new(requested);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        state.config.workspace.join(candidate)
    };
    let root = tokio::fs::canonicalize(&state.config.workspace)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let path = tokio::fs::canonicalize(&joined)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if !path.starts_with(&root) {
        return Err(StatusCode::FORBIDDEN);
    }
    let metadata = tokio::fs::metadata(&path)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if !metadata.is_file() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let limit = 64 * 1024usize;
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let truncated = bytes.len() > limit;
    let content = String::from_utf8_lossy(&bytes[..bytes.len().min(limit)]).to_string();
    let relative = path.strip_prefix(&root).unwrap_or(&path);
    Ok(Json(json!({
        "path": relative.to_string_lossy(),
        "content": content,
        "truncated": truncated,
    })))
}

async fn get_session(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let session = state.store.open(&id).map_err(not_found)?;
    let mut usage = Usage::default();
    let mut last_input_tokens = 0;
    let mut steps = 0_u64;
    let mut llm_ms = 0_u64;
    for event in &session.events {
        if let dshr_session::SessionEvent::AssistantMessage {
            usage: event_usage,
            latency_ms,
            ..
        } = event
        {
            usage.merge(*event_usage);
            last_input_tokens = event_usage.input_tokens;
            steps += 1;
            llm_ms = llm_ms.saturating_add(latency_ms.unwrap_or(0));
        }
    }
    Ok(Json(json!({
        "session": session.header,
        "messages": session.derive_messages(),
        "usage": {
            "input_tokens": usage.input_tokens,
            "output_tokens": usage.output_tokens,
            "cache_creation_input_tokens": usage.cache_creation_input_tokens,
            "cache_read_input_tokens": usage.cache_read_input_tokens,
            "last_input_tokens": last_input_tokens,
            "steps": steps,
            "llm_ms": llm_ms,
        },
    })))
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct AttachmentRequest {
    /// Original file name; used only as a label for non-image attachments.
    #[serde(default)]
    name: Option<String>,
    media_type: String,
    data: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
struct TurnRequest {
    prompt: String,
    /// Slash-selected role preset; absent keeps the legacy behavior.
    #[serde(default)]
    preset: Option<String>,
    /// Access level selected in the composer; cannot exceed the server mode.
    #[serde(default)]
    access: Option<String>,
    /// Inline images; text-only turns leave this empty.
    #[serde(default)]
    attachments: Vec<AttachmentRequest>,
}

/// A full-access turn needs a bash tool whose sandbox is actually DangerFull;
/// the server-wide registry was built for the startup mode. Other tools keep
/// working through the policy's mode.
fn session_workspace(
    session: &dshr_session::Session,
    fallback: &std::path::Path,
) -> std::path::PathBuf {
    let recorded = std::path::PathBuf::from(session.header.cwd.trim());
    if recorded.is_absolute() && recorded.is_dir() {
        recorded
    } else {
        fallback.to_path_buf()
    }
}

fn tools_for_access(
    state: &AppState,
    access: Option<PermissionMode>,
    workspace: &std::path::Path,
) -> Arc<ToolRegistry> {
    // Sessions opened from another project need a bash sandbox rooted in that
    // project; the startup registry is rooted in state.config.workspace.
    let different_workspace = workspace != state.config.workspace;
    if !different_workspace && access != Some(PermissionMode::DangerFull) {
        return Arc::clone(&state.tools);
    }
    let sandbox_mode = if access == Some(PermissionMode::DangerFull)
        || state.config.mode == PermissionMode::DangerFull
    {
        SandboxMode::DangerFull
    } else if state.config.mode == PermissionMode::ReadOnly {
        SandboxMode::ReadOnly
    } else {
        SandboxMode::WorkspaceWrite
    };
    let tools = state.tools.filtered(&[], &["bash".to_owned()]);
    let sandbox = Arc::new(Sandbox::platform(SandboxPolicy {
        mode: sandbox_mode,
        workspace: workspace.to_path_buf(),
        network: NetworkMode::Deny,
    }));
    tools.register(BashTool::new(Some(sandbox)));
    Arc::new(tools)
}

/// Child-agent runner for Orchestration mode. It runs a fresh session with
/// Coding permissions and the base tool set (no nested `subagent`), so the
/// orchestrator can delegate implementation without editing directly.
struct ServerSubagentRunner {
    provider: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    store: Arc<SessionStore>,
    policy: ApprovalPolicy,
    config: AgentConfig,
}

#[async_trait::async_trait]
impl SubagentRunner for ServerSubagentRunner {
    async fn run(&self, prompt: String, cancel: CancellationToken) -> Result<String, String> {
        let cwd = self.policy.workspace.display().to_string();
        let session = self
            .store
            .create(self.provider.name(), self.provider.model(), &cwd)
            .map_err(|error| error.to_string())?;
        let mut agent = Agent::new(
            Arc::clone(&self.provider),
            Arc::clone(&self.tools),
            Arc::clone(&self.store),
            session,
            self.policy.clone(),
            self.config.clone(),
        );
        agent
            .run_turn(&prompt, cancel, &NullObserver)
            .await
            .map(|report| report.text)
            .map_err(|error| error.to_string())
    }
}

fn validate_preset(value: &str) -> Result<TurnPreset, StatusCode> {
    TurnPreset::from_key(value).ok_or(StatusCode::BAD_REQUEST)
}

fn validate_access(state: &AppState, value: &str) -> Result<PermissionMode, StatusCode> {
    let level = PermissionMode::from_key(value).ok_or(StatusCode::BAD_REQUEST)?;
    if level != PermissionMode::ReadOnly && state.config.mode == PermissionMode::ReadOnly {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(level)
}

const MAX_ATTACHMENTS: usize = 5;
const MAX_ATTACHMENT_BYTES: usize = 8 * 1024 * 1024;
/// Text handed to the model per attachment: PDFs and logs can be much larger,
/// and the prompt budget must stay bounded.
const MAX_TEXT_ATTACHMENT_CHARS: usize = 128 * 1024;

/// Validated attachment, ready for the model. Images travel as image blocks;
/// PDFs are reduced to extracted text and text files are inlined, so every
/// provider adapter keeps working without new wire formats.
enum PreparedAttachment {
    Image { media_type: String, data: String },
    Text { label: String, text: String },
}

fn attachment_label(name: &str, media_type: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    let cleaned: String = base
        .chars()
        .filter(|ch| !ch.is_control())
        .take(120)
        .collect();
    if cleaned.is_empty() {
        media_type.to_owned()
    } else {
        cleaned
    }
}

fn truncate_attachment_text(text: String) -> String {
    if text.chars().count() <= MAX_TEXT_ATTACHMENT_CHARS {
        return text;
    }
    let mut truncated: String = text.chars().take(MAX_TEXT_ATTACHMENT_CHARS).collect();
    truncated.push_str("\n…[truncated]");
    truncated
}

/// Decodes and classifies up to [`MAX_ATTACHMENTS`] attachments. Unsupported
/// types are a typed 415 instead of silently dropping the file; a PDF that
/// cannot be parsed is 422 with the text layer absent.
async fn prepare_attachments(
    attachments: Vec<AttachmentRequest>,
) -> Result<Vec<PreparedAttachment>, StatusCode> {
    if attachments.len() > MAX_ATTACHMENTS {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut prepared = Vec::with_capacity(attachments.len());
    for attachment in attachments {
        let media_type = attachment.media_type.trim().to_ascii_lowercase();
        let name = attachment.name.unwrap_or_default();
        let label = attachment_label(&name, &media_type);
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(&attachment.data)
            .map_err(|_| StatusCode::BAD_REQUEST)?;
        if bytes.len() > MAX_ATTACHMENT_BYTES {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        if matches!(
            media_type.as_str(),
            "image/png" | "image/jpeg" | "image/webp" | "image/gif"
        ) {
            prepared.push(PreparedAttachment::Image {
                media_type,
                data: attachment.data,
            });
            continue;
        }
        let is_pdf = media_type == "application/pdf" || name.to_ascii_lowercase().ends_with(".pdf");
        if is_pdf {
            let text =
                tokio::task::spawn_blocking(move || pdf_extract::extract_text_from_mem(&bytes))
                    .await
                    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
                    .map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
            if text.trim().is_empty() {
                // A scanned PDF has no extractable text layer; sending an empty
                // block would silently tell the model the file is empty.
                return Err(StatusCode::UNPROCESSABLE_ENTITY);
            }
            prepared.push(PreparedAttachment::Text {
                label,
                text: truncate_attachment_text(text),
            });
            continue;
        }
        if dshr_attachment::is_text(&media_type, &name) {
            let text = String::from_utf8(bytes).map_err(|_| StatusCode::UNPROCESSABLE_ENTITY)?;
            prepared.push(PreparedAttachment::Text {
                label,
                text: truncate_attachment_text(text),
            });
            continue;
        }
        return Err(StatusCode::UNSUPPORTED_MEDIA_TYPE);
    }
    Ok(prepared)
}

fn permission_json(preset: Option<TurnPreset>, access: Option<PermissionMode>) -> Value {
    json!({
        "preset": preset.map(TurnPreset::key),
        "access": access.map(PermissionMode::key),
    })
}

fn session_queue_path(state: &AppState, id: &str) -> Result<std::path::PathBuf, StatusCode> {
    let session = state.store.open(id).map_err(not_found)?;
    Ok(session.dir.join("queue.json"))
}

fn read_session_queue(path: &std::path::Path) -> Vec<TurnRequest> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<TurnRequest>>(&text).ok())
        .unwrap_or_default()
}

fn write_session_queue(dir: &std::path::Path, turns: &[TurnRequest]) -> std::io::Result<()> {
    let path = dir.join("queue.json");
    let text = serde_json::to_vec_pretty(turns)
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&temp, std::fs::Permissions::from_mode(0o600))?;
    }
    std::fs::rename(&temp, &path)
}

/// Loopback/self host for the internal turn request: the unspecified addresses
/// mean localhost, while a specific bind (LAN or `::1`) is used as-is because
/// that is the only address the server actually listens on.
fn self_base_host(bind: std::net::SocketAddr) -> Option<String> {
    if bind.port() == 0 {
        return None;
    }
    Some(match bind.ip() {
        std::net::IpAddr::V4(ip) if ip.is_unspecified() => "127.0.0.1".to_owned(),
        std::net::IpAddr::V4(ip) => ip.to_string(),
        std::net::IpAddr::V6(ip) if ip.is_unspecified() => "[::1]".to_owned(),
        std::net::IpAddr::V6(ip) => format!("[{ip}]"),
    })
}

/// Pops the first queued turn and persists the rest; `None` when empty.
fn take_next_queued(dir: &std::path::Path) -> Option<TurnRequest> {
    let path = dir.join("queue.json");
    let mut turns = read_session_queue(&path);
    if turns.is_empty() {
        return None;
    }
    let next = turns.remove(0);
    let _ = write_session_queue(dir, &turns);
    Some(next)
}

/// Starts the next persisted turn through the server's own HTTP surface (the
/// turn runner is an HTTP handler; re-entering it keeps one code path). Returns
/// false when the queue is empty, the session is busy, or no self endpoint is
/// bound (tests).
async fn start_next_queued(state: &AppState, id: &str) -> bool {
    let runtime = state.runtime(id).await;
    if runtime.busy.load(Ordering::SeqCst) {
        return false;
    }
    if runtime
        .draining
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return false;
    }
    let Ok(session) = state.store.open(id) else {
        runtime.draining.store(false, Ordering::SeqCst);
        return false;
    };
    let Some(next) = take_next_queued(&session.dir) else {
        runtime.draining.store(false, Ordering::SeqCst);
        return false;
    };
    let queued = read_session_queue(&session.dir.join("queue.json")).len();
    let _ = runtime.tx.send(ServerEvent::Queue {
        session_id: id.to_owned(),
        queued,
    });
    let bind = state.config.bind;
    let Some(host) = self_base_host(bind) else {
        // No reachable self endpoint (unit tests): keep the turn queued.
        let mut turns = read_session_queue(&session.dir.join("queue.json"));
        turns.insert(0, next);
        let _ = write_session_queue(&session.dir, &turns);
        runtime.draining.store(false, Ordering::SeqCst);
        return false;
    };
    let port = bind.port();
    let state = state.clone();
    let drain_runtime = Arc::clone(&runtime);
    let id = id.to_owned();
    let token = state.config.token.clone();
    tokio::spawn(async move {
        let url = format!("http://{host}:{port}/v1/sessions/{id}/turns");
        let sent = reqwest::Client::new()
            .post(url)
            .bearer_auth(token)
            .timeout(Duration::from_secs(30))
            .header("x-dshr-queued", "1")
            .json(&next)
            .send()
            .await;
        let accepted = matches!(sent, Ok(ref response) if response.status().is_success());
        drain_runtime.draining.store(false, Ordering::SeqCst);
        if accepted {
            return;
        }
        // Put the turn back so a later retry (shell or turn end) sees it.
        if let Ok(session) = state.store.open(&id) {
            let mut turns = read_session_queue(&session.dir.join("queue.json"));
            turns.insert(0, next);
            let _ = write_session_queue(&session.dir, &turns);
            let runtime = state.runtime(&id).await;
            let _ = runtime.tx.send(ServerEvent::Queue {
                session_id: id.clone(),
                queued: turns.len(),
            });
        }
    });
    true
}

/// Follow-ups queued by the shell while a turn runs. The shell owns the list
/// and PUTs it whole; the server only persists it next to the journal, so a
/// reload or a server restart does not lose the queue.
async fn get_session_queue(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let path = session_queue_path(&state, &id)?;
    Ok(Json(json!({ "turns": read_session_queue(&path) })))
}

#[derive(Debug, Deserialize)]
struct QueueRequest {
    #[serde(default)]
    turns: Vec<TurnRequest>,
}

async fn set_session_queue(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<QueueRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if body.turns.len() > 20 {
        return Err(StatusCode::BAD_REQUEST);
    }
    for turn in &body.turns {
        if turn.prompt.trim().is_empty() && turn.attachments.is_empty() {
            return Err(StatusCode::BAD_REQUEST);
        }
        if turn.attachments.len() > MAX_ATTACHMENTS {
            return Err(StatusCode::BAD_REQUEST);
        }
    }
    let session = state.store.open(&id).map_err(not_found)?;
    write_session_queue(&session.dir, &body.turns)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    // Execution is triggered by a settled turn or the explicit drain request,
    // never by the shell's persist PUT: a PUT after a failed drain would
    // otherwise retry in a tight loop.
    Ok(Json(json!({ "turns": body.turns.len() })))
}

/// The shell asks for a drain after restoring a queue on an idle session.
async fn drain_session_queue(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let started = start_next_queued(&state, &id).await;
    Ok(Json(json!({ "started": started })))
}

async fn session_permission(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let session = state.store.open(&id).map_err(not_found)?;
    let runtime = state.runtime(&id).await;
    let preset = (*runtime.preset.lock().await).or_else(|| {
        session
            .header
            .preset
            .as_deref()
            .and_then(TurnPreset::from_key)
    });
    let access = (*runtime.access.lock().await).or_else(|| {
        session
            .header
            .access
            .as_deref()
            .and_then(PermissionMode::from_key)
    });
    Ok(Json(permission_json(preset, access)))
}

#[derive(Debug, Deserialize, Default)]
struct PermissionBody {
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    access: Option<String>,
}

async fn set_session_permission(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<PermissionBody>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let session = state.store.open(&id).map_err(not_found)?;
    let requested_preset = body.preset.as_deref().map(validate_preset).transpose()?;
    let requested_access = body
        .access
        .as_deref()
        .map(|value| validate_access(&state, value))
        .transpose()?;
    let runtime = state.runtime(&id).await;
    let current_preset = (*runtime.preset.lock().await).or_else(|| {
        session
            .header
            .preset
            .as_deref()
            .and_then(TurnPreset::from_key)
    });
    let current_access = (*runtime.access.lock().await).or_else(|| {
        session
            .header
            .access
            .as_deref()
            .and_then(PermissionMode::from_key)
    });
    let preset = if body.preset.is_some() {
        requested_preset
    } else {
        current_preset
    };
    let access = if body.access.is_some() {
        requested_access
    } else {
        current_access
    };
    *runtime.preset.lock().await = preset;
    *runtime.access.lock().await = access;
    *runtime
        .live_access
        .write()
        .unwrap_or_else(|error| error.into_inner()) = access;
    if access == Some(PermissionMode::DangerFull) {
        // The user switched to Full access while a tool was waiting: release
        // the pending approval instead of leaving the turn parked.
        approve_pending(&runtime).await;
    }
    state
        .store
        .set_permission(
            &id,
            preset.map(TurnPreset::key),
            access.map(PermissionMode::key),
        )
        .map_err(not_found)?;
    Ok(Json(permission_json(preset, access)))
}

async fn start_turn(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<TurnRequest>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let queued = headers
        .get("x-dshr-queued")
        .is_some_and(|value| value == "1");
    if body.prompt.trim().is_empty() && body.attachments.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    if body.attachments.len() > MAX_ATTACHMENTS {
        return Err(StatusCode::BAD_REQUEST);
    }
    let queued_images: Vec<String> = if queued {
        body.attachments
            .iter()
            .filter(|attachment| attachment.media_type.starts_with("image/"))
            .map(|attachment| format!("data:{};base64,{}", attachment.media_type, attachment.data))
            .collect()
    } else {
        Vec::new()
    };
    let prepared = prepare_attachments(body.attachments).await?;
    let preset_given = body.preset.is_some();
    let access_given = body.access.is_some();
    let preset = body.preset.as_deref().map(validate_preset).transpose()?;
    let access = body
        .access
        .as_deref()
        .map(|value| validate_access(&state, value))
        .transpose()?;
    let mut session = state.store.open(&id).map_err(not_found)?;
    // Sessions are bound to the folder they were created in. Opening an older
    // session from another project must run its tools in that project, not in
    // whatever folder the desktop/server was last started from.
    let workspace = session_workspace(&session, &state.config.workspace);
    let runtime = state.runtime(&id).await;
    let stored_preset = (*runtime.preset.lock().await).or_else(|| {
        session
            .header
            .preset
            .as_deref()
            .and_then(TurnPreset::from_key)
    });
    let stored_access = (*runtime.access.lock().await).or_else(|| {
        session
            .header
            .access
            .as_deref()
            .and_then(PermissionMode::from_key)
    });
    let preset = preset.or(stored_preset);
    let access = access.or(stored_access);
    // A session persisted as auto_review/full must not bypass a server that is
    // now read-only: the stored level is validated like a request one.
    if access.is_some_and(|level| level != PermissionMode::ReadOnly)
        && state.config.mode == PermissionMode::ReadOnly
    {
        return Err(StatusCode::FORBIDDEN);
    }
    if preset_given {
        *runtime.preset.lock().await = preset;
    }
    if access_given {
        *runtime.access.lock().await = access;
        *runtime
            .live_access
            .write()
            .unwrap_or_else(|error| error.into_inner()) = access;
    }
    if preset_given || access_given {
        state
            .store
            .set_permission(
                &id,
                preset.map(TurnPreset::key),
                access.map(PermissionMode::key),
            )
            .map_err(not_found)?;
    }
    if runtime
        .busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(StatusCode::CONFLICT);
    }

    if queued {
        let _ = runtime.tx.send(ServerEvent::TurnStarted {
            prompt: body.prompt.clone(),
            images: queued_images,
        });
    }

    // Sign the session with its first prompt even when model-generated titles
    // are off; the sidebar then has a readable label immediately.
    if session.header.title.is_none() {
        let first_line = body.prompt.trim().lines().next().unwrap_or_default();
        let title: String = first_line.trim().chars().take(48).collect();
        if !title.is_empty()
            && let Ok(updated) = state.store.set_title(&id, &title)
        {
            session = updated;
            publish_session(&state, &id).await;
        }
    }

    // One adapter instance serves this turn even if Settings reloads another
    // one while the turn is running.
    let provider = state.provider();
    if state.config.auto_title
        && session.header.title.is_none()
        && !matches!(provider.name(), "replay" | "scripted" | "mock")
    {
        let title_provider = Arc::clone(&provider);
        let store = Arc::clone(&state.store);
        let title_state = state.clone();
        let title_session = id.clone();
        let title_prompt = if body.prompt.trim().is_empty() {
            "Image attachment".to_owned()
        } else {
            body.prompt.clone()
        };
        tokio::spawn(async move {
            if let Ok(Some(title)) =
                dshr_agent::generate_title(title_provider.as_ref(), &title_prompt).await
            {
                let _ = store.set_title(&title_session, &title);
                publish_session(&title_state, &title_session).await;
            }
        });
    }

    let cancel = CancellationToken::new();
    *runtime.cancel.lock().await = Some(cancel.clone());
    let approver: Arc<dyn Approver> = Arc::new(HttpApprover {
        tx: runtime.tx.clone(),
        approvals: Arc::clone(&runtime.approvals),
        counter: Arc::clone(&runtime.approval_counter),
    });
    let auto_review = access == Some(PermissionMode::AutoReview);
    // The sandbox and the legacy mode compare as workspace-write; only the
    // access marker keeps `auto_review` so the reviewer replaces the approver.
    let effective_access = access.map(|level| {
        if level == PermissionMode::AutoReview {
            PermissionMode::WorkspaceWrite
        } else {
            level
        }
    });
    let mode = match preset {
        Some(TurnPreset::Plan | TurnPreset::Question | TurnPreset::Orchestration) => {
            PermissionMode::ReadOnly
        }
        _ => effective_access.unwrap_or_else(|| {
            preset.map_or(state.config.mode, |role| {
                role.permission_mode(state.config.mode)
            })
        }),
    };
    let reviewer: Option<Arc<dyn Reviewer>> =
        auto_review.then(|| Arc::new(LlmReviewer::new(Arc::clone(&provider))) as Arc<dyn Reviewer>);
    let review_audit: Option<Arc<dyn ReviewAudit>> = auto_review.then(|| {
        Arc::new(FileReviewAudit {
            path: state.config.home.join("review-audit.jsonl"),
            session: id.clone(),
            tx: runtime.tx.clone(),
        }) as Arc<dyn ReviewAudit>
    });
    let policy = ApprovalPolicy {
        mode,
        workspace: workspace.clone(),
        approver,
        preset,
        access,
        reviewer,
        review_audit,
        live_access: Some({
            let live = Arc::clone(&runtime.live_access);
            Arc::new(move || *live.read().unwrap_or_else(|error| error.into_inner()))
                as Arc<dyn Fn() -> Option<PermissionMode> + Send + Sync>
        }),
    };
    let system_prompt = preset.map_or_else(
        || state.config.system_prompt.clone(),
        |role| format!("{}\n\n{}", state.config.system_prompt, role.system_prompt()),
    );
    let agent_config = AgentConfig {
        system_prompt,
        max_steps: state.config.max_steps,
        max_tokens: state.config.max_tokens,
        output_limit: state.config.output_limit,
        compaction: Some(dshr_compaction::CompactionConfig::default()),
        budget: None,
    };
    let base_tools = tools_for_access(&state, access, &workspace);
    let mut tools = Arc::clone(&base_tools);
    if preset == Some(TurnPreset::Orchestration) {
        let child_policy = ApprovalPolicy {
            mode: access.unwrap_or(state.config.mode),
            preset: Some(TurnPreset::Coding),
            access,
            ..policy.clone()
        };
        let child_config = AgentConfig {
            system_prompt: format!(
                "{}\n\n{}",
                state.config.system_prompt,
                TurnPreset::Coding.system_prompt()
            ),
            ..agent_config.clone()
        };
        let runner = Arc::new(ServerSubagentRunner {
            provider: Arc::clone(&provider),
            tools: Arc::clone(&base_tools),
            store: Arc::clone(&state.store),
            policy: child_policy,
            config: child_config,
        });
        let parent_tools = base_tools.filtered(&[], &["subagent".to_string()]);
        parent_tools.register(SubagentTool::new(runner));
        tools = Arc::new(parent_tools);
    }
    let mut agent = Agent::new(
        Arc::clone(&provider),
        tools,
        Arc::clone(&state.store),
        session,
        policy,
        agent_config,
    );
    let mut content = vec![ContentBlock::text(body.prompt.clone())];
    content.extend(prepared.into_iter().map(|attachment| match attachment {
        PreparedAttachment::Image { media_type, data } => ContentBlock::Image { media_type, data },
        PreparedAttachment::Text { label, text } => {
            ContentBlock::text(format!("Attached file: {label}\n\n{text}"))
        }
    }));
    let live_model = provider.model().to_owned();

    let session_id = id.clone();
    let tx = runtime.tx.clone();
    let turn_state = state.clone();
    let runtime = Arc::clone(&runtime);
    let agents = Arc::clone(&state.agents);
    tokio::spawn(async move {
        // Publish the running agent so plugin host halves see the tree grow and
        // shrink; the guard removes it when the turn ends.
        let mut live = dshr_core::LiveAgent::root(session_id.clone(), {
            let now = jiff::Timestamp::now();
            jiff::Timestamp::from_second(now.as_second())
                .unwrap_or(now)
                .to_string()
        });
        live.title = turn_state
            .store
            .open(&session_id)
            .ok()
            .and_then(|session| session.header.title.clone());
        live.model = Some(live_model);
        let _agent_guard = agents.register(live);
        let observer = BroadcastObserver {
            tx: tx.clone(),
            questions: Arc::clone(&runtime.questions),
            counter: Arc::clone(&runtime.question_counter),
        };
        let result = agent
            .run_turn_with_content(content, cancel, &observer)
            .await;
        match result {
            Ok(report) => {
                let _ = tx.send(ServerEvent::Done {
                    session_id: session_id.clone(),
                    text: report.text,
                    usage: report.usage,
                    steps: report.steps,
                    tool_calls: report.tool_calls,
                });
            }
            Err(dshr_agent::AgentError::Cancelled) => {
                let _ = tx.send(ServerEvent::Cancelled {
                    session_id: session_id.clone(),
                });
            }
            Err(error) => {
                let _ = tx.send(ServerEvent::Error {
                    message: error.to_string(),
                });
            }
        }
        runtime.busy.store(false, Ordering::SeqCst);
        *runtime.cancel.lock().await = None;
        // The persisted follow-up queue runs even if no shell is attached; the
        // shell only displays and edits it.
        start_next_queued(&turn_state, &session_id).await;
        publish_session(&turn_state, &session_id).await;
    });

    Ok(Json(json!({"accepted": true, "session_id": id})))
}

#[derive(Debug, Deserialize)]
struct RpcRequest {
    #[serde(default)]
    id: Value,
    method: String,
    #[serde(default)]
    params: Value,
}

async fn rpc(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<RpcRequest>,
) -> Response {
    if authorize(&state, &headers, None).is_err() {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let result = match request.method.as_str() {
        "session.list" => state
            .store
            .list()
            .map(|sessions| json!({"sessions": sessions})),
        "session.get" => {
            let Some(id) = request.params["id"].as_str() else {
                return rpc_error(request.id, -32602, "params.id is required");
            };
            state.store.open(id).map(|session| {
                json!({
                    "session": session.header,
                    "messages": session.derive_messages(),
                })
            })
        }
        "session.create" => {
            let title = request.params["title"].as_str();
            let cwd = state.config.workspace.display().to_string();
            let provider = state.provider();
            state
                .store
                .create(provider.name(), provider.model(), &cwd)
                .and_then(|session| match title {
                    Some(title) => state.store.set_title(session.header.id.as_str(), title),
                    None => Ok(session),
                })
                .map(|session| json!({"session": session.header}))
        }
        _ => {
            return rpc_error(
                request.id,
                -32601,
                &format!("method '{}' not found", request.method),
            );
        }
    };
    match result {
        Ok(value) => {
            Json(json!({"jsonrpc": "2.0", "id": request.id, "result": value})).into_response()
        }
        Err(error) => rpc_error(request.id, -32000, &error.to_string()),
    }
}

fn rpc_error(id: Value, code: i64, message: &str) -> Response {
    Json(json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": code, "message": message}
    }))
    .into_response()
}

/// Cancelling a turn clears every pending approval (TLA
/// `ApprovalGate!Cancel`): deny the waiters so an approver that is still
/// awaiting a decision fails closed, and drop the senders so a late UI click
/// cannot approve a turn that is already over.
async fn deny_pending_approvals(runtime: &Runtime) -> usize {
    let mut approvals = runtime.approvals.lock().await;
    let count = approvals.len();
    for (_, sender) in approvals.drain() {
        let _ = sender.send(false);
    }
    count
}

/// Cancellation drops every pending question waiter.  The observer future is
/// dropped by the agent's `select!`; dropping the sender also releases a
/// `HttpPrompt::ask` that is still inside its 300 s timeout.
async fn clear_pending_questions(runtime: &Runtime) -> usize {
    let mut questions = runtime.questions.lock().await;
    let count = questions.len();
    questions.clear();
    count
}

async fn cancel_turn(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let runtime = state.runtime(&id).await;
    let cancelled = {
        let slot = runtime.cancel.lock().await;
        match slot.as_ref() {
            Some(token) => {
                token.cancel();
                true
            }
            None => false,
        }
    };
    if cancelled {
        deny_pending_approvals(&runtime).await;
        clear_pending_questions(&runtime).await;
    }
    Ok(Json(json!({"cancelled": cancelled})))
}

#[derive(Debug, Deserialize)]
struct ApprovalDecision {
    approved: bool,
}

/// Allow every tool approval currently parked in this session. Used when the
/// access level becomes Full mid-turn: the pending request must not keep the
/// old policy's dialog alive.
async fn approve_pending(runtime: &Runtime) {
    let mut pending = runtime.approvals.lock().await;
    for (_, sender) in pending.drain() {
        let _ = sender.send(true);
    }
}

async fn resolve_approval(
    State(state): State<AppState>,
    Path((id, approval_id)): Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<ApprovalDecision>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let runtime = state.runtime(&id).await;
    let sender = runtime.approvals.lock().await.remove(&approval_id);
    match sender {
        Some(sender) if !sender.is_closed() => {
            let _ = sender.send(body.approved);
            Ok(Json(json!({"resolved": approval_id})))
        }
        // A cancelled turn drops the receiver; the slot is gone, not resolved.
        _ => Err(StatusCode::NOT_FOUND),
    }
}

#[derive(Debug, Deserialize)]
struct QuestionAnswer {
    answer: String,
}

async fn resolve_question(
    State(state): State<AppState>,
    Path((id, question_id)): Path<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<QuestionAnswer>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let runtime = state.runtime(&id).await;
    let sender = runtime.questions.lock().await.remove(&question_id);
    match sender {
        Some(sender) => {
            let _ = sender.send(body.answer);
            Ok(Json(json!({"resolved": question_id})))
        }
        None => Err(StatusCode::NOT_FOUND),
    }
}

async fn session_events(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Sse<impl futures_util::Stream<Item = Result<Event, Infallible>>>, StatusCode> {
    authorize(&state, &headers, query.get("token").map(String::as_str))?;
    let runtime = state.runtime(&id).await;
    let mut receiver = runtime.tx.subscribe();
    let stream = async_stream::stream! {
        loop {
            match receiver.recv().await {
                Ok(event) => {
                    let data = serde_json::to_string(&event).unwrap_or_else(|_| "{}".to_owned());
                    yield Ok(Event::default().event("message").data(data));
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    };
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

fn session_cookie(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|cookies| {
            cookies.split(';').find_map(|cookie| {
                let (name, value) = cookie.trim().split_once('=')?;
                (name == "dshr_session").then_some(value)
            })
        })
}

pub(crate) fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> Result<(), StatusCode> {
    let header_token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let cookie_token = session_cookie(headers);
    if header_token == Some(state.config.token.as_str())
        || query_token == Some(state.config.token.as_str())
        || cookie_token == Some(state.session_cookie.as_str())
    {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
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
async fn index(State(state): State<AppState>) -> Response {
    let mut response = Html(include_str!("../../web/dist/index.html")).into_response();
    if state.config.bind.ip().is_loopback()
        && let Ok(cookie) = axum::http::HeaderValue::from_str(&format!(
            "dshr_session={}; Path=/; HttpOnly; SameSite=Strict",
            state.session_cookie
        ))
    {
        response.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    response
}

async fn web_js() -> Response {
    (
        [(
            header::CONTENT_TYPE,
            "application/javascript; charset=utf-8",
        )],
        include_bytes!("../../web/dist/dshr-web-ui.js").as_slice(),
    )
        .into_response()
}

async fn web_wasm() -> Response {
    (
        [(header::CONTENT_TYPE, "application/wasm")],
        include_bytes!("../../web/dist/dshr-web-ui_bg.wasm").as_slice(),
    )
        .into_response()
}

async fn openapi() -> Response {
    (
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        include_str!("../ui/openapi.json"),
    )
        .into_response()
}

async fn manifest() -> Response {
    (
        [(
            header::CONTENT_TYPE,
            "application/manifest+json; charset=utf-8",
        )],
        include_str!("../ui/manifest.webmanifest"),
    )
        .into_response()
}

async fn icon_192() -> Response {
    (
        [(header::CONTENT_TYPE, "image/png")],
        include_bytes!("../ui/icon-192.png").as_slice(),
    )
        .into_response()
}

async fn icon_512() -> Response {
    (
        [(header::CONTENT_TYPE, "image/png")],
        include_bytes!("../ui/icon-512.png").as_slice(),
    )
        .into_response()
}

async fn style_css() -> Response {
    css(include_str!("../../web/dist/style.css"))
}

async fn tokens_css() -> Response {
    css(include_str!("../../web/dist/tokens.css"))
}

async fn layout_css() -> Response {
    css(include_str!("../../web/dist/layout.css"))
}

async fn chat_css() -> Response {
    css(include_str!("../../web/dist/chat.css"))
}

async fn composer_css() -> Response {
    css(include_str!("../../web/dist/composer.css"))
}

async fn settings_css() -> Response {
    css(include_str!("../../web/dist/settings.css"))
}

fn css(body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], body).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version_meta(version: &str) -> dshr_npm::VersionMeta {
        dshr_npm::VersionMeta {
            version: Version::parse(version).expect("version"),
            tarball: String::new(),
            integrity: None,
            shasum: None,
            dependencies: BTreeMap::new(),
            optional_dependencies: BTreeMap::new(),
            peer_dependencies: BTreeMap::new(),
            peer_optional: std::collections::BTreeSet::new(),
        }
    }

    #[test]
    fn plugin_update_respects_the_wrapper_range() {
        let mut versions = BTreeMap::new();
        for version in ["1.4.2", "1.5.0", "2.0.0"] {
            versions.insert(version.to_owned(), version_meta(version));
        }
        let mut dist_tags = BTreeMap::new();
        dist_tags.insert("latest".to_owned(), "2.0.0".to_owned());
        let packument = Packument {
            name: "demo".to_owned(),
            dist_tags,
            versions,
        };
        // ^1.0.0 resolves to 1.5.0, not to the 2.0.0 dist-tag.
        assert_eq!(
            resolve_update("1.4.2", "^1.0.0", &packument).as_deref(),
            Some("1.5.0")
        );
        // Already on the newest matching version: no downgrade/upgrade offer.
        assert_eq!(resolve_update("1.5.0", "^1.0.0", &packument), None);
        // A "latest" requirement follows the dist-tag.
        assert_eq!(
            resolve_update("1.4.2", "latest", &packument).as_deref(),
            Some("2.0.0")
        );
    }

    #[test]
    fn saves_and_loads_plugin_ratings() {
        let dir = tempfile::tempdir().expect("tempdir");
        save_rating(dir.path(), "cordis", 4).expect("save");
        assert_eq!(load_ratings(dir.path()).get("cordis"), Some(&4));
    }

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
        let mut header = dshr_session::SessionHeader {
            version: 1,
            id: dshr_core::SessionId::new(),
            created_at: "2026-12-09T00:00:00Z".into(),
            provider: "deepseek".into(),
            model: "deepseek-flash".into(),
            cwd: "/tmp".into(),
            title: None,
            preset: None,
            access: None,
        };
        let session = dshr_session::Session::empty(header.clone(), std::env::temp_dir());
        assert_eq!(
            session_workspace(&session, &fallback),
            std::path::PathBuf::from("/tmp")
        );
        header.cwd = "/definitely/missing/folder".into();
        let missing = dshr_session::Session::empty(header, std::env::temp_dir());
        assert_eq!(session_workspace(&missing, &fallback), fallback);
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
        let capability = grant_assets(&state, "demo");

        assert!(capability_granted(&state, "demo", &capability));
        // Scope: another plugin cannot use the capability.
        assert!(!capability_granted(&state, "other", &capability));
        // Malformed and unknown capabilities fail closed.
        assert!(!capability_granted(&state, "demo", "short"));
        assert!(!capability_granted(&state, "demo", &"0".repeat(32)));

        // Expiry: a grant in the past is rejected and pruned.
        {
            let mut grants = state.assets.lock().expect("assets");
            grants.get_mut(&capability).expect("grant").expires =
                Instant::now() - Duration::from_secs(1);
        }
        assert!(!capability_granted(&state, "demo", &capability));
        assert!(state.assets.lock().expect("assets").is_empty());
    }

    #[test]
    fn host_header_cannot_inject_into_the_asset_csp() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::HOST,
            axum::http::HeaderValue::from_static("evil.test; script-src *"),
        );
        let origin = request_origin(&headers);
        assert_eq!(origin, "http://127.0.0.1");
        let csp = asset_host_csp(&origin, false);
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
        assert_eq!(request_origin(&headers), "http://127.0.0.1:8080");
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
        assert_eq!(clear_pending_questions(&runtime).await, 1);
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
        approve_pending(&runtime).await;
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
        assert_eq!(deny_pending_approvals(&runtime).await, 2);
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
        let host = |ip: std::net::IpAddr| self_base_host(SocketAddr::new(ip, 8080));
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
        assert!(self_base_host(SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 0)).is_none());
    }

    #[test]
    fn export_clips_long_tool_output() {
        assert_eq!(clip_for_export("abcd", 4), "abcd");
        let clipped = clip_for_export(&"x".repeat(10), 4);
        assert!(clipped.starts_with("xxxx"), "{clipped}");
        assert!(clipped.ends_with("(truncated)"), "{clipped}");
    }
}
