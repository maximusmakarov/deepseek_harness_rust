//! Composer modes: the preset and access option tables, their labels and the
//! persisted defaults, plus the Enter-to-send rule.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct PresetOption {
    pub(crate) key: &'static str,
    pub(crate) label: &'static str,
    pub(crate) role: &'static str,
    pub(crate) description: &'static str,
}

pub(crate) const PRESET_OPTIONS: [PresetOption; 4] = [
    PresetOption {
        key: "plan",
        label: "Plan",
        role: "Planner",
        description: "Read-only analysis; no edits, patches or shell commands.",
    },
    PresetOption {
        key: "coding",
        label: "Coding",
        role: "Engineer",
        description: "Edit the workspace and run commands with approvals.",
    },
    PresetOption {
        key: "question",
        label: "Question",
        role: "Researcher",
        description: "Answer questions from read-only inspection.",
    },
    PresetOption {
        key: "orchestration",
        label: "Orchestration",
        role: "Orchestrator",
        description: "Decompose work and delegate; no direct edits or shell.",
    },
];

pub(crate) fn preset_options(query: &str) -> Vec<PresetOption> {
    let query = query.trim().to_lowercase();
    PRESET_OPTIONS
        .into_iter()
        .filter(|option| {
            query.is_empty()
                || option.key.starts_with(&query)
                || option.label.to_lowercase().starts_with(&query)
        })
        .collect()
}

pub(crate) fn preset_label(key: &str) -> &'static str {
    PRESET_OPTIONS
        .iter()
        .find(|option| option.key == key)
        .map_or("Coding", |option| option.label)
}

pub(crate) fn preset_role(key: &str) -> &'static str {
    PRESET_OPTIONS
        .iter()
        .find(|option| option.key == key)
        .map_or("Engineer", |option| option.role)
}

pub(crate) fn preset_icon(key: &str) -> &'static str {
    match key {
        "plan" => "shield",
        "coding" => "code",
        "question" => "help",
        _ => "network",
    }
}

/// Account rows show an em dash instead of an empty cell when the server has
/// not reported a field (e.g. an older server without the identity handshake).
pub(crate) fn or_dash(value: &str) -> String {
    if value.trim().is_empty() {
        "—".to_owned()
    } else {
        value.to_owned()
    }
}

/// New sessions start as Coding until the health handshake reports the home's
/// `ui.default_preset`; the per-session choice is persisted by the server.
pub(crate) fn initial_preset() -> String {
    "coding".to_owned()
}

#[derive(Clone, Copy)]
pub(crate) struct AccessOption {
    pub(crate) key: &'static str,
    pub(crate) label: &'static str,
    pub(crate) description: &'static str,
    pub(crate) experimental: bool,
}

pub(crate) const ACCESS_OPTIONS: [AccessOption; 4] = [
    AccessOption {
        key: "read_only",
        label: "Read only",
        description: "Inspect files; edits and shell are denied.",
        experimental: false,
    },
    AccessOption {
        key: "workspace_write",
        label: "Workspace write",
        description: "Edit inside the workspace; shell asks for approval.",
        experimental: false,
    },
    AccessOption {
        key: "danger_full",
        label: "Full access",
        description: "All tools and shell without approval.",
        experimental: false,
    },
    AccessOption {
        key: "auto_review",
        label: "Auto review",
        description: "Experimental automatic approval review.",
        experimental: true,
    },
];

pub(crate) fn access_label(key: &str) -> &'static str {
    ACCESS_OPTIONS
        .iter()
        .find(|option| option.key == key)
        .map_or("Workspace write", |option| option.label)
}

pub(crate) fn access_available(server: &str, key: &str) -> bool {
    match key {
        "read_only" => true,
        "workspace_write" => server != "read_only",
        "danger_full" => server != "read_only",
        // Auto review needs the same workspace server; a read-only server has
        // nothing for a reviewer to decide.
        "auto_review" => server != "read_only",
        _ => false,
    }
}

/// Enter submits when the setting is on; Ctrl/Cmd+Enter always submits so
/// turning the setting off never removes the keyboard shortcut.
pub(crate) fn sends_on_enter(enabled: bool, shift: bool, meta: bool, ctrl: bool, composing: bool) -> bool {
    !shift && !composing && (enabled || meta || ctrl)
}

pub(crate) fn initial_access() -> String {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item("dshr-access").ok().flatten())
        .filter(|value| ACCESS_OPTIONS.iter().any(|option| option.key == value))
        .unwrap_or_else(|| "workspace_write".to_owned())
}

pub(crate) fn store_access(value: &str) {
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.set_item("dshr-access", value);
    }
}

