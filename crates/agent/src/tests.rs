// unwrap-audit: test-file
//! Agent tests: policy matrix, turn loop, tools, subagents and auto-review.

impl ApprovalPolicy {
    /// Test shim: approvals in these tests are not cancellable.
    pub(crate) async fn check_test(&self, tool: &str, input: &Value) -> Result<(), AgentError> {
        self.check(tool, input, &CancellationToken::new()).await
    }
}

use super::*;
use crate::approval::{Decision, normalize};
use dshr_llm::StopReason;
use dshr_llm_mock::ScriptedProvider;
use dshr_session_jsonl::SessionStore;
use dshr_tools::resolve_path;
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

/// Since the symlink fix the workspace is resolved through the filesystem, so
/// a non-normalized workspace (`nested/..`) no longer changes the answer: both
/// read and write resolve inside the same real directory. The legacy
/// `reference_decide` keeps the old asymmetry, so this case is intentionally
/// left out of the matrix comparison.
#[test]
fn a_non_normalized_workspace_resolves_to_the_real_workspace() {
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
    assert!(
        matches!(policy.decide("write", &input), Decision::Allow),
        "write resolves through the real workspace"
    );
    assert!(
        matches!(policy.decide("read", &input), Decision::Allow),
        "read resolves through the real workspace"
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
    let denied = agent.session().events.iter().any(|event| {
        matches!(
            event,
            SessionEvent::ToolResult { is_error: true, content, .. } if content.contains("denied")
        )
    });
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

#[cfg(unix)]
#[tokio::test]
async fn symlink_outside_workspace_requires_approval() {
    let dir = tempfile::tempdir().expect("tempdir");
    let outside = tempfile::tempdir().expect("outside");
    std::fs::write(outside.path().join("secret"), "s").expect("secret");
    std::os::unix::fs::symlink(outside.path(), dir.path().join("link")).expect("symlink");
    let policy = policy(&dir, PermissionMode::WorkspaceWrite, Arc::new(DenyApprover));
    let error = policy
        .check_test("read", &json!({"path": "link/secret"}))
        .await
        .expect_err("read through a symlink");
    assert!(matches!(error, AgentError::Denied(_)));
    let error = policy
        .check_test("write", &json!({"path": "link/new.txt", "content": "x"}))
        .await
        .expect_err("write through a symlink");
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
