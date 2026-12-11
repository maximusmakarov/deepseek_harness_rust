#![forbid(unsafe_code)]
//! Agent loop: stream a model response, execute tool calls, repeat.
//!
//! The loop is provider-neutral and UI-neutral. Observers receive streamed text
//! and tool lifecycle events; approvals are delegated to an [`Approver`].

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use async_trait::async_trait;
use dshr_core::{DshrError, TurnId};
use dshr_llm::{BlockAssembler, ContentBlock, LlmError, LlmProvider, Request, StreamChunk, Usage};
use dshr_session::{Session, SessionEvent, TurnEndReason, now_rfc3339};
use dshr_session_jsonl::SessionStore;
use dshr_tools::{ToolCtx, ToolOutcome, ToolRegistry};
use futures_util::StreamExt;
use serde_json::Value;
use thiserror::Error;
use tokio_util::sync::CancellationToken;

mod approval;
mod title;

pub use approval::{
    ApprovalPolicy, ApprovalRequest, Approver, AutoApprover, DenyApprover, LiveAccess, ReviewAudit,
    ReviewDecision, ReviewRecord, Reviewer,
};
pub use title::generate_title;

#[derive(Debug, Error)]
pub enum AgentError {
    #[error("cancelled")]
    Cancelled,

    #[error("denied: {0}")]
    Denied(String),

    #[error(
        "maximum steps reached (the turn stopped early; send a follow-up message to continue, or raise --max-steps)"
    )]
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
mod tests;
