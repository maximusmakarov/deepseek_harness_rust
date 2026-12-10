//! Request/response shapes and small view models the shell talks in.
//!
//! Pure data: the shell state module keeps only the composition of views.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;


#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct SessionSummary {
    #[serde(default)]
    pub(crate) cwd: String,
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) title: Option<String>,
    pub(crate) created_at: String,
    pub(crate) model: String,
    pub(crate) turns: usize,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct SessionsResponse {
    pub(crate) sessions: Vec<SessionSummary>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct SessionResponse {
    #[serde(default)]
    pub(crate) session: Option<SessionHeader>,
    pub(crate) messages: Vec<Message>,
    #[serde(default)]
    pub(crate) usage: UsageView,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct UsageView {
    #[serde(default)]
    pub(crate) input_tokens: u64,
    #[serde(default)]
    pub(crate) output_tokens: u64,
    #[serde(default)]
    pub(crate) cache_creation_input_tokens: u64,
    #[serde(default)]
    pub(crate) cache_read_input_tokens: u64,
    #[serde(default)]
    pub(crate) last_input_tokens: u64,
    #[serde(default)]
    pub(crate) steps: u64,
    #[serde(default)]
    pub(crate) llm_ms: u64,
}

impl UsageView {
    pub(crate) fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
}

/// Percent-encode one path segment exactly as `encodeURIComponent` does.
///
/// Config-form entry ids are plugin ids and may be scoped (`@scope/name`);
/// the server names the file with the same encoding, so raw interpolation
/// would address a different (or invalid) route.
pub(crate) fn encode_path_segment(value: &str) -> String {
    js_sys::encode_uri_component(value)
        .as_string()
        .unwrap_or_else(|| value.to_owned())
}

pub(crate) fn format_tokens(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.1}m", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}k", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Message {
    pub(crate) role: String,
    pub(crate) content: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct ToolInfo {
    pub(crate) name: String,
    pub(crate) description: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct ActiveModel {
    #[serde(default)]
    pub(crate) provider: String,
    #[serde(default)]
    pub(crate) model: String,
    #[serde(default)]
    pub(crate) reasoning_effort: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ProviderModel {
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) name: Option<String>,
    #[serde(default)]
    pub(crate) context_window: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ProviderInfo {
    pub(crate) id: String,
    pub(crate) display_name: String,
    #[serde(default)]
    pub(crate) models: Vec<ProviderModel>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct PluginInfoView {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) version: String,
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) homepage: String,
    #[serde(default)]
    pub(crate) repository: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct PermissionResponse {
    #[serde(default)]
    pub(crate) preset: Option<String>,
    #[serde(default)]
    pub(crate) access: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct ProvidersResponse {
    #[serde(default)]
    pub(crate) active: ActiveModel,
    #[serde(default)]
    pub(crate) providers: Vec<ProviderInfo>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct HealthResponse {
    pub(crate) version: String,
    /// UI language from the server; absent on servers that predate it.
    #[serde(default)]
    pub(crate) language: Option<String>,
    /// Highest access level the server was started with.
    #[serde(default)]
    pub(crate) permission_mode: Option<String>,
    /// Local identity fields served for the Account section.
    #[serde(default)]
    pub(crate) home: String,
    #[serde(default)]
    pub(crate) workspace: String,
    #[serde(default)]
    pub(crate) profile: String,
    #[serde(default)]
    pub(crate) license: String,
    #[serde(default)]
    pub(crate) desktop: bool,
    #[serde(default = "enabled_by_default")]
    pub(crate) credential_onboarding: bool,
    /// Default role preset for new sessions; absent on older servers.
    #[serde(default)]
    pub(crate) default_preset: Option<String>,
    /// Enter sends the composer text; absent means enabled.
    #[serde(default = "enabled_by_default")]
    pub(crate) enter_to_send: bool,
}

pub(crate) fn enabled_by_default() -> bool {
    true
}

/// Client-side projection of the health handshake: everything the Account and
/// General sections report without a second round-trip.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct AccountInfo {
    pub(crate) version: String,
    pub(crate) home: String,
    pub(crate) workspace: String,
    pub(crate) profile: String,
    pub(crate) license: String,
    pub(crate) desktop: bool,
    pub(crate) credential_onboarding: bool,
    pub(crate) permission_mode: String,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct UiConfigResponse {
    #[serde(default)]
    pub(crate) language: String,
    #[serde(default = "coding_preset")]
    pub(crate) default_preset: String,
    #[serde(default = "enabled_by_default")]
    pub(crate) enter_to_send: bool,
}

pub(crate) fn coding_preset() -> String {
    "coding".to_owned()
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct DesktopUpdateResponse {
    #[serde(default)]
    pub(crate) available: bool,
    #[serde(default)]
    pub(crate) channel: String,
    #[serde(default)]
    pub(crate) status: Option<Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ToolsResponse {
    pub(crate) tools: Vec<ToolInfo>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct PackageHit {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) version: String,
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) category: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub(crate) struct SearchConfigResponse {
    #[serde(default)]
    pub(crate) configured: bool,
    #[serde(default)]
    pub(crate) source: String,
    #[serde(default)]
    pub(crate) api_key_masked: String,
    #[serde(default)]
    pub(crate) base_url: String,
    #[serde(default)]
    pub(crate) env_override: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ModelConfigResponse {
    #[serde(default)]
    pub(crate) active_provider: String,
    pub(crate) model: String,
    #[serde(default)]
    pub(crate) reasoning_effort: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct PackagesResponse {
    pub(crate) packages: Vec<PackageHit>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct InstalledPlugin {
    pub(crate) name: String,
    pub(crate) enabled: bool,
    /// npm package behind the alias and its installed version; both are null
    /// for file plugins.
    #[serde(default)]
    pub(crate) package: Option<String>,
    #[serde(default)]
    pub(crate) version: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct PluginUpdateEntry {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) latest: String,
    #[serde(default)]
    pub(crate) error: String,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct PluginUpdatesResponse {
    #[serde(default)]
    pub(crate) plugins: Vec<PluginUpdateEntry>,
}

/// Latest registry version of one installed plugin (empty when the check
/// failed, with the error kept for the card).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct PluginUpdate {
    pub(crate) latest: String,
    pub(crate) error: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum UpdateState {
    Unknown,
    Current,
    Available(String),
    Failed,
}

/// What an installed card may say about updates. `Unknown` means the user has
/// not run the registry check yet, so the card stays quiet.
pub(crate) fn update_state(installed: &str, update: Option<&PluginUpdate>) -> UpdateState {
    let Some(update) = update else {
        return UpdateState::Unknown;
    };
    if !update.error.is_empty() {
        return UpdateState::Failed;
    }
    if update.latest.is_empty() || update.latest == installed {
        UpdateState::Current
    } else {
        UpdateState::Available(update.latest.clone())
    }
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ReviewSummary {
    pub(crate) average: f64,
    pub(crate) count: usize,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ReviewsResponse {
    pub(crate) plugins: BTreeMap<String, ReviewSummary>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct RatingsResponse {
    pub(crate) ratings: BTreeMap<String, u8>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct InstalledResponse {
    pub(crate) plugins: Vec<InstalledPlugin>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct ClientHalfInfo {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) package: Option<String>,
    pub(crate) entry: String,
    pub(crate) platform: String,
    #[serde(default)]
    pub(crate) immediately: bool,
    #[serde(default)]
    pub(crate) bundle: String,
    #[serde(default)]
    pub(crate) inject: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct ClientsResponse {
    #[serde(default)]
    pub(crate) clients: Vec<ClientHalfInfo>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct LivePlugin {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) enabled: bool,
    #[serde(default)]
    pub(crate) running: bool,
    #[serde(default)]
    pub(crate) generation: u64,
    #[serde(default)]
    pub(crate) tools: Vec<String>,
    #[serde(default)]
    pub(crate) error: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct PluginStatusResponse {
    #[serde(default)]
    pub(crate) plugins: Vec<LivePlugin>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct NewSessionResponse {
    pub(crate) session: SessionHeader,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct SessionHeader {
    pub(crate) id: String,
    #[serde(default)]
    pub(crate) cwd: String,
}

/// File opened through an owner callback (`openFile`) in the shell inspector.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct FilePreview {
    pub(crate) path: String,
    pub(crate) content: String,
    pub(crate) error: String,
    pub(crate) loading: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ApprovalInfo {
    pub(crate) id: String,
    pub(crate) tool: String,
    pub(crate) summary: String,
    pub(crate) reason: String,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct QuestionInfo {
    pub(crate) id: String,
    pub(crate) question: String,
    pub(crate) options: Vec<String>,
}


#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub(crate) struct DirEntry {
    pub(crate) name: String,
    pub(crate) path: String,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct DirListing {
    #[allow(dead_code)]
    pub(crate) path: String,
    pub(crate) entries: Vec<DirEntry>,
}
