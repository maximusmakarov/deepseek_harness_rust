//! Approval policy: which tool calls may run without a human.
//!
//! The policy combines the server mode, the turn preset, the explicit access
//! level and (for `auto_review`) a reviewer; every decision can be audited.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use serde_json::Value;
use tokio_util::sync::CancellationToken;

use dshr_kernels::Mode as KernelMode;
use dshr_kernels::{PathState, PolicyInputs, Reason, ToolClass};

use dshr_tools::resolve_path;

use super::{AgentError, PermissionMode, TurnPreset};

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
    pub(crate) async fn check(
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

    pub(crate) fn inside_workspace(&self, path: &str) -> bool {
        let path = real_path(&self.workspace, path);
        path.starts_with(real_workspace(&self.workspace))
    }

    pub(crate) fn decide(&self, tool: &str, input: &Value) -> Decision {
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
            // Symlinks must not launder an outside path into the workspace: a
            // `ln -s ~/.ssh ws/l` plus `read ws/l/id_rsa` would otherwise pass
            // the lexical check and skip approval. Resolve the real path for
            // every tool class (nonexistent targets resolve through their
            // closest existing ancestor).
            self.inside_workspace(path)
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
pub(crate) enum Decision {
    Allow,
    Ask(String),
    Deny(String),
}


/// Resolves `path` against `base` and then through the filesystem, so a symlink
/// cannot make an outside file look like it lives inside the workspace.
///
/// A path that does not exist yet is resolved through its closest existing
/// ancestor and the remaining components are appended verbatim (the target of
/// `write`/`edit` is usually new).
pub(crate) fn real_path(base: &Path, path: &str) -> PathBuf {
    normalize(&canonical_or_ancestor(&resolve_path(base, path)))
}

/// The workspace itself may sit behind a symlink (`/var` on macOS, a linked
/// home directory); compare against its real path, not the configured one.
pub(crate) fn real_workspace(workspace: &Path) -> PathBuf {
    normalize(&canonical_or_ancestor(workspace))
}

fn canonical_or_ancestor(path: &Path) -> PathBuf {
    let mut suffix = Vec::new();
    let mut cursor = path;
    loop {
        if let Ok(real) = std::fs::canonicalize(cursor) {
            let mut out = real;
            for part in suffix.iter().rev() {
                out.push(part);
            }
            return out;
        }
        match cursor.file_name() {
            Some(name) => {
                suffix.push(name.to_os_string());
                cursor = match cursor.parent() {
                    Some(parent) => parent,
                    None => return path.to_path_buf(),
                };
            }
            None => return path.to_path_buf(),
        }
    }
}

pub(crate) fn normalize(path: &Path) -> PathBuf {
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

pub(crate) fn summarize(tool: &str, input: &Value) -> String {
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
