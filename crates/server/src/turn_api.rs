//! Turn API: attachments, the durable follow-up queue, `start_turn`, JSON-RPC,
//! approvals/questions and the per-session SSE stream.
//!
//! Extracted from the server root (W2). Turns run through the per-session
//! `Runtime`; approvals and questions arrive over HTTP and are answered by the
//! shell, while `auto_review` can replace the human approver.

use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use base64::Engine as _;
use dshr_agent::{
    Agent, AgentConfig, ApprovalPolicy, Approver, NullObserver, PermissionMode, ReviewAudit,
    Reviewer, SubagentRunner, SubagentTool, TurnPreset,
};
use dshr_llm::{ContentBlock, LlmProvider};
use dshr_sandbox::{NetworkMode, Sandbox, SandboxMode, SandboxPolicy};
use dshr_session_jsonl::SessionStore;
use dshr_tools::{BashTool, ToolRegistry};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

use crate::sessions_api;
use crate::turn_runtime::{
    BroadcastObserver, FileReviewAudit, HttpApprover, LlmReviewer, Runtime, ServerEvent,
};
use crate::{AppState, authorize, not_found};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct AttachmentRequest {
    /// Original file name; used only as a label for non-image attachments.
    #[serde(default)]
    name: Option<String>,
    media_type: String,
    data: String,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub(crate) struct TurnRequest {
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
pub(crate) fn session_workspace(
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
pub(crate) fn self_base_host(bind: std::net::SocketAddr) -> Option<String> {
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
pub(crate) async fn get_session_queue(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let path = session_queue_path(&state, &id)?;
    Ok(Json(json!({ "turns": read_session_queue(&path) })))
}

#[derive(Debug, Deserialize)]
pub(crate) struct QueueRequest {
    #[serde(default)]
    turns: Vec<TurnRequest>,
}

pub(crate) async fn set_session_queue(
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
pub(crate) async fn drain_session_queue(
    State(state): State<AppState>,
    Path(id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let started = start_next_queued(&state, &id).await;
    Ok(Json(json!({ "started": started })))
}

pub(crate) async fn session_permission(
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
pub(crate) struct PermissionBody {
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    access: Option<String>,
}

pub(crate) async fn set_session_permission(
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

pub(crate) async fn start_turn(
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
            sessions_api::publish_session(&state, &id).await;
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
                sessions_api::publish_session(&title_state, &title_session).await;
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
        sessions_api::publish_session(&turn_state, &session_id).await;
    });

    Ok(Json(json!({"accepted": true, "session_id": id})))
}

#[derive(Debug, Deserialize)]
pub(crate) struct RpcRequest {
    #[serde(default)]
    id: Value,
    method: String,
    #[serde(default)]
    params: Value,
}

pub(crate) async fn rpc(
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
pub(crate) async fn deny_pending_approvals(runtime: &Runtime) -> usize {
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
pub(crate) async fn clear_pending_questions(runtime: &Runtime) -> usize {
    let mut questions = runtime.questions.lock().await;
    let count = questions.len();
    questions.clear();
    count
}

pub(crate) async fn cancel_turn(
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
pub(crate) struct ApprovalDecision {
    approved: bool,
}

/// Allow every tool approval currently parked in this session. Used when the
/// access level becomes Full mid-turn: the pending request must not keep the
/// old policy's dialog alive.
pub(crate) async fn approve_pending(runtime: &Runtime) {
    let mut pending = runtime.approvals.lock().await;
    for (_, sender) in pending.drain() {
        let _ = sender.send(true);
    }
}

pub(crate) async fn resolve_approval(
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
pub(crate) struct QuestionAnswer {
    answer: String,
}

pub(crate) async fn resolve_question(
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

pub(crate) async fn session_events(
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
                Err(broadcast::error::RecvError::Lagged(_)) => {
                    // The client missed events (tool cards, text). Tell it to
                    // re-read the journal instead of silently diverging.
                    yield Ok(Event::default()
                        .event("message")
                        .data("{\"type\":\"resync\"}"));
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    };
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}
