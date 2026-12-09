//! Pure, dependency-free decision kernels.
//!
//! This crate exists so the safety-critical part of the tool approval policy is
//! a total function over plain data: no I/O, no allocation and no `unsafe`.
//! The agent adapts strings/JSON into [`ToolClass`], [`Mode`] and [`PathState`],
//! then maps the returned [`Reason`] back to the user-facing message.  The
//! Anneal unit is the scalar guard [`read_only_allowed_code`]; the full
//! [`decide_code`] and the [`decide`] wrapper are covered by the matrix test
//! and the TLA `ApprovalGate` model, not by Anneal.
//!
//! Keep [`read_only_allowed_code`] call-free: the Anneal `AutoProve` lane
//! verifies acyclic, call-free scalar bodies.

#![no_std]
#![forbid(unsafe_code)]

/// Sandbox/approval mode of the turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Legacy read-only mode: mutating tools escalate to approval.
    ReadOnly,
    /// Workspace-write mode: out-of-workspace paths escalate.
    WorkspaceWrite,
    /// Full access: shell commands do not ask.
    DangerFull,
    /// Workspace-write plus an automatic reviewer.
    AutoReview,
}

/// Permission category of one tool name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolClass {
    Read,
    Glob,
    Grep,
    Todo,
    Present,
    AskUser,
    ApplyPatch,
    Write,
    Edit,
    Bash,
    Subagent,
    Workflow,
    Team,
    Schedule,
    Unknown,
}

impl ToolClass {
    /// Maps the wire tool name to its policy category.  The mapping lives next
    /// to the kernel so tests can enumerate every category; [`decide_code`] is
    /// call-free, so Anneal verifies it without a `str` argument.
    #[must_use]
    pub fn from_name(name: &str) -> Self {
        match name {
            "read" => Self::Read,
            "glob" => Self::Glob,
            "grep" => Self::Grep,
            "todo" => Self::Todo,
            "present" => Self::Present,
            "ask_user" => Self::AskUser,
            "apply_patch" => Self::ApplyPatch,
            "write" => Self::Write,
            "edit" => Self::Edit,
            "bash" => Self::Bash,
            "subagent" => Self::Subagent,
            "workflow" => Self::Workflow,
            "team" => Self::Team,
            "schedule" => Self::Schedule,
            _ => Self::Unknown,
        }
    }
}

impl Mode {
    /// Stable scalar code used by the Anneal-verified core.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::ReadOnly => 0,
            Self::WorkspaceWrite => 1,
            Self::DangerFull => 2,
            Self::AutoReview => 3,
        }
    }
}

impl ToolClass {
    /// Stable scalar code used by the Anneal-verified core.  Renumbering these
    /// codes requires re-running the proof.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::Read => 0,
            Self::Glob => 1,
            Self::Grep => 2,
            Self::Todo => 3,
            Self::Present => 4,
            Self::AskUser => 5,
            Self::ApplyPatch => 6,
            Self::Write => 7,
            Self::Edit => 8,
            Self::Bash => 9,
            Self::Subagent => 10,
            Self::Workflow => 11,
            Self::Team => 12,
            Self::Schedule => 13,
            Self::Unknown => 14,
        }
    }
}

/// Result of the policy decision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Ask,
    Deny,
}

/// Why a decision was reached.  `None` means [`Verdict::Allow`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    None,
    ReadOnlyAccess,
    PresetDenied,
    PathRequired,
    OutsideWorkspace,
    ModificationsDisabled,
    ShellApproval,
    UnknownTool,
}

/// One decision together with its reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    pub verdict: Verdict,
    pub reason: Reason,
}

/// Path facts the policy needs.  `present` distinguishes a missing `path`
/// argument from one that resolves outside the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PathState {
    pub present: bool,
    pub inside: bool,
}

/// The already-decoded policy inputs.  `preset_denies` is
/// `preset.is_some_and(|p| !p.allows(tool))`; `preset_orchestration` is
/// `preset == Some(TurnPreset::Orchestration)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PolicyInputs {
    pub mode: Mode,
    pub read_only_access: bool,
    pub preset_denies: bool,
    pub preset_orchestration: bool,
}

/// Tools that the explicit read-only access level lets through without asking.
#[must_use]
pub const fn read_only_access_allows(tool: ToolClass) -> bool {
    matches!(
        tool,
        ToolClass::Read
            | ToolClass::Glob
            | ToolClass::Grep
            | ToolClass::Todo
            | ToolClass::Present
            | ToolClass::AskUser
    )
}

/// The scalar form of the read-only allowlist.  This is the unit Anneal
/// verifies: it is call-free, uses only `u8` and `bool`, and decides whether an
/// explicit read-only access level may run a tool without asking.
#[must_use]
pub const fn read_only_allowed_code(tool: u8) -> bool {
    // The read tools are codes 0..=5 by `ToolClass::code`; a single range
    // check keeps the body acyclic and precise enough for `AutoProve`.
    // `the_read_codes_are_contiguous` pins the ordering.
    tool <= TOOL_ASK_USER
}

/// Outcome codes returned by the decision core.  `decide_code` returns `u8`
/// rather than an enum: constructing a fieldless enum lowers to
/// `AggregateAdtEnum`, which alpha.16 routes to Profile v2, and enum arguments
/// are outside the `AutoProve` domain.
pub const OUTCOME_ALLOW: u8 = 0;
pub const OUTCOME_DENY_READ_ONLY: u8 = 1;
pub const OUTCOME_DENY_PRESET: u8 = 2;
pub const OUTCOME_DENY_PATH: u8 = 3;
pub const OUTCOME_ASK_OUTSIDE: u8 = 4;
pub const OUTCOME_ASK_MODIFICATIONS: u8 = 5;
pub const OUTCOME_ASK_SHELL: u8 = 6;
pub const OUTCOME_ASK_UNKNOWN: u8 = 7;

pub const MODE_READ_ONLY: u8 = 0;
pub const MODE_DANGER_FULL: u8 = 2;

pub const TOOL_READ: u8 = 0;
pub const TOOL_GLOB: u8 = 1;
pub const TOOL_GREP: u8 = 2;
pub const TOOL_TODO: u8 = 3;
pub const TOOL_PRESENT: u8 = 4;
pub const TOOL_ASK_USER: u8 = 5;
pub const TOOL_APPLY_PATCH: u8 = 6;
pub const TOOL_WRITE: u8 = 7;
pub const TOOL_EDIT: u8 = 8;
pub const TOOL_BASH: u8 = 9;
pub const TOOL_SUBAGENT: u8 = 10;
pub const TOOL_WORKFLOW: u8 = 11;
pub const TOOL_TEAM: u8 = 12;
pub const TOOL_SCHEDULE: u8 = 13;

/// The full decision core: a total function over `u8` codes and `bool`s.
/// It is matrix-tested but not the Anneal unit; the struct-taking [`decide`]
/// wrapper below maps the numeric outcome to [`Decision`].
#[must_use]
pub const fn decide_code(
    mode: u8,
    read_only_access: bool,
    preset_denies: bool,
    preset_orchestration: bool,
    tool: u8,
    path_present: bool,
    path_inside: bool,
) -> u8 {
    if read_only_access && !read_only_allowed_code(tool) {
        OUTCOME_DENY_READ_ONLY
    } else if preset_denies {
        OUTCOME_DENY_PRESET
    } else if tool == TOOL_READ {
        if !path_present {
            OUTCOME_DENY_PATH
        } else if path_inside {
            OUTCOME_ALLOW
        } else {
            OUTCOME_ASK_OUTSIDE
        }
    } else if tool == TOOL_GLOB || tool == TOOL_GREP {
        if path_present && !path_inside {
            OUTCOME_ASK_OUTSIDE
        } else {
            OUTCOME_ALLOW
        }
    } else if tool == TOOL_TODO || tool == TOOL_PRESENT || tool == TOOL_ASK_USER {
        OUTCOME_ALLOW
    } else if tool == TOOL_APPLY_PATCH {
        if mode == MODE_READ_ONLY {
            OUTCOME_ASK_MODIFICATIONS
        } else {
            OUTCOME_ALLOW
        }
    } else if tool == TOOL_WRITE || tool == TOOL_EDIT {
        if !path_present {
            OUTCOME_DENY_PATH
        } else if mode == MODE_READ_ONLY {
            OUTCOME_ASK_MODIFICATIONS
        } else if path_inside {
            OUTCOME_ALLOW
        } else {
            OUTCOME_ASK_OUTSIDE
        }
    } else if tool == TOOL_BASH {
        if mode == MODE_DANGER_FULL {
            OUTCOME_ALLOW
        } else {
            OUTCOME_ASK_SHELL
        }
    } else if tool == TOOL_SUBAGENT
        || tool == TOOL_WORKFLOW
        || tool == TOOL_TEAM
        || tool == TOOL_SCHEDULE
    {
        if preset_orchestration {
            OUTCOME_ALLOW
        } else {
            OUTCOME_ASK_UNKNOWN
        }
    } else {
        OUTCOME_ASK_UNKNOWN
    }
}

/// The approval decision for one tool call.
///
/// This is the exact policy of `ApprovalPolicy::decide` before the reason is
/// rendered into a human-readable string.
#[must_use]
pub const fn decide(policy: PolicyInputs, tool: ToolClass, path: PathState) -> Decision {
    match decide_code(
        policy.mode.code(),
        policy.read_only_access,
        policy.preset_denies,
        policy.preset_orchestration,
        tool.code(),
        path.present,
        path.inside,
    ) {
        OUTCOME_ALLOW => Decision {
            verdict: Verdict::Allow,
            reason: Reason::None,
        },
        OUTCOME_DENY_READ_ONLY => Decision {
            verdict: Verdict::Deny,
            reason: Reason::ReadOnlyAccess,
        },
        OUTCOME_DENY_PRESET => Decision {
            verdict: Verdict::Deny,
            reason: Reason::PresetDenied,
        },
        OUTCOME_DENY_PATH => Decision {
            verdict: Verdict::Deny,
            reason: Reason::PathRequired,
        },
        OUTCOME_ASK_OUTSIDE => Decision {
            verdict: Verdict::Ask,
            reason: Reason::OutsideWorkspace,
        },
        OUTCOME_ASK_MODIFICATIONS => Decision {
            verdict: Verdict::Ask,
            reason: Reason::ModificationsDisabled,
        },
        OUTCOME_ASK_SHELL => Decision {
            verdict: Verdict::Ask,
            reason: Reason::ShellApproval,
        },
        OUTCOME_ASK_UNKNOWN => Decision {
            verdict: Verdict::Ask,
            reason: Reason::UnknownTool,
        },
        _ => Decision {
            verdict: Verdict::Ask,
            reason: Reason::UnknownTool,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_TOOLS: [ToolClass; 15] = [
        ToolClass::Read,
        ToolClass::Glob,
        ToolClass::Grep,
        ToolClass::Todo,
        ToolClass::Present,
        ToolClass::AskUser,
        ToolClass::ApplyPatch,
        ToolClass::Write,
        ToolClass::Edit,
        ToolClass::Bash,
        ToolClass::Subagent,
        ToolClass::Workflow,
        ToolClass::Team,
        ToolClass::Schedule,
        ToolClass::Unknown,
    ];

    #[test]
    fn the_read_codes_are_contiguous() {
        assert_eq!(
            [
                TOOL_READ,
                TOOL_GLOB,
                TOOL_GREP,
                TOOL_TODO,
                TOOL_PRESENT,
                TOOL_ASK_USER,
            ],
            [0, 1, 2, 3, 4, 5]
        );
        assert_eq!(TOOL_APPLY_PATCH, 6);
    }

    #[test]
    fn the_scalar_allowlist_matches_the_enum_helper() {
        for tool in ALL_TOOLS {
            assert_eq!(
                read_only_allowed_code(tool.code()),
                read_only_access_allows(tool),
                "{tool:?}"
            );
        }
    }

    #[test]
    fn read_only_denies_exactly_the_non_allowlisted_tools() {
        for tool in ALL_TOOLS {
            let outcome = decide_code(
                MODE_DANGER_FULL,
                true,
                false,
                false,
                tool.code(),
                true,
                true,
            );
            assert_eq!(
                outcome == OUTCOME_DENY_READ_ONLY,
                !read_only_access_allows(tool),
                "{tool:?}"
            );
        }
    }

    #[test]
    fn preset_denial_precedes_the_tool_match() {
        for tool in ALL_TOOLS {
            assert_eq!(
                decide_code(MODE_DANGER_FULL, false, true, true, tool.code(), true, true),
                OUTCOME_DENY_PRESET,
                "{tool:?}"
            );
        }
    }
}
