#![forbid(unsafe_code)]
//! Agent loop: stream a model response, execute tool calls, repeat.
//!
//! The loop is provider-neutral and UI-neutral. Observers receive streamed text
//! and tool lifecycle events; approvals are delegated to an [`Approver`].

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use async_trait::async_trait;
use dshr_core::{DshrError, TurnId};
use dshr_kernels::Mode as KernelMode;
use dshr_kernels::{PathState, PolicyInputs, Reason, ToolClass};
use dshr_llm::{BlockAssembler, ContentBlock, LlmError, LlmProvider, Request, StreamChunk, Usage};
use dshr_session::{Session, SessionEvent, TurnEndReason, now_rfc3339};
use dshr_session_jsonl::SessionStore;
use dshr_tools::{ToolCtx, ToolOutcome, ToolRegistry, resolve_path};
use futures_util::StreamExt;
use serde_json::Value;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

mod title;
pub use title::generate_title;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("cancelled")]
    Cancelled,

    #[error("denied: {0}")]
    Denied(String),

    #[error("maximum steps reached")]
    MaxSteps,

    #[error("token budget exhausted")]
    BudgetExceeded,

    #[error("llm: {0}")]
    Llm(String),

    #[error("session: {0}")]
    Session(String),

    #[error("tool: {0}")]
    Tool(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermissionMode {
    ReadOnly,
    WorkspaceWrite,
    DangerFull,
    /// Workspace-write permissions with a reviewer deciding would-be approvals.
    /// The sandbox behaves like WorkspaceWrite; only the approval path differs.
    AutoReview,
}

impl PermissionMode {
    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::ReadOnly => "read_only",
            Self::WorkspaceWrite => "workspace_write",
            Self::DangerFull => "danger_full",
            Self::AutoReview => "auto_review",
        }
    }

    #[must_use]
    pub fn from_key(value: &str) -> Option<Self> {
        match value {
            "read_only" => Some(Self::ReadOnly),
            "workspace_write" => Some(Self::WorkspaceWrite),
            "danger_full" => Some(Self::DangerFull),
            "auto_review" => Some(Self::AutoReview),
            _ => None,
        }
    }
}

/// The role a turn runs as. Each role owns a distinct tool allowlist; the
/// slash menu maps these to Plan / Coding / Question / Orchestration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnPreset {
    Plan,
    Coding,
    Question,
    Orchestration,
}

impl TurnPreset {
    #[must_use]
    pub fn from_key(value: &str) -> Option<Self> {
        match value {
            "plan" => Some(Self::Plan),
            "coding" => Some(Self::Coding),
            "question" => Some(Self::Question),
            "orchestration" => Some(Self::Orchestration),
            _ => None,
        }
    }

    #[must_use]
    pub fn key(self) -> &'static str {
        match self {
            Self::Plan => "plan",
            Self::Coding => "coding",
            Self::Question => "question",
            Self::Orchestration => "orchestration",
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Plan => "Plan",
            Self::Coding => "Coding",
            Self::Question => "Question",
            Self::Orchestration => "Orchestration",
        }
    }

    #[must_use]
    pub fn role(self) -> &'static str {
        match self {
            Self::Plan => "Planner",
            Self::Coding => "Engineer",
            Self::Question => "Researcher",
            Self::Orchestration => "Orchestrator",
        }
    }

    #[must_use]
    pub fn description(self) -> &'static str {
        match self {
            Self::Plan => "Read-only analysis; no edits, patches or shell commands.",
            Self::Coding => "Edit the workspace and run commands with approvals.",
            Self::Question => "Answer questions from read-only inspection.",
            Self::Orchestration => "Decompose work and delegate; no direct edits or shell.",
        }
    }

    /// Tools this role may use at all. Coding keeps the full tool surface; the
    /// other roles deny out-of-role tools before the approval policy runs.
    #[must_use]
    pub fn allows(self, tool: &str) -> bool {
        match self {
            Self::Coding => true,
            Self::Plan => matches!(
                tool,
                "read" | "glob" | "grep" | "todo" | "present" | "ask_user"
            ),
            Self::Question => matches!(tool, "read" | "glob" | "grep" | "ask_user"),
            Self::Orchestration => matches!(
                tool,
                "read"
                    | "glob"
                    | "grep"
                    | "todo"
                    | "present"
                    | "ask_user"
                    | "subagent"
                    | "workflow"
                    | "team"
                    | "schedule"
            ),
        }
    }

    /// Plan/Question/Orchestration are read-only; Coding keeps the server mode.
    #[must_use]
    pub fn permission_mode(self, server: PermissionMode) -> PermissionMode {
        match self {
            Self::Coding => server,
            Self::Plan | Self::Question | Self::Orchestration => PermissionMode::ReadOnly,
        }
    }

    #[must_use]
    pub fn system_prompt(self) -> &'static str {
        match self {
            Self::Plan => {
                "You are in Plan mode. Investigate with read-only tools, then return a concrete, ordered plan. Do not modify files, patches or run shell commands."
            }
            Self::Coding => {
                "You are in Coding mode. Implement the requested change in the workspace, using tools and approvals as needed."
            }
            Self::Question => {
                "You are in Question mode. Answer the question from read-only inspection. Do not modify files or run shell commands."
            }
            Self::Orchestration => {
                "You are in Orchestration mode. Decompose the task, assign roles and delegate to subagents where available. Do not edit files or run shell commands yourself."
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ApprovalRequest {
    pub tool: String,
    pub summary: String,
    pub input: Value,
    pub reason: String,
}

#[async_trait]
pub trait Approver: Send + Sync {
    async fn approve(&self, request: ApprovalRequest) -> bool;
}

/// The verdict of an automatic reviewer for one would-be-approval tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewDecision {
    pub allow: bool,
    pub reason: String,
}

impl ReviewDecision {
    #[must_use]
    pub fn allow(reason: impl Into<String>) -> Self {
        Self {
            allow: true,
            reason: reason.into(),
        }
    }

    #[must_use]
    pub fn deny(reason: impl Into<String>) -> Self {
        Self {
            allow: false,
            reason: reason.into(),
        }
    }
}

/// Replaces the human for one access level: called only where the policy would
/// otherwise ask. A reviewer that fails must deny, never silently allow.
#[async_trait]
pub trait Reviewer: Send + Sync {
    async fn review(&self, request: &ApprovalRequest) -> ReviewDecision;
}

/// One durable auto-review decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewRecord {
    pub tool: String,
    pub summary: String,
    pub allow: bool,
    pub reason: String,
}

/// Durable sink for review decisions (the server appends one JSON line per
/// decision and broadcasts the same record over SSE).
pub trait ReviewAudit: Send + Sync {
    fn record(&self, record: &ReviewRecord);
}

pub struct AutoApprover;

#[async_trait]
impl Approver for AutoApprover {
    async fn approve(&self, _request: ApprovalRequest) -> bool {
        true
    }
}

pub struct DenyApprover;

#[async_trait]
impl Approver for DenyApprover {
    async fn approve(&self, _request: ApprovalRequest) -> bool {
        false
    }
}

/// Reads the session's current access level on every policy decision, so a
/// switch to Full access (or back) applies to the turn that is already running.
pub type LiveAccess = Arc<dyn Fn() -> Option<PermissionMode> + Send + Sync>;

#[derive(Clone)]
pub struct ApprovalPolicy {
    pub mode: PermissionMode,
    pub workspace: PathBuf,
    pub approver: Arc<dyn Approver>,
    /// Present when the turn came from a mode preset; out-of-role tools are
    /// denied before the mode/approval decision.
    pub preset: Option<TurnPreset>,
    /// Explicit access-level choice. ReadOnly is a hard deny for mutating tools,
    /// unlike the legacy ReadOnly mode which only escalates to approval.
    pub access: Option<PermissionMode>,
    /// `auto_review` replaces the human approver with this reviewer; absent for
    /// every other access level.
    pub reviewer: Option<Arc<dyn Reviewer>>,
    /// Live override of `mode`/`access`; the server installs a reader over the
    /// session runtime so changing access mid-turn takes effect on the next
    /// tool call instead of the next turn.
    pub live_access: Option<LiveAccess>,
    /// Durable record of every reviewer decision.
    pub review_audit: Option<Arc<dyn ReviewAudit>>,
}

impl ApprovalPolicy {
    async fn check(
        &self,
        tool: &str,
        input: &Value,
        cancel: &CancellationToken,
    ) -> Result<(), AgentError> {
        // Do not even announce a pending approval for a turn that is already
        // cancelled: `select!` would otherwise race the approver's side effects
        // against an already-fired token.
        if cancel.is_cancelled() {
            return Err(AgentError::Cancelled);
        }
        match self.decide(tool, input) {
            Decision::Allow => Ok(()),
            Decision::Deny(reason) => Err(AgentError::Denied(reason)),
            Decision::Ask(reason) => {
                let request = ApprovalRequest {
                    tool: tool.to_owned(),
                    summary: summarize(tool, input),
                    input: input.clone(),
                    reason,
                };
                if let Some(reviewer) = &self.reviewer {
                    let decision = tokio::select! {
                        biased;
                        _ = cancel.cancelled() => return Err(AgentError::Cancelled),
                        decision = reviewer.review(&request) => decision,
                    };
                    if let Some(audit) = &self.review_audit {
                        audit.record(&ReviewRecord {
                            tool: request.tool.clone(),
                            summary: request.summary.clone(),
                            allow: decision.allow,
                            reason: decision.reason.clone(),
                        });
                    }
                    return if decision.allow {
                        Ok(())
                    } else {
                        Err(AgentError::Denied(format!(
                            "auto review denied {}: {}",
                            request.tool, decision.reason
                        )))
                    };
                }
                let approved = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => return Err(AgentError::Cancelled),
                    approved = self.approver.approve(request) => approved,
                };
                if approved {
                    Ok(())
                } else {
                    Err(AgentError::Denied("user denied the request".into()))
                }
            }
        }
    }

    fn inside_workspace(&self, path: &str) -> bool {
        let path = normalize(&resolve_path(&self.workspace, path));
        path.starts_with(normalize(&self.workspace))
    }

    fn decide(&self, tool: &str, input: &Value) -> Decision {
        let class = ToolClass::from_name(tool);
        let path = input["path"].as_str();
        let live = self.live_access.as_ref().and_then(|read| read());
        let access = live.or(self.access);
        // A live switch replaces the snapshot taken at turn start. Full access
        // is an explicit override: it also lifts a read-only role preset, so a
        // session opened in Question/Plan mode does not keep asking for every
        // tool after the user granted Full access.
        let full_access = access == Some(PermissionMode::DangerFull);
        let mode = if full_access {
            PermissionMode::DangerFull
        } else {
            match live {
                Some(live_access) => {
                    if matches!(
                        self.preset,
                        Some(TurnPreset::Plan | TurnPreset::Question | TurnPreset::Orchestration)
                    ) {
                        PermissionMode::ReadOnly
                    } else if live_access == PermissionMode::AutoReview {
                        PermissionMode::WorkspaceWrite
                    } else {
                        live_access
                    }
                }
                None => self.mode,
            }
        };
        let mode = match mode {
            PermissionMode::ReadOnly => KernelMode::ReadOnly,
            PermissionMode::WorkspaceWrite => KernelMode::WorkspaceWrite,
            PermissionMode::DangerFull => KernelMode::DangerFull,
            PermissionMode::AutoReview => KernelMode::AutoReview,
        };
        let inside = path.is_some_and(|path| {
            if matches!(class, ToolClass::Write | ToolClass::Edit) {
                // Preserve the pre-kernel write/edit semantics exactly: the
                // normalized candidate is compared against the *raw* workspace
                // (read/glob/grep compare against a normalized workspace).
                normalize(&resolve_path(&self.workspace, path)).starts_with(&self.workspace)
            } else {
                self.inside_workspace(path)
            }
        });
        let decision = dshr_kernels::decide(
            PolicyInputs {
                mode,
                read_only_access: access == Some(PermissionMode::ReadOnly),
                preset_denies: !full_access
                    && self.preset.is_some_and(|preset| !preset.allows(tool)),
                preset_orchestration: !full_access
                    && self.preset == Some(TurnPreset::Orchestration),
            },
            class,
            PathState {
                present: path.is_some(),
                inside,
            },
        );
        match decision.reason {
            Reason::None => Decision::Allow,
            Reason::ReadOnlyAccess => {
                Decision::Deny(format!("read-only access does not allow {tool} tools"))
            }
            Reason::PresetDenied => Decision::Deny(format!(
                "{} mode does not allow {} tools",
                self.preset.map_or("unknown", TurnPreset::label),
                tool
            )),
            Reason::PathRequired => Decision::Deny("path is required".into()),
            Reason::OutsideWorkspace if matches!(class, ToolClass::Glob | ToolClass::Grep) => {
                Decision::Ask("search path is outside the workspace".into())
            }
            Reason::OutsideWorkspace => Decision::Ask("path is outside the workspace".into()),
            Reason::ModificationsDisabled => {
                Decision::Ask("file modifications are disabled".into())
            }
            Reason::ShellApproval => Decision::Ask("shell commands require approval".into()),
            Reason::UnknownTool => Decision::Ask("unknown tool".into()),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Decision {
    Allow,
    Ask(String),
    Deny(String),
}

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn summarize(tool: &str, input: &Value) -> String {
    let text = input.to_string();
    let mut end = text.len().min(200);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{tool} {}{}",
        &text[..end],
        if text.len() > 200 { "…" } else { "" }
    )
}

#[derive(Debug, Clone)]
pub struct ToolCallInfo {
    pub id: String,
    pub name: String,
    pub input: Value,
}

#[async_trait]
pub trait AgentObserver: Send + Sync {
    async fn on_text(&self, _text: &str) {}

    async fn on_tool_start(&self, _call: &ToolCallInfo) {}

    async fn on_tool_end(&self, _call: &ToolCallInfo, _outcome: &ToolOutcome) {}

    /// Asks the active interface a question. `None` means the interface cannot
    /// answer; `ask_user` then fails closed.
    async fn on_question(&self, _question: &str, _options: &[String]) -> Option<String> {
        None
    }

    /// Prompt handler exposed to tools (ask_user, MCP elicitation).
    fn prompt(&self) -> Option<Arc<dyn dshr_tools::UserPrompt>> {
        None
    }
}

pub struct NullObserver;

/// Runs one delegated subagent turn and returns its final text.
#[async_trait]
pub trait SubagentRunner: Send + Sync {
    async fn run(&self, prompt: String, cancel: CancellationToken) -> Result<String, String>;
}

/// Tool that delegates a prompt to a fresh child agent.
pub struct SubagentTool {
    runner: Arc<dyn SubagentRunner>,
}

impl SubagentTool {
    #[must_use]
    pub fn new(runner: Arc<dyn SubagentRunner>) -> Self {
        Self { runner }
    }
}

#[async_trait]
impl dshr_tools::Tool for SubagentTool {
    fn name(&self) -> &str {
        "subagent"
    }

    fn description(&self) -> &str {
        "Delegate a self-contained task to a child agent and return its result."
    }

    fn schema(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "required": ["prompt"],
            "additionalProperties": false,
            "properties": {
                "prompt": {"type": "string", "minLength": 1}
            }
        })
    }

    async fn execute(
        &self,
        _ctx: &dshr_tools::ToolCtx,
        args: serde_json::Value,
    ) -> Result<dshr_tools::ToolOutcome, dshr_tools::ToolError> {
        let prompt = args["prompt"]
            .as_str()
            .ok_or_else(|| dshr_tools::ToolError::InvalidArgs("prompt is required".into()))?;
        match self
            .runner
            .run(prompt.to_owned(), _ctx.cancel.clone())
            .await
        {
            Ok(text) => Ok(dshr_tools::ToolOutcome::text(text)),
            Err(error) => Ok(dshr_tools::ToolOutcome::error(format!(
                "subagent failed: {error}"
            ))),
        }
    }
}

#[async_trait]
impl AgentObserver for NullObserver {}

#[derive(Debug, Clone)]
pub struct AgentConfig {
    pub system_prompt: String,
    pub max_steps: usize,
    pub max_tokens: u32,
    pub output_limit: usize,
    pub compaction: Option<dshr_compaction::CompactionConfig>,
    pub budget: Option<Arc<Budget>>,
}

/// Shared token budget for an agent tree (parent + subagents + workers).
#[derive(Debug)]
pub struct Budget {
    max_tokens: u64,
    used_tokens: AtomicU64,
}

impl Budget {
    #[must_use]
    pub fn new(max_tokens: u64) -> Self {
        Self {
            max_tokens,
            used_tokens: AtomicU64::new(0),
        }
    }

    #[must_use]
    pub fn remaining(&self) -> u64 {
        self.max_tokens
            .saturating_sub(self.used_tokens.load(Ordering::Relaxed))
    }

    /// Reserves tokens; returns false and saturates when the budget is exceeded.
    pub fn try_consume(&self, tokens: u64) -> bool {
        let mut current = self.used_tokens.load(Ordering::Relaxed);
        loop {
            if current >= self.max_tokens {
                return false;
            }
            let next = current.saturating_add(tokens);
            if next > self.max_tokens {
                self.used_tokens.store(self.max_tokens, Ordering::Relaxed);
                return false;
            }
            match self.used_tokens.compare_exchange_weak(
                current,
                next,
                Ordering::SeqCst,
                Ordering::Relaxed,
            ) {
                Ok(_) => return true,
                Err(actual) => current = actual,
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct TurnReport {
    pub text: String,
    pub usage: Usage,
    pub steps: usize,
    pub tool_calls: usize,
    pub reason: TurnEndReason,
}

pub struct Agent {
    provider: Arc<dyn LlmProvider>,
    tools: Arc<ToolRegistry>,
    store: Arc<SessionStore>,
    session: Session,
    policy: ApprovalPolicy,
    config: AgentConfig,
}

impl Agent {
    #[must_use]
    pub fn new(
        provider: Arc<dyn LlmProvider>,
        tools: Arc<ToolRegistry>,
        store: Arc<SessionStore>,
        session: Session,
        policy: ApprovalPolicy,
        config: AgentConfig,
    ) -> Self {
        Self {
            provider,
            tools,
            store,
            session,
            policy,
            config,
        }
    }

    #[must_use]
    pub fn session(&self) -> &Session {
        &self.session
    }

    #[must_use]
    pub fn tools(&self) -> &ToolRegistry {
        &self.tools
    }

    #[tracing::instrument(
        name = "agent.turn",
        skip_all,
        fields(session_id = %self.session.header.id, provider = %self.provider.name())
    )]
    pub async fn run_turn(
        &mut self,
        input: &str,
        cancel: CancellationToken,
        observer: &dyn AgentObserver,
    ) -> Result<TurnReport, AgentError> {
        self.run_turn_with_content(vec![ContentBlock::text(input)], cancel, observer)
            .await
    }

    /// Runs a turn with explicit user content blocks (text, images, ...).
    pub async fn run_turn_with_content(
        &mut self,
        content: Vec<ContentBlock>,
        cancel: CancellationToken,
        observer: &dyn AgentObserver,
    ) -> Result<TurnReport, AgentError> {
        let turn = TurnId::new();
        let start_seq = self.session.next_seq();
        self.append_batch(vec![
            SessionEvent::TurnStart {
                seq: start_seq,
                at: now_rfc3339(),
                turn: turn.clone(),
            },
            SessionEvent::UserMessage {
                seq: start_seq + 1,
                at: now_rfc3339(),
                turn: turn.clone(),
                content,
            },
        ])?;

        let mut usage = Usage::default();
        let mut text = String::new();
        let mut tool_calls = 0;

        for step in 1..=self.config.max_steps {
            if cancel.is_cancelled() {
                self.end_turn(&turn, TurnEndReason::Cancelled)?;
                return Err(AgentError::Cancelled);
            }

            if let Some(compaction) = self.config.compaction.clone() {
                dshr_compaction::maybe_compact(
                    self.provider.as_ref(),
                    &mut self.session,
                    &self.store,
                    &compaction,
                    cancel.clone(),
                )
                .await
                .map_err(|error| AgentError::Llm(error.to_string()))?;
            }

            if self
                .config
                .budget
                .as_ref()
                .is_some_and(|budget| budget.remaining() == 0)
            {
                self.end_turn(&turn, TurnEndReason::Error)?;
                return Err(AgentError::BudgetExceeded);
            }

            let request = Request {
                model: self.provider.model().to_owned(),
                system: Some(self.config.system_prompt.clone()),
                messages: self.session.derive_messages(),
                max_tokens: self.config.max_tokens,
                tools: self.tools.definitions(),
                ..Request::default()
            };

            let model_started = Instant::now();
            let mut stream = match self.provider.stream(request, cancel.clone()).await {
                Ok(stream) => stream,
                Err(LlmError::Cancelled) => {
                    self.end_turn(&turn, TurnEndReason::Cancelled)?;
                    return Err(AgentError::Cancelled);
                }
                Err(error) => {
                    self.end_with_attempt(&turn, &error.to_string(), TurnEndReason::Error)?;
                    return Err(AgentError::Llm(error.to_string()));
                }
            };

            let mut assembler = BlockAssembler::new();
            while let Some(item) = stream.next().await {
                match item {
                    Ok(StreamChunk::TextDelta { text: delta }) => {
                        observer.on_text(&delta).await;
                        assembler.push(StreamChunk::TextDelta {
                            text: delta.clone(),
                        });
                        text.push_str(&delta);
                    }
                    Ok(chunk) => assembler.push(chunk),
                    Err(LlmError::Cancelled) => {
                        self.end_turn(&turn, TurnEndReason::Cancelled)?;
                        return Err(AgentError::Cancelled);
                    }
                    Err(error) => {
                        self.end_with_attempt(&turn, &error.to_string(), TurnEndReason::Error)?;
                        return Err(AgentError::Llm(error.to_string()));
                    }
                }
            }

            let output = match assembler.finish() {
                Ok(output) => output,
                Err(error) => {
                    self.end_with_attempt(&turn, &error.to_string(), TurnEndReason::Error)?;
                    return Err(AgentError::Llm(error.to_string()));
                }
            };
            usage.merge(output.usage);
            let latency_ms = u64::try_from(model_started.elapsed().as_millis()).unwrap_or(u64::MAX);

            let calls = tool_calls_of(&output.content);
            let assistant = SessionEvent::AssistantMessage {
                seq: self.session.next_seq(),
                at: now_rfc3339(),
                turn: turn.clone(),
                content: output.content,
                usage: output.usage,
                stop_reason: output.stop_reason,
                latency_ms: Some(latency_ms),
            };

            if let Some(budget) = &self.config.budget {
                let spent = output
                    .usage
                    .input_tokens
                    .saturating_add(output.usage.output_tokens);
                if !budget.try_consume(spent) {
                    self.append_batch(vec![
                        assistant,
                        SessionEvent::TurnEnd {
                            seq: self.session.next_seq() + 1,
                            at: now_rfc3339(),
                            turn: turn.clone(),
                            reason: TurnEndReason::Error,
                        },
                    ])?;
                    return Err(AgentError::BudgetExceeded);
                }
            }

            if calls.is_empty() {
                // A tool-heavy step sometimes ends without any text block. Ask
                // once more with tools disabled so the user always gets a final
                // prose answer instead of "no text answer" after the work.
                if text.trim().is_empty() && tool_calls > 0 && !cancel.is_cancelled() {
                    let request = Request {
                        model: self.provider.model().to_owned(),
                        system: Some(format!(
                            "{}\n\nThe tool work is finished. Answer the user's question now in plain text. Do not call tools.",
                            self.config.system_prompt
                        )),
                        messages: self.session.derive_messages(),
                        max_tokens: self.config.max_tokens,
                        tools: Vec::new(),
                        ..Request::default()
                    };
                    let final_started = Instant::now();
                    let mut final_stream = match self.provider.stream(request, cancel.clone()).await
                    {
                        Ok(stream) => stream,
                        Err(error) => {
                            self.end_with_attempt(&turn, &error.to_string(), TurnEndReason::Error)?;
                            return Err(AgentError::Llm(error.to_string()));
                        }
                    };
                    let mut final_text = String::new();
                    let mut final_assembler = BlockAssembler::new();
                    while let Some(item) = final_stream.next().await {
                        match item {
                            Ok(StreamChunk::TextDelta { text: delta }) => {
                                final_text.push_str(&delta);
                                final_assembler.push(StreamChunk::TextDelta { text: delta });
                            }
                            Ok(chunk) => final_assembler.push(chunk),
                            Err(LlmError::Cancelled) => {
                                self.end_turn(&turn, TurnEndReason::Cancelled)?;
                                return Err(AgentError::Cancelled);
                            }
                            Err(error) => {
                                self.end_with_attempt(
                                    &turn,
                                    &error.to_string(),
                                    TurnEndReason::Error,
                                )?;
                                return Err(AgentError::Llm(error.to_string()));
                            }
                        }
                    }
                    let final_output = match final_assembler.finish() {
                        Ok(output) => output,
                        Err(error) => {
                            self.end_with_attempt(&turn, &error.to_string(), TurnEndReason::Error)?;
                            return Err(AgentError::Llm(error.to_string()));
                        }
                    };
                    usage.merge(final_output.usage);
                    if !final_text.trim().is_empty() {
                        let latency_ms =
                            u64::try_from(final_started.elapsed().as_millis()).unwrap_or(u64::MAX);
                        let final_assistant = SessionEvent::AssistantMessage {
                            seq: self.session.next_seq(),
                            at: now_rfc3339(),
                            turn: turn.clone(),
                            content: final_output.content,
                            usage: final_output.usage,
                            stop_reason: final_output.stop_reason,
                            latency_ms: Some(latency_ms),
                        };
                        self.append_batch(vec![
                            final_assistant,
                            SessionEvent::TurnEnd {
                                seq: self.session.next_seq() + 1,
                                at: now_rfc3339(),
                                turn: turn.clone(),
                                reason: TurnEndReason::Completed,
                            },
                        ])?;
                        return Ok(TurnReport {
                            text: final_text,
                            usage,
                            steps: step + 1,
                            tool_calls,
                            reason: TurnEndReason::Completed,
                        });
                    }
                }
                let end_seq = self.session.next_seq() + 1;
                self.append_batch(vec![
                    assistant,
                    SessionEvent::TurnEnd {
                        seq: end_seq,
                        at: now_rfc3339(),
                        turn: turn.clone(),
                        reason: TurnEndReason::Completed,
                    },
                ])?;
                return Ok(TurnReport {
                    text,
                    usage,
                    steps: step,
                    tool_calls,
                    reason: TurnEndReason::Completed,
                });
            }

            let mut step_events = vec![assistant];
            for (index, call) in calls.iter().enumerate() {
                tool_calls += 1;
                if cancel.is_cancelled() {
                    self.append_cancelled_tool_results(&calls, index, &mut step_events, &turn)?;
                    return Err(AgentError::Cancelled);
                }

                let outcome = match self.policy.check(&call.name, &call.input, &cancel).await {
                    Ok(()) => {
                        // The approval/review may have won a race with cancel;
                        // never start a tool after the turn is cancelled.
                        if cancel.is_cancelled() {
                            self.append_cancelled_tool_results(
                                &calls,
                                index,
                                &mut step_events,
                                &turn,
                            )?;
                            return Err(AgentError::Cancelled);
                        }
                        observer.on_tool_start(call).await;
                        if cancel.is_cancelled() {
                            self.append_cancelled_tool_results(
                                &calls,
                                index,
                                &mut step_events,
                                &turn,
                            )?;
                            return Err(AgentError::Cancelled);
                        }
                        let ctx = ToolCtx {
                            cwd: self.policy.workspace.clone(),
                            session_id: self.session.header.id.clone(),
                            output_limit: self.config.output_limit,
                            spill_dir: self.store.root().join("spills"),
                            cancel: cancel.clone(),
                            prompt: observer.prompt(),
                        };
                        if call.name == "ask_user" {
                            let question = call.input["question"]
                                .as_str()
                                .unwrap_or("Question from the agent");
                            let options: Vec<String> = call.input["options"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|value| value.as_str().map(ToOwned::to_owned))
                                .collect();
                            let answer = tokio::select! {
                                biased;
                                _ = cancel.cancelled() => {
                                    self.append_cancelled_tool_results(
                                        &calls,
                                        index,
                                        &mut step_events,
                                        &turn,
                                    )?;
                                    return Err(AgentError::Cancelled);
                                }
                                answer = observer.on_question(question, &options) => answer,
                            };
                            match answer {
                                Some(answer) => ToolOutcome::text(answer),
                                None => {
                                    ToolOutcome::error("ask_user is unavailable in this interface")
                                }
                            }
                        } else {
                            match self
                                .tools
                                .execute(&call.name, call.input.clone(), &ctx)
                                .await
                            {
                                Ok(outcome) => outcome,
                                Err(dshr_tools::ToolError::Cancelled) => {
                                    self.append_cancelled_tool_results(
                                        &calls,
                                        index,
                                        &mut step_events,
                                        &turn,
                                    )?;
                                    return Err(AgentError::Cancelled);
                                }
                                Err(error) => ToolOutcome::error(error.to_string()),
                            }
                        }
                    }
                    Err(AgentError::Denied(reason)) => {
                        ToolOutcome::error(format!("denied: {reason}"))
                    }
                    Err(AgentError::Cancelled) => {
                        self.append_cancelled_tool_results(&calls, index, &mut step_events, &turn)?;
                        return Err(AgentError::Cancelled);
                    }
                    Err(error) => {
                        self.append_batch(std::mem::take(&mut step_events))?;
                        return Err(error);
                    }
                };

                let seq = self.session.next_seq() + step_events.len() as u64;
                step_events.push(SessionEvent::ToolResult {
                    seq,
                    at: now_rfc3339(),
                    turn: turn.clone(),
                    tool_call_id: call.id.clone(),
                    name: call.name.clone(),
                    content: outcome.content.clone(),
                    is_error: outcome.is_error,
                });
                observer.on_tool_end(call, &outcome).await;
            }
            self.append_batch(step_events)?;
        }

        self.end_turn(&turn, TurnEndReason::MaxSteps)?;
        Err(AgentError::MaxSteps)
    }

    fn append(&mut self, event: SessionEvent) -> Result<(), AgentError> {
        self.store
            .append(&mut self.session, event)
            .map_err(|error: DshrError| AgentError::Session(error.to_string()))
    }

    fn append_batch(&mut self, events: Vec<SessionEvent>) -> Result<(), AgentError> {
        self.store
            .append_batch(&mut self.session, events)
            .map_err(|error: DshrError| AgentError::Session(error.to_string()))
    }

    fn end_with_attempt(
        &mut self,
        turn: &TurnId,
        error: &str,
        reason: TurnEndReason,
    ) -> Result<(), AgentError> {
        let seq = self.session.next_seq();
        self.append_batch(vec![
            SessionEvent::AssistantAttempt {
                seq,
                at: now_rfc3339(),
                turn: turn.clone(),
                error: error.to_owned(),
            },
            SessionEvent::TurnEnd {
                seq: seq + 1,
                at: now_rfc3339(),
                turn: turn.clone(),
                reason,
            },
        ])
    }

    /// A cancelled turn must not leave an assistant `tool_use` without a
    /// matching `tool_result`: strict OpenAI-compatible providers reject the
    /// next request.  Fill every call from `from` onward with a synthetic
    /// cancellation result, then close the turn.
    fn append_cancelled_tool_results(
        &mut self,
        calls: &[ToolCallInfo],
        from: usize,
        step_events: &mut Vec<SessionEvent>,
        turn: &TurnId,
    ) -> Result<(), AgentError> {
        for call in &calls[from..] {
            step_events.push(SessionEvent::ToolResult {
                seq: self.session.next_seq() + step_events.len() as u64,
                at: now_rfc3339(),
                turn: turn.clone(),
                tool_call_id: call.id.clone(),
                name: call.name.clone(),
                content: "turn cancelled before a tool result".into(),
                is_error: true,
            });
        }
        step_events.push(SessionEvent::TurnEnd {
            seq: self.session.next_seq() + step_events.len() as u64,
            at: now_rfc3339(),
            turn: turn.clone(),
            reason: TurnEndReason::Cancelled,
        });
        self.append_batch(std::mem::take(step_events))?;
        Ok(())
    }

    fn end_turn(&mut self, turn: &TurnId, reason: TurnEndReason) -> Result<(), AgentError> {
        self.append(SessionEvent::TurnEnd {
            seq: self.session.next_seq(),
            at: now_rfc3339(),
            turn: turn.clone(),
            reason,
        })
    }
}

fn tool_calls_of(content: &[ContentBlock]) -> Vec<ToolCallInfo> {
    content
        .iter()
        .filter_map(|block| match block {
            ContentBlock::ToolUse { id, name, input } => Some(ToolCallInfo {
                id: id.clone(),
                name: name.clone(),
                input: input.clone(),
            }),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
impl ApprovalPolicy {
    /// Test shim: approvals in these tests are not cancellable.
    pub(crate) async fn check_test(&self, tool: &str, input: &Value) -> Result<(), AgentError> {
        self.check(tool, input, &CancellationToken::new()).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dshr_llm::StopReason;
    use dshr_llm_mock::ScriptedProvider;
    use dshr_session_jsonl::SessionStore;
    use serde_json::json;
    use tempfile::TempDir;

    fn session(store: &SessionStore) -> Session {
        store
            .create("scripted", "test-model", "/tmp")
            .expect("session")
    }

    fn text_response(text: &str) -> Vec<StreamChunk> {
        vec![
            StreamChunk::Start {
                model: "test-model".into(),
            },
            StreamChunk::TextDelta { text: text.into() },
            StreamChunk::Done {
                stop_reason: StopReason::EndTurn,
            },
        ]
    }

    fn tool_response(name: &str, input: Value) -> Vec<StreamChunk> {
        vec![
            StreamChunk::Start {
                model: "test-model".into(),
            },
            StreamChunk::ToolUseStart {
                index: 0,
                id: "call_1".into(),
                name: name.into(),
            },
            StreamChunk::ToolInputDelta {
                index: 0,
                json: input.to_string(),
            },
            StreamChunk::Done {
                stop_reason: StopReason::ToolUse,
            },
        ]
    }

    fn agent(
        dir: &TempDir,
        responses: Vec<Vec<StreamChunk>>,
        policy: ApprovalPolicy,
        max_steps: usize,
    ) -> Agent {
        let store = Arc::new(SessionStore::new(dir.path().join("sessions")));
        let session = session(&store);
        let provider = Arc::new(ScriptedProvider::new("test-model", responses));
        Agent::new(
            provider,
            Arc::new(ToolRegistry::with_builtin()),
            store,
            session,
            policy,
            AgentConfig {
                system_prompt: "test".into(),
                max_steps,
                max_tokens: 64,
                output_limit: 30_000,
                compaction: None,
                budget: None,
            },
        )
    }

    fn policy(dir: &TempDir, mode: PermissionMode, approver: Arc<dyn Approver>) -> ApprovalPolicy {
        ApprovalPolicy {
            mode,
            workspace: dir.path().to_path_buf(),
            approver,
            preset: None,
            access: None,
            reviewer: None,
            review_audit: None,
            live_access: None,
        }
    }

    /// The pre-kernel policy, kept verbatim so the extraction into
    /// `dshr-kernels` is checked over every enum/boolean/input combination.
    fn reference_decide(policy: &ApprovalPolicy, tool: &str, input: &Value) -> Decision {
        let full_access = policy.access == Some(PermissionMode::DangerFull);
        if policy.access == Some(PermissionMode::ReadOnly)
            && !matches!(
                tool,
                "read" | "glob" | "grep" | "todo" | "present" | "ask_user"
            )
        {
            return Decision::Deny(format!("read-only access does not allow {tool} tools"));
        }
        if !full_access
            && let Some(preset) = policy.preset
            && !preset.allows(tool)
        {
            return Decision::Deny(format!(
                "{} mode does not allow {} tools",
                preset.label(),
                tool
            ));
        }
        let mode = if full_access {
            PermissionMode::DangerFull
        } else {
            policy.mode
        };
        match tool {
            "read" => {
                let Some(path) = input["path"].as_str() else {
                    return Decision::Deny("path is required".into());
                };
                if policy.inside_workspace(path) {
                    Decision::Allow
                } else {
                    Decision::Ask("path is outside the workspace".into())
                }
            }
            "glob" | "grep" => match input["path"].as_str() {
                Some(path) if !policy.inside_workspace(path) => {
                    Decision::Ask("search path is outside the workspace".into())
                }
                _ => Decision::Allow,
            },
            "todo" | "present" | "ask_user" => Decision::Allow,
            "apply_patch" => {
                if mode == PermissionMode::ReadOnly {
                    Decision::Ask("file modifications are disabled".into())
                } else {
                    Decision::Allow
                }
            }
            "write" | "edit" => {
                let Some(path) = input["path"].as_str() else {
                    return Decision::Deny("path is required".into());
                };
                let path = normalize(&resolve_path(&policy.workspace, path));
                if mode == PermissionMode::ReadOnly {
                    return Decision::Ask("file modifications are disabled".into());
                }
                if path.starts_with(&policy.workspace) {
                    Decision::Allow
                } else {
                    Decision::Ask("path is outside the workspace".into())
                }
            }
            "bash" => {
                if mode == PermissionMode::DangerFull {
                    Decision::Allow
                } else {
                    Decision::Ask("shell commands require approval".into())
                }
            }
            "subagent" | "workflow" | "team" | "schedule"
                if !full_access && policy.preset == Some(TurnPreset::Orchestration) =>
            {
                Decision::Allow
            }
            _ => Decision::Ask("unknown tool".into()),
        }
    }

    #[test]
    fn live_access_switches_the_policy_without_a_new_turn() {
        use std::sync::atomic::{AtomicU8, Ordering};

        let dir = tempfile::tempdir().expect("tempdir");
        let current = Arc::new(AtomicU8::new(1));
        let reader = Arc::clone(&current);
        let policy = ApprovalPolicy {
            mode: PermissionMode::ReadOnly,
            workspace: dir.path().to_path_buf(),
            approver: Arc::new(DenyApprover),
            preset: None,
            access: Some(PermissionMode::ReadOnly),
            reviewer: None,
            review_audit: None,
            live_access: Some(Arc::new(move || match reader.load(Ordering::SeqCst) {
                1 => Some(PermissionMode::ReadOnly),
                3 => Some(PermissionMode::DangerFull),
                _ => None,
            })),
        };
        let bash = json!({"command": "pwd"});
        assert!(matches!(policy.decide("bash", &bash), Decision::Deny(_)));

        // The same run, same policy: the next tool call sees Full access.
        current.store(3, Ordering::SeqCst);
        assert!(matches!(policy.decide("bash", &bash), Decision::Allow));

        // Full access is an explicit override, including read-only role presets.
        let mut question = policy.clone();
        question.preset = Some(TurnPreset::Question);
        assert!(matches!(
            question.decide("bash", &json!({})),
            Decision::Allow
        ));
        // The same applies to a snapshot taken at turn start (no live reader):
        // question mode + Full access must not ask again.
        let snapshot = ApprovalPolicy {
            mode: PermissionMode::ReadOnly,
            workspace: dir.path().to_path_buf(),
            approver: Arc::new(DenyApprover),
            preset: Some(TurnPreset::Question),
            access: Some(PermissionMode::DangerFull),
            reviewer: None,
            review_audit: None,
            live_access: None,
        };
        assert!(matches!(
            snapshot.decide("bash", &json!({})),
            Decision::Allow
        ));
    }

    /// The kernel must be observationally identical to the policy it replaced:
    /// same verdict and same user-facing reason for every finite input class.
    #[test]
    fn kernel_matches_the_original_policy_matrix() {
        let dir = tempfile::tempdir().expect("tempdir");
        let modes = [
            PermissionMode::ReadOnly,
            PermissionMode::WorkspaceWrite,
            PermissionMode::DangerFull,
            PermissionMode::AutoReview,
        ];
        let accesses = [
            None,
            Some(PermissionMode::ReadOnly),
            Some(PermissionMode::WorkspaceWrite),
            Some(PermissionMode::DangerFull),
            Some(PermissionMode::AutoReview),
        ];
        let presets = [
            None,
            Some(TurnPreset::Plan),
            Some(TurnPreset::Coding),
            Some(TurnPreset::Question),
            Some(TurnPreset::Orchestration),
        ];
        let tools = [
            "read",
            "glob",
            "grep",
            "todo",
            "present",
            "ask_user",
            "apply_patch",
            "write",
            "edit",
            "bash",
            "subagent",
            "workflow",
            "team",
            "schedule",
            "unknown",
            "Bash",
            "",
        ];
        let inputs = [
            json!({}),
            json!({"path": "a.txt"}),
            json!({"path": "../escape.txt"}),
            json!({"path": 7}),
        ];
        for mode in modes {
            for access in accesses {
                for preset in presets {
                    let policy = ApprovalPolicy {
                        mode,
                        workspace: dir.path().to_path_buf(),
                        approver: Arc::new(DenyApprover),
                        preset,
                        access,
                        reviewer: None,
                        review_audit: None,
                        live_access: None,
                    };
                    for tool in tools {
                        for input in &inputs {
                            assert_eq!(
                                policy.decide(tool, input),
                                reference_decide(&policy, tool, input),
                                "mode={mode:?} access={access:?} preset={preset:?} \
                                 tool={tool:?} input={input}"
                            );
                        }
                    }
                }
            }
        }
    }

    /// The pre-kernel write/edit branch compared the normalized candidate
    /// against the *raw* workspace while read compared normalized vs
    /// normalized.  Keep that difference for non-normalized workspaces.
    #[test]
    fn a_non_normalized_workspace_keeps_write_asking() {
        let dir = tempfile::tempdir().expect("tempdir");
        let raw = dir.path().join("nested").join("..");
        let policy = ApprovalPolicy {
            mode: PermissionMode::WorkspaceWrite,
            workspace: raw,
            approver: Arc::new(DenyApprover),
            preset: None,
            access: None,
            reviewer: None,
            review_audit: None,
            live_access: None,
        };
        let input = json!({"path": "a.txt"});
        assert_eq!(
            policy.decide("write", &input),
            reference_decide(&policy, "write", &input)
        );
        assert!(
            matches!(policy.decide("write", &input), Decision::Ask(_)),
            "write must keep asking for a non-normalized workspace"
        );
        assert!(
            matches!(policy.decide("read", &input), Decision::Allow),
            "read keeps the normalized-workspace comparison"
        );
    }

    #[tokio::test]
    async fn an_empty_completion_after_tools_asks_for_a_final_answer() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "hello").expect("write");
        let mut agent = agent(
            &dir,
            vec![
                tool_response("read", json!({"path": "a.txt"})),
                vec![
                    StreamChunk::Start {
                        model: "test-model".into(),
                    },
                    StreamChunk::Done {
                        stop_reason: StopReason::EndTurn,
                    },
                ],
                text_response("final answer"),
            ],
            policy(&dir, PermissionMode::DangerFull, Arc::new(AutoApprover)),
            4,
        );

        let report = agent
            .run_turn("read the file", CancellationToken::new(), &NullObserver)
            .await
            .expect("turn");
        assert_eq!(report.text, "final answer");
        assert_eq!(report.tool_calls, 1);
        assert_eq!(report.steps, 3);
    }

    #[tokio::test]
    async fn executes_tool_and_finishes() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "hello").expect("write");
        let mut agent = agent(
            &dir,
            vec![
                tool_response("read", json!({"path": "a.txt"})),
                text_response("done"),
            ],
            policy(&dir, PermissionMode::DangerFull, Arc::new(AutoApprover)),
            4,
        );

        let report = agent
            .run_turn("read the file", CancellationToken::new(), &NullObserver)
            .await
            .expect("turn");
        assert_eq!(report.text, "done");
        assert_eq!(report.tool_calls, 1);
        assert_eq!(report.steps, 2);

        let events = &agent.session().events;
        assert!(
            events
                .windows(2)
                .all(|pair| pair[1].seq() == pair[0].seq() + 1),
            "batched events must keep a contiguous sequence"
        );
        let result = events
            .iter()
            .find_map(|event| match event {
                SessionEvent::ToolResult { content, .. } => Some(content),
                _ => None,
            })
            .expect("tool result");
        assert!(result.contains("hello"), "{result}");
        assert!(agent.session().derive_messages().iter().any(|message| {
            message
                .content
                .iter()
                .any(|block| matches!(block, ContentBlock::ToolResult { .. }))
        }));
    }

    struct AnsweringObserver;

    #[async_trait]
    impl AgentObserver for AnsweringObserver {
        async fn on_question(&self, question: &str, options: &[String]) -> Option<String> {
            assert_eq!(question, "Color?");
            assert_eq!(options, vec!["red".to_owned(), "blue".to_owned()]);
            Some("blue".to_owned())
        }
    }

    #[tokio::test]
    async fn ask_user_is_answered_by_the_observer() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut agent = agent(
            &dir,
            vec![
                tool_response(
                    "ask_user",
                    json!({"question": "Color?", "options": ["red", "blue"]}),
                ),
                text_response("picked"),
            ],
            policy(&dir, PermissionMode::DangerFull, Arc::new(AutoApprover)),
            4,
        );
        let report = agent
            .run_turn("ask", CancellationToken::new(), &AnsweringObserver)
            .await
            .expect("turn");
        assert_eq!(report.text, "picked");
        let result = agent
            .session()
            .events
            .iter()
            .find_map(|event| match event {
                SessionEvent::ToolResult { content, .. } => Some(content.clone()),
                _ => None,
            })
            .expect("tool result");
        assert_eq!(result, "blue");
    }

    #[tokio::test]
    async fn ask_user_fails_closed_without_an_interface() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut agent = agent(
            &dir,
            vec![
                tool_response("ask_user", json!({"question": "Color?"})),
                text_response("no answer"),
            ],
            policy(&dir, PermissionMode::DangerFull, Arc::new(AutoApprover)),
            4,
        );
        agent
            .run_turn("ask", CancellationToken::new(), &NullObserver)
            .await
            .expect("turn");
        let failed = agent.session().events.iter().any(|event| {
            matches!(
                event,
                SessionEvent::ToolResult { content, is_error: true, .. }
                    if content.contains("unavailable")
            )
        });
        assert!(failed);
    }

    #[tokio::test]
    async fn denied_bash_becomes_error_result() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut agent = agent(
            &dir,
            vec![
                tool_response("bash", json!({"command": "echo hi"})),
                text_response("cannot run"),
            ],
            policy(&dir, PermissionMode::WorkspaceWrite, Arc::new(DenyApprover)),
            4,
        );

        let report = agent
            .run_turn("run", CancellationToken::new(), &NullObserver)
            .await
            .expect("turn");
        assert_eq!(report.text, "cannot run");
        let denied = agent.session().events.iter().any(|event| matches!(
            event,
            SessionEvent::ToolResult { is_error: true, content, .. } if content.contains("denied")
        ));
        assert!(denied);
    }

    #[tokio::test]
    async fn stops_at_max_steps() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join("a.txt"), "hello").expect("write");
        let mut agent = agent(
            &dir,
            vec![
                tool_response("read", json!({"path": "a.txt"})),
                tool_response("read", json!({"path": "a.txt"})),
            ],
            policy(&dir, PermissionMode::DangerFull, Arc::new(AutoApprover)),
            1,
        );

        let error = agent
            .run_turn("loop", CancellationToken::new(), &NullObserver)
            .await
            .expect_err("max steps");
        assert!(matches!(error, AgentError::MaxSteps));
        assert!(agent.session().events.iter().any(|event| matches!(
            event,
            SessionEvent::TurnEnd {
                reason: TurnEndReason::MaxSteps,
                ..
            }
        )));
    }

    #[tokio::test]
    async fn read_is_allowed_in_every_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        for mode in [
            PermissionMode::ReadOnly,
            PermissionMode::WorkspaceWrite,
            PermissionMode::DangerFull,
        ] {
            let policy = policy(&dir, mode, Arc::new(DenyApprover));
            policy
                .check_test("read", &json!({"path": "a.txt"}))
                .await
                .expect("read");
        }
    }

    #[tokio::test]
    async fn read_outside_workspace_requires_approval() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::ReadOnly, Arc::new(DenyApprover));
        let error = policy
            .check_test("read", &json!({"path": "/etc/hosts"}))
            .await
            .expect_err("outside read");
        assert!(matches!(error, AgentError::Denied(_)));
    }

    #[tokio::test]
    async fn search_tools_are_allowed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::ReadOnly, Arc::new(DenyApprover));
        for tool in ["glob", "grep", "todo", "present"] {
            policy
                .check_test(tool, &json!({"pattern": "x", "items": [], "paths": ["a"]}))
                .await
                .expect(tool);
        }
    }

    #[tokio::test]
    async fn write_inside_workspace_is_allowed() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::WorkspaceWrite, Arc::new(DenyApprover));
        policy
            .check_test("write", &json!({"path": "src/main.rs", "content": "x"}))
            .await
            .expect("write");
    }

    #[tokio::test]
    async fn write_outside_workspace_requires_approval() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::WorkspaceWrite, Arc::new(DenyApprover));
        let error = policy
            .check_test(
                "write",
                &json!({"path": "/tmp/outside.txt", "content": "x"}),
            )
            .await
            .expect_err("outside");
        assert!(matches!(error, AgentError::Denied(_)));
    }

    #[tokio::test]
    async fn write_outside_workspace_can_be_approved() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::WorkspaceWrite, Arc::new(AutoApprover));
        policy
            .check_test(
                "write",
                &json!({"path": "/tmp/outside.txt", "content": "x"}),
            )
            .await
            .expect("approved");
    }

    #[tokio::test]
    async fn read_only_mode_escalates_writes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::ReadOnly, Arc::new(DenyApprover));
        let error = policy
            .check_test(
                "edit",
                &json!({"path": "a.txt", "old_string": "a", "new_string": "b"}),
            )
            .await
            .expect_err("read only");
        assert!(matches!(error, AgentError::Denied(_)));
    }

    #[tokio::test]
    async fn bash_requires_approval_outside_danger_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        for mode in [PermissionMode::ReadOnly, PermissionMode::WorkspaceWrite] {
            let policy = policy(&dir, mode, Arc::new(DenyApprover));
            let error = policy
                .check_test("bash", &json!({"command": "echo hi"}))
                .await
                .expect_err("bash");
            assert!(matches!(error, AgentError::Denied(_)));
        }
    }

    #[tokio::test]
    async fn bash_is_allowed_in_danger_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::DangerFull, Arc::new(DenyApprover));
        policy
            .check_test("bash", &json!({"command": "echo hi"}))
            .await
            .expect("bash");
    }

    #[tokio::test]
    async fn ask_user_is_always_allowed() {
        let dir = tempfile::tempdir().expect("tempdir");
        for mode in [
            PermissionMode::ReadOnly,
            PermissionMode::WorkspaceWrite,
            PermissionMode::DangerFull,
        ] {
            let policy = policy(&dir, mode, Arc::new(DenyApprover));
            policy
                .check_test("ask_user", &json!({"question": "Color?"}))
                .await
                .expect("ask_user");
        }
    }

    #[tokio::test]
    async fn apply_patch_asks_in_read_only_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let read_only = policy(&dir, PermissionMode::ReadOnly, Arc::new(DenyApprover));
        let error = read_only
            .check_test(
                "apply_patch",
                &json!({"patch": "*** Begin Patch\n*** End Patch"}),
            )
            .await
            .expect_err("read only");
        assert!(matches!(error, AgentError::Denied(_)));
        let workspace_write = policy(&dir, PermissionMode::WorkspaceWrite, Arc::new(DenyApprover));
        workspace_write
            .check_test(
                "apply_patch",
                &json!({"patch": "*** Begin Patch\n*** End Patch"}),
            )
            .await
            .expect("workspace write");
    }

    #[tokio::test]
    async fn unknown_tool_escalates() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::DangerFull, Arc::new(DenyApprover));
        let error = policy
            .check_test("unknown", &json!({}))
            .await
            .expect_err("unknown");
        assert!(matches!(error, AgentError::Denied(_)));
    }

    #[tokio::test]
    async fn traversal_outside_workspace_escalates() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::WorkspaceWrite, Arc::new(DenyApprover));
        let error = policy
            .check_test("write", &json!({"path": "../escape.txt", "content": "x"}))
            .await
            .expect_err("escape");
        assert!(matches!(error, AgentError::Denied(_)));
    }

    #[tokio::test]
    async fn missing_path_is_rejected() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::DangerFull, Arc::new(DenyApprover));
        let error = policy
            .check_test("write", &json!({}))
            .await
            .expect_err("path");
        assert!(matches!(error, AgentError::Denied(_)));
    }

    #[tokio::test]
    async fn approval_summary_names_the_tool() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = policy(&dir, PermissionMode::WorkspaceWrite, Arc::new(DenyApprover));
        let error = policy
            .check_test("bash", &json!({"command": "echo hi"}))
            .await
            .expect_err("denied");
        let AgentError::Denied(reason) = error else {
            panic!("expected denial");
        };
        assert!(reason.contains("user denied"), "{reason}");
    }

    struct MockRunner;

    #[async_trait]
    impl SubagentRunner for MockRunner {
        async fn run(&self, prompt: String, _cancel: CancellationToken) -> Result<String, String> {
            Ok(format!("child:{prompt}"))
        }
    }

    #[tokio::test]
    async fn subagent_tool_returns_child_text() {
        use dshr_tools::Tool;
        let dir = tempfile::tempdir().expect("tempdir");
        let tool = SubagentTool::new(Arc::new(MockRunner));
        let ctx = dshr_tools::ToolCtx {
            cwd: dir.path().to_path_buf(),
            session_id: dshr_core::SessionId::new(),
            output_limit: 10_000,
            spill_dir: dir.path().join("spills"),
            cancel: CancellationToken::new(),
            prompt: None,
        };
        let outcome = tool
            .execute(&ctx, json!({"prompt": "task"}))
            .await
            .expect("subagent");
        assert_eq!(outcome.content, "child:task");
    }

    #[tokio::test]
    async fn cancellation_ends_turn() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut agent = agent(
            &dir,
            vec![text_response("never")],
            policy(&dir, PermissionMode::DangerFull, Arc::new(AutoApprover)),
            2,
        );
        let cancel = CancellationToken::new();
        cancel.cancel();

        let error = agent
            .run_turn("stop", cancel, &NullObserver)
            .await
            .expect_err("cancelled");
        assert!(matches!(error, AgentError::Cancelled));
        assert!(agent.session().events.iter().any(|event| matches!(
            event,
            SessionEvent::TurnEnd {
                reason: TurnEndReason::Cancelled,
                ..
            }
        )));
    }
    struct BlockingApprover {
        started: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl Approver for BlockingApprover {
        async fn approve(&self, _request: ApprovalRequest) -> bool {
            self.started.notify_one();
            std::future::pending::<bool>().await
        }
    }

    /// AGT-08: cancelling while an approval is pending must release the turn
    /// instead of waiting for the UI forever (TLA `ApprovalGate!Cancel`).
    #[tokio::test]
    async fn cancellation_clears_a_pending_approval() {
        let dir = tempfile::tempdir().expect("tempdir");
        let started = Arc::new(tokio::sync::Notify::new());
        let policy = ApprovalPolicy {
            mode: PermissionMode::WorkspaceWrite,
            workspace: dir.path().to_path_buf(),
            approver: Arc::new(BlockingApprover {
                started: Arc::clone(&started),
            }),
            preset: None,
            access: None,
            reviewer: None,
            review_audit: None,
            live_access: None,
        };
        let mut agent = agent(
            &dir,
            vec![tool_response("bash", json!({"command": "echo hi"}))],
            policy,
            2,
        );
        let cancel = CancellationToken::new();
        let mut turn = Box::pin(agent.run_turn("run", cancel.clone(), &NullObserver));
        tokio::select! {
            _ = started.notified() => {}
            result = &mut turn => panic!("turn finished before the approval was requested: {result:?}"),
        }
        cancel.cancel();
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), &mut turn)
            .await
            .expect("cancellation must unblock the pending approval");
        assert!(matches!(result, Err(AgentError::Cancelled)), "{result:?}");
        drop(turn);
        let results: Vec<_> = agent
            .session()
            .events
            .iter()
            .filter_map(|event| match event {
                SessionEvent::ToolResult {
                    content, is_error, ..
                } => Some((content.clone(), *is_error)),
                _ => None,
            })
            .collect();
        assert_eq!(
            results.len(),
            1,
            "one synthetic result keeps tool_use paired"
        );
        assert!(results[0].1, "the synthetic result must be an error");
        assert!(
            results[0].0.contains("cancelled"),
            "unexpected result: {}",
            results[0].0
        );
        assert!(agent.session().events.iter().any(|event| matches!(
            event,
            SessionEvent::TurnEnd {
                reason: TurnEndReason::Cancelled,
                ..
            }
        )));
        // The journal must still derive a valid assistant-tool_use →
        // user-tool_result pair; strict OpenAI-compatible providers reject a
        // dangling tool_use on the next turn.
        let messages = agent.session().derive_messages();
        assert!(
            messages
                .iter()
                .flat_map(|message| &message.content)
                .any(|block| matches!(
                    block,
                    ContentBlock::ToolResult { content, is_error: true, .. }
                        if content.contains("cancelled")
                ))
        );
    }

    struct CancelThenApprove {
        token: CancellationToken,
    }

    #[async_trait]
    impl Approver for CancelThenApprove {
        async fn approve(&self, _request: ApprovalRequest) -> bool {
            self.token.cancel();
            true
        }
    }

    /// A ready approval must not outrun a simultaneous cancel: the token
    /// checks around `on_tool_start` and before `tools.execute` are the last
    /// line of defence.
    #[tokio::test]
    async fn cancellation_wins_a_race_with_a_ready_approval() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cancel = CancellationToken::new();
        let policy = ApprovalPolicy {
            mode: PermissionMode::WorkspaceWrite,
            workspace: dir.path().to_path_buf(),
            approver: Arc::new(CancelThenApprove {
                token: cancel.clone(),
            }),
            preset: None,
            access: None,
            reviewer: None,
            review_audit: None,
            live_access: None,
        };
        let mut agent = agent(
            &dir,
            vec![tool_response("bash", json!({"command": "touch raced.txt"}))],
            policy,
            2,
        );
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            agent.run_turn("write", cancel, &NullObserver),
        )
        .await
        .expect("cancel must break the approval race");
        assert!(matches!(result, Err(AgentError::Cancelled)), "{result:?}");
        assert!(
            !dir.path().join("raced.txt").exists(),
            "the tool must not execute after cancellation"
        );
        assert!(agent.session().events.iter().any(|event| matches!(
            event,
            SessionEvent::ToolResult { is_error: true, content, .. }
                if content.contains("cancelled")
        )));
    }

    struct PendingQuestion {
        started: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl AgentObserver for PendingQuestion {
        async fn on_question(&self, _question: &str, _options: &[String]) -> Option<String> {
            self.started.notify_one();
            std::future::pending().await
        }
    }

    /// `ask_user` is an observer await like approval: cancellation must not
    /// leave the turn blocked on a question slot.
    #[tokio::test]
    async fn cancellation_clears_a_pending_question() {
        let dir = tempfile::tempdir().expect("tempdir");
        let started = Arc::new(tokio::sync::Notify::new());
        let observer = PendingQuestion {
            started: Arc::clone(&started),
        };
        let mut agent = agent(
            &dir,
            vec![tool_response(
                "ask_user",
                json!({"question": "Which one?", "options": ["a", "b"]}),
            )],
            policy(&dir, PermissionMode::DangerFull, Arc::new(AutoApprover)),
            2,
        );
        let cancel = CancellationToken::new();
        let mut turn = Box::pin(agent.run_turn("ask", cancel.clone(), &observer));
        tokio::select! {
            _ = started.notified() => {}
            result = &mut turn => panic!("turn finished before the question: {result:?}"),
        }
        cancel.cancel();
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), &mut turn)
            .await
            .expect("cancellation must unblock the pending question");
        assert!(matches!(result, Err(AgentError::Cancelled)), "{result:?}");
        drop(turn);
        assert!(agent.session().events.iter().any(|event| matches!(
            event,
            SessionEvent::ToolResult { is_error: true, content, .. }
                if content.contains("cancelled")
        )));
        assert!(agent.session().events.iter().any(|event| matches!(
            event,
            SessionEvent::TurnEnd {
                reason: TurnEndReason::Cancelled,
                ..
            }
        )));
    }

    #[test]
    fn budget_saturates_and_refuses() {
        let budget = Budget::new(10);
        assert!(budget.try_consume(4));
        assert!(budget.try_consume(6));
        assert!(!budget.try_consume(1));
        assert_eq!(budget.remaining(), 0);
    }

    #[tokio::test]
    async fn budget_exhaustion_stops_turn() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = Arc::new(SessionStore::new(dir.path().join("sessions")));
        let session = session(&store);
        let provider = Arc::new(ScriptedProvider::new(
            "test-model",
            vec![vec![
                StreamChunk::Start {
                    model: "test-model".into(),
                },
                StreamChunk::Usage {
                    usage: Usage {
                        input_tokens: 4,
                        output_tokens: 4,
                        ..Usage::default()
                    },
                },
                StreamChunk::TextDelta {
                    text: "hello".into(),
                },
                StreamChunk::Done {
                    stop_reason: StopReason::EndTurn,
                },
            ]],
        ));
        let mut agent = Agent::new(
            provider,
            Arc::new(ToolRegistry::new()),
            store,
            session,
            policy(&dir, PermissionMode::DangerFull, Arc::new(AutoApprover)),
            AgentConfig {
                system_prompt: "test".into(),
                max_steps: 2,
                max_tokens: 64,
                output_limit: 10_000,
                compaction: None,
                budget: Some(Arc::new(Budget::new(5))),
            },
        );
        let error = agent
            .run_turn("hi", CancellationToken::new(), &NullObserver)
            .await
            .expect_err("budget");
        assert!(matches!(error, AgentError::BudgetExceeded));
    }

    #[test]
    fn preset_roles_have_distinct_tool_allowlists() {
        assert!(TurnPreset::Plan.allows("read"));
        assert!(!TurnPreset::Plan.allows("bash"));
        assert!(!TurnPreset::Plan.allows("write"));
        assert!(TurnPreset::Question.allows("grep"));
        assert!(!TurnPreset::Question.allows("todo"));
        assert!(TurnPreset::Orchestration.allows("subagent"));
        assert!(!TurnPreset::Orchestration.allows("edit"));
        assert!(TurnPreset::Coding.allows("bash"));
        assert_eq!(
            TurnPreset::Plan.permission_mode(PermissionMode::DangerFull),
            PermissionMode::ReadOnly
        );
        assert_eq!(
            TurnPreset::Coding.permission_mode(PermissionMode::DangerFull),
            PermissionMode::DangerFull
        );
    }
    #[tokio::test]
    async fn plan_preset_denies_writes_even_with_an_auto_approver() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = ApprovalPolicy {
            mode: PermissionMode::WorkspaceWrite,
            workspace: dir.path().to_path_buf(),
            approver: Arc::new(AutoApprover),
            preset: Some(TurnPreset::Plan),
            access: None,
            reviewer: None,
            review_audit: None,
            live_access: None,
        };
        assert!(
            policy
                .check_test("read", &serde_json::json!({"path": "README.md"}))
                .await
                .is_ok()
        );
        assert!(matches!(
            policy
                .check_test("write", &serde_json::json!({"path": "x", "content": "y"}))
                .await,
            Err(AgentError::Denied(_))
        ));
        assert!(matches!(
            policy
                .check_test("bash", &serde_json::json!({"command": "ls"}))
                .await,
            Err(AgentError::Denied(_))
        ));
    }
    #[tokio::test]
    async fn read_only_access_denies_mutations_with_an_auto_approver() {
        let dir = tempfile::tempdir().expect("tempdir");
        let policy = ApprovalPolicy {
            mode: PermissionMode::ReadOnly,
            workspace: dir.path().to_path_buf(),
            approver: Arc::new(AutoApprover),
            preset: None,
            access: Some(PermissionMode::ReadOnly),
            reviewer: None,
            review_audit: None,
            live_access: None,
        };
        assert!(
            policy
                .check_test("read", &serde_json::json!({"path": "x"}))
                .await
                .is_ok()
        );
        assert!(matches!(
            policy
                .check_test("edit", &serde_json::json!({"path": "x"}))
                .await,
            Err(AgentError::Denied(_))
        ));
        assert!(matches!(
            policy
                .check_test("bash", &serde_json::json!({"command": "ls"}))
                .await,
            Err(AgentError::Denied(_))
        ));
    }
}

#[cfg(test)]
mod auto_review_tests {
    use super::*;

    use std::sync::Mutex;

    struct FixedReviewer {
        allow: bool,
    }

    #[async_trait]
    impl Reviewer for FixedReviewer {
        async fn review(&self, _request: &ApprovalRequest) -> ReviewDecision {
            if self.allow {
                ReviewDecision::allow("inside the workspace")
            } else {
                ReviewDecision::deny("destructive command")
            }
        }
    }

    #[derive(Default)]
    struct MemoryAudit {
        records: Mutex<Vec<ReviewRecord>>,
    }

    impl ReviewAudit for MemoryAudit {
        fn record(&self, record: &ReviewRecord) {
            self.records.lock().expect("lock").push(record.clone());
        }
    }

    fn policy(
        dir: &tempfile::TempDir,
        reviewer: Arc<dyn Reviewer>,
        audit: Arc<MemoryAudit>,
    ) -> ApprovalPolicy {
        ApprovalPolicy {
            mode: PermissionMode::WorkspaceWrite,
            workspace: dir.path().to_path_buf(),
            // A reviewer must fully replace the human; a deny approver proves
            // the approval path was never taken.
            approver: Arc::new(DenyApprover),
            preset: None,
            access: Some(PermissionMode::AutoReview),
            reviewer: Some(reviewer),
            review_audit: Some(audit),
            live_access: None,
        }
    }

    #[tokio::test]
    async fn an_allowing_reviewer_replaces_the_human_approver() {
        let dir = tempfile::tempdir().expect("tempdir");
        let audit = Arc::new(MemoryAudit::default());
        let policy = policy(
            &dir,
            Arc::new(FixedReviewer { allow: true }),
            Arc::clone(&audit),
        );
        assert!(
            policy
                .check_test("bash", &serde_json::json!({"command": "echo hi"}))
                .await
                .is_ok()
        );
        let records = audit.records.lock().expect("lock");
        assert_eq!(records.len(), 1);
        assert!(records[0].allow);
        assert_eq!(records[0].tool, "bash");
    }

    #[tokio::test]
    async fn a_denying_reviewer_denies_and_records_the_reason() {
        let dir = tempfile::tempdir().expect("tempdir");
        let audit = Arc::new(MemoryAudit::default());
        let policy = policy(
            &dir,
            Arc::new(FixedReviewer { allow: false }),
            Arc::clone(&audit),
        );
        let error = policy
            .check_test("bash", &serde_json::json!({"command": "rm -rf /"}))
            .await
            .expect_err("denied");
        assert!(error.to_string().contains("destructive command"), "{error}");
        let records = audit.records.lock().expect("lock");
        assert_eq!(records.len(), 1);
        assert!(!records[0].allow);
        assert_eq!(records[0].reason, "destructive command");
    }

    #[tokio::test]
    async fn a_read_tool_never_reaches_the_reviewer() {
        let dir = tempfile::tempdir().expect("tempdir");
        let audit = Arc::new(MemoryAudit::default());
        let policy = policy(
            &dir,
            Arc::new(FixedReviewer { allow: false }),
            Arc::clone(&audit),
        );
        assert!(
            policy
                .check_test("read", &serde_json::json!({"path": "x"}))
                .await
                .is_ok()
        );
        assert!(audit.records.lock().expect("lock").is_empty());
    }
}
