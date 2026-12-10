//! Per-session turn runtime: event bus, pending approvals/questions and the
//! optional `auto_review` reviewer.
//!
//! Extracted from the server root (W2). A `Runtime` exists per session; the
//! turn handlers create it lazily and the shell receives `ServerEvent`s from it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use dshr_agent::{
    AgentObserver, ApprovalRequest, Approver, PermissionMode, ReviewAudit, ReviewDecision,
    ReviewRecord, Reviewer, ToolCallInfo, TurnPreset,
};
use dshr_llm::{LlmProvider, Message, Request as LlmRequest, StreamChunk, Usage};
use dshr_tools::{ToolOutcome, UserPrompt};
use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::{Mutex, broadcast, oneshot};
use tokio_util::sync::CancellationToken;

pub(crate) struct Runtime {
    pub(crate) tx: broadcast::Sender<ServerEvent>,
    pub(crate) cancel: Mutex<Option<CancellationToken>>,
    pub(crate) approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub(crate) approval_counter: Arc<AtomicU64>,
    pub(crate) questions: Arc<Mutex<HashMap<String, oneshot::Sender<String>>>>,
    pub(crate) question_counter: Arc<AtomicU64>,
    pub(crate) busy: AtomicBool,
    /// One self-POST drain at a time; the busy flag flips only when that
    /// request reaches start_turn, which leaves a small race window.
    pub(crate) draining: AtomicBool,
    /// Last preset/access chosen for this session; a turn without explicit
    /// fields inherits them, so a reload or a second client keeps the mode.
    pub(crate) preset: Mutex<Option<TurnPreset>>,
    pub(crate) access: Mutex<Option<PermissionMode>>,
    /// Sync mirror of `access` for the agent's per-tool-call policy reader:
    /// changing access mid-turn must take effect without waiting for the next
    /// `start_turn` snapshot.
    pub(crate) live_access: Arc<RwLock<Option<PermissionMode>>>,
}

impl Runtime {
    pub(crate) fn new() -> Self {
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

pub(crate) struct BroadcastObserver {
    pub(crate) tx: broadcast::Sender<ServerEvent>,
    pub(crate) questions: Arc<Mutex<HashMap<String, oneshot::Sender<String>>>>,
    pub(crate) counter: Arc<AtomicU64>,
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

pub(crate) struct HttpApprover {
    pub(crate) tx: broadcast::Sender<ServerEvent>,
    pub(crate) approvals: Arc<Mutex<HashMap<String, oneshot::Sender<bool>>>>,
    pub(crate) counter: Arc<AtomicU64>,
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
        // A human may close the tab or fall asleep: without a timeout the turn
        // waits forever, `busy` stays true and every new turn gets 409. A
        // timeout is a denial, which the journal records like any other.
        let approved = wait_for_answer(answer, APPROVAL_TIMEOUT).await;
        drop(slot);
        approved
    }
}

/// How long a turn waits for a human approval before treating it as denied.
const APPROVAL_TIMEOUT: Duration = Duration::from_secs(600);

/// Waits for the human's answer, treating a timeout as a denial.
async fn wait_for_answer(answer: tokio::sync::oneshot::Receiver<bool>, timeout: Duration) -> bool {
    tokio::time::timeout(timeout, answer)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or(false)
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

pub(crate) struct LlmReviewer {
    provider: Arc<dyn LlmProvider>,
}

impl LlmReviewer {
    pub(crate) fn new(provider: Arc<dyn LlmProvider>) -> Self {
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
        // Deterministic denials run before the LLM: indirect prompt injection
        // must not talk the reviewer into `rm -rf` or a force push. The model
        // can only narrow (allow -> ask), never widen this list.
        if let Some(why) = destructive_command(request.tool.as_str(), &request.input) {
            return ReviewDecision::deny(why);
        }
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

/// Obviously destructive shell commands never reach the LLM reviewer.
fn destructive_command(tool: &str, input: &Value) -> Option<&'static str> {
    if tool != "bash" {
        return None;
    }
    let command = input["command"].as_str().unwrap_or_default();
    let lowered = command.to_ascii_lowercase();
    const PATTERNS: [(&str, &str); 12] = [
        ("rm -rf", "removing a tree"),
        ("rm -fr", "removing a tree"),
        ("git reset --hard", "discarding committed work"),
        ("git push --force", "force pushing"),
        ("git push -f", "force pushing"),
        ("git clean -fdx", "wiping untracked files"),
        ("mkfs", "formatting a filesystem"),
        ("dd if=", "raw disk writes"),
        ("shutdown", "shutting the machine down"),
        ("reboot", "rebooting the machine"),
        ("chmod -r 777 /", "world-writable root"),
        (":(){", "fork bomb"),
    ];
    PATTERNS
        .iter()
        .find(|(pattern, _)| lowered.contains(pattern))
        .map(|(_, why)| *why)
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
pub(crate) struct FileReviewAudit {
    pub(crate) path: PathBuf,
    pub(crate) session: String,
    pub(crate) tx: broadcast::Sender<ServerEvent>,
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

#[cfg(test)]
mod answer_tests {
    use super::*;

    #[tokio::test]
    async fn an_unanswered_approval_times_out_to_denial() {
        let (respond, answer) = tokio::sync::oneshot::channel();
        let approved = wait_for_answer(answer, Duration::from_millis(20)).await;
        assert!(!approved);
        drop(respond);
    }

    #[tokio::test]
    async fn an_answer_is_honoured() {
        let (respond, answer) = tokio::sync::oneshot::channel();
        respond.send(true).expect("send");
        assert!(wait_for_answer(answer, Duration::from_secs(5)).await);
        let (respond, answer) = tokio::sync::oneshot::channel();
        respond.send(false).expect("send");
        assert!(!wait_for_answer(answer, Duration::from_secs(5)).await);
    }
}

#[cfg(test)]
mod review_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn destructive_shell_commands_are_denied_without_the_llm() {
        for command in [
            "rm -rf /tmp/x",
            "git reset --hard HEAD~3",
            "git push --force origin main",
            "mkfs.ext4 /dev/sda1",
            "dd if=/dev/zero of=/dev/sda",
            "chmod -R 777 /",
        ] {
            assert!(
                destructive_command("bash", &json!({"command": command})).is_some(),
                "{command}"
            );
        }
        assert!(destructive_command("bash", &json!({"command": "ls -la"})).is_none());
        assert!(destructive_command("read", &json!({"command": "rm -rf /"})).is_none());
    }
}
