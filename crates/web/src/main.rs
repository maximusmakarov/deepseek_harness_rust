use std::cell::RefCell;

mod models;
mod onboarding;
mod ui;

use models::ModelsSettings;
use onboarding::Onboarding;
use ui::chat::{ChatNode, ToolCallView, build_chat_nodes, diff_line_class, tool_diff_preview};
use ui::icons::Icon;
use ui::layout::{scroll_messages_to_bottom, session_day};
use ui::markdown::Markdown;

use gloo_net::http::{Request, RequestBuilder};
use leptos::prelude::*;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::BTreeMap;
use wasm_bindgen::JsCast;
use wasm_bindgen::closure::Closure;
use wasm_bindgen_futures::spawn_local;
use web_sys::{EventSource, MessageEvent};

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct SessionSummary {
    id: String,
    #[serde(default)]
    title: Option<String>,
    created_at: String,
    model: String,
    turns: usize,
}

#[derive(Clone, Debug, Deserialize)]
struct SessionsResponse {
    sessions: Vec<SessionSummary>,
}

#[derive(Clone, Debug, Deserialize)]
struct SessionResponse {
    messages: Vec<Message>,
    #[serde(default)]
    usage: UsageView,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
struct UsageView {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_creation_input_tokens: u64,
    #[serde(default)]
    cache_read_input_tokens: u64,
    #[serde(default)]
    last_input_tokens: u64,
    #[serde(default)]
    steps: u64,
    #[serde(default)]
    llm_ms: u64,
}

impl UsageView {
    fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
}

fn format_tokens(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.1}m", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}k", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}

#[derive(Clone, Debug, Deserialize)]
struct Message {
    role: String,
    content: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct ToolInfo {
    name: String,
    description: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct ActiveModel {
    #[serde(default)]
    provider: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    reasoning_effort: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct ProviderModel {
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    context_window: Option<u64>,
}

#[derive(Clone, Debug, Deserialize)]
struct ProviderInfo {
    id: String,
    display_name: String,
    #[serde(default)]
    models: Vec<ProviderModel>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct PluginInfoView {
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    repository: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct PermissionResponse {
    #[serde(default)]
    preset: Option<String>,
    #[serde(default)]
    access: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct ProvidersResponse {
    #[serde(default)]
    active: ActiveModel,
    #[serde(default)]
    providers: Vec<ProviderInfo>,
}

#[derive(Clone, Debug, Deserialize)]
struct HealthResponse {
    version: String,
    /// UI language from the server; absent on servers that predate it.
    #[serde(default)]
    language: Option<String>,
    /// Highest access level the server was started with.
    #[serde(default)]
    permission_mode: Option<String>,
    /// Local identity fields served for the Account section.
    #[serde(default)]
    home: String,
    #[serde(default)]
    workspace: String,
    #[serde(default)]
    profile: String,
    #[serde(default)]
    license: String,
    #[serde(default)]
    desktop: bool,
    #[serde(default = "enabled_by_default")]
    credential_onboarding: bool,
    /// Default role preset for new sessions; absent on older servers.
    #[serde(default)]
    default_preset: Option<String>,
    /// Enter sends the composer text; absent means enabled.
    #[serde(default = "enabled_by_default")]
    enter_to_send: bool,
}

fn enabled_by_default() -> bool {
    true
}

/// Client-side projection of the health handshake: everything the Account and
/// General sections report without a second round-trip.
#[derive(Clone, Debug, Default, PartialEq)]
struct AccountInfo {
    version: String,
    home: String,
    workspace: String,
    profile: String,
    license: String,
    desktop: bool,
    credential_onboarding: bool,
    permission_mode: String,
}

/// Applies one health reply to the shell signals. Both the startup handshake
/// and the manual refresh go through here so the permission clamping and the
/// Account projection cannot drift apart.
#[allow(clippy::too_many_arguments)]
fn apply_health(
    health: HealthResponse,
    version: RwSignal<String>,
    lang: RwSignal<dshr_i18n::Lang>,
    account: RwSignal<AccountInfo>,
    server_access: RwSignal<String>,
    access: RwSignal<String>,
    default_preset: RwSignal<String>,
    preset: RwSignal<String>,
    current: RwSignal<Option<String>>,
    enter_to_send: RwSignal<bool>,
) {
    version.set(health.version.clone());
    if let Some(code) = &health.language {
        lang.set(dshr_i18n::Lang::parse(code));
    }
    let preset_default = health
        .default_preset
        .clone()
        .filter(|value| PRESET_OPTIONS.iter().any(|option| option.key == value))
        .unwrap_or_else(|| "coding".to_owned());
    default_preset.set(preset_default.clone());
    enter_to_send.set(health.enter_to_send);
    // The default is the *new-session* preset: an already open session keeps
    // the mode the user picked (and persisted) for it.
    if current.get_untracked().is_none() {
        preset.set(preset_default);
    }
    account.set(AccountInfo {
        version: health.version,
        home: health.home,
        workspace: health.workspace,
        profile: health.profile,
        license: health.license,
        desktop: health.desktop,
        credential_onboarding: health.credential_onboarding,
        permission_mode: health.permission_mode.clone().unwrap_or_default(),
    });
    if let Some(mode) = health.permission_mode {
        server_access.set(mode.clone());
        if !access_available(&mode, &access.get_untracked()) {
            let fallback = if mode == "read_only" {
                "read_only"
            } else {
                "workspace_write"
            };
            access.set(fallback.to_owned());
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
struct UiConfigResponse {
    #[serde(default)]
    language: String,
    #[serde(default = "coding_preset")]
    default_preset: String,
    #[serde(default = "enabled_by_default")]
    enter_to_send: bool,
}

fn coding_preset() -> String {
    "coding".to_owned()
}

#[derive(Clone, Debug, Default, Deserialize)]
struct DesktopUpdateResponse {
    #[serde(default)]
    available: bool,
    #[serde(default)]
    channel: String,
    #[serde(default)]
    status: Option<Value>,
}

#[derive(Clone, Debug, Deserialize)]
struct ToolsResponse {
    tools: Vec<ToolInfo>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct PackageHit {
    name: String,
    #[serde(default)]
    version: String,
    description: String,
    #[serde(default)]
    category: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct SearchConfigResponse {
    #[serde(default)]
    configured: bool,
    #[serde(default)]
    source: String,
    #[serde(default)]
    api_key_masked: String,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    env_override: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct ModelConfigResponse {
    #[serde(default)]
    active_provider: String,
    model: String,
    #[serde(default)]
    reasoning_effort: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct PackagesResponse {
    packages: Vec<PackageHit>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct InstalledPlugin {
    name: String,
    enabled: bool,
    /// npm package behind the alias and its installed version; both are null
    /// for file plugins.
    #[serde(default)]
    package: Option<String>,
    #[serde(default)]
    version: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct PluginUpdateEntry {
    name: String,
    #[serde(default)]
    latest: String,
    #[serde(default)]
    error: String,
}

#[derive(Clone, Debug, Deserialize)]
struct PluginUpdatesResponse {
    #[serde(default)]
    plugins: Vec<PluginUpdateEntry>,
}

/// Latest registry version of one installed plugin (empty when the check
/// failed, with the error kept for the card).
#[derive(Clone, Debug, Default, PartialEq)]
struct PluginUpdate {
    latest: String,
    error: String,
}

#[derive(Clone, Debug, PartialEq)]
enum UpdateState {
    Unknown,
    Current,
    Available(String),
    Failed,
}

/// What an installed card may say about updates. `Unknown` means the user has
/// not run the registry check yet, so the card stays quiet.
fn update_state(installed: &str, update: Option<&PluginUpdate>) -> UpdateState {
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
struct ReviewSummary {
    average: f64,
    count: usize,
}

#[derive(Clone, Debug, Deserialize)]
struct ReviewsResponse {
    plugins: BTreeMap<String, ReviewSummary>,
}

#[derive(Clone, Debug, Deserialize)]
struct RatingsResponse {
    ratings: BTreeMap<String, u8>,
}

#[derive(Clone, Debug, Deserialize)]
struct InstalledResponse {
    plugins: Vec<InstalledPlugin>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct ClientHalfInfo {
    name: String,
    #[serde(default)]
    package: Option<String>,
    entry: String,
    platform: String,
    #[serde(default)]
    immediately: bool,
    #[serde(default)]
    bundle: String,
    #[serde(default)]
    inject: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct ClientsResponse {
    #[serde(default)]
    clients: Vec<ClientHalfInfo>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct LivePlugin {
    name: String,
    #[serde(default)]
    enabled: bool,
    #[serde(default)]
    running: bool,
    #[serde(default)]
    generation: u64,
    #[serde(default)]
    tools: Vec<String>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
struct PluginStatusResponse {
    #[serde(default)]
    plugins: Vec<LivePlugin>,
}

#[derive(Clone, Debug, Deserialize)]
struct NewSessionResponse {
    session: SessionHeader,
}

#[derive(Clone, Debug, Deserialize)]
struct SessionHeader {
    id: String,
}

/// File opened through an owner callback (`openFile`) in the shell inspector.
#[derive(Clone, Debug, PartialEq)]
struct FilePreview {
    path: String,
    content: String,
    error: String,
    loading: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct ApprovalInfo {
    id: String,
    tool: String,
    summary: String,
    reason: String,
}

#[derive(Clone, Debug, PartialEq)]
struct QuestionInfo {
    id: String,
    question: String,
    options: Vec<String>,
}

type FeedListener = Closure<dyn FnMut(MessageEvent)>;
type EventSourceListener = (EventSource, FeedListener);

thread_local! {
    static SOURCE: RefCell<Option<EventSourceListener>> = const { RefCell::new(None) };
    /// Window listener that mediates between the shell and the plugin iframe.
    /// Kept alive for the whole page, because the frame is recreated per panel.
    static PANEL_LISTENER: RefCell<Option<FeedListener>> = const { RefCell::new(None) };
    /// Sidebar session feed (C5.4): one SSE connection per page, with its
    /// listeners kept alive next to the `EventSource`.
    static SESSION_FEED: RefCell<Option<(EventSource, FeedListener, FeedListener)>> =
        const { RefCell::new(None) };
}

/// Copies one chat node's text and reports the outcome in the status line.
fn copy_node_text(nodes: RwSignal<Vec<ChatNode>>, index: usize, status: RwSignal<String>) {
    let text = nodes
        .get_untracked()
        .get(index)
        .map(|node| node.text.clone())
        .unwrap_or_default();
    if text.is_empty() {
        return;
    }
    let Some(window) = web_sys::window() else {
        return;
    };
    let promise = window.navigator().clipboard().write_text(&text);
    spawn_local(async move {
        match wasm_bindgen_futures::JsFuture::from(promise).await {
            Ok(_) => status.set("copied".into()),
            Err(_) => status.set("copy failed".into()),
        }
    });
}

fn close_events() {
    SOURCE.with(|slot| {
        if let Some((source, _)) = slot.borrow_mut().take() {
            source.close();
        }
    });
}

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(App);
}

/// `?plugin=<name>` deep link: open that plugin's panel once the client list
/// arrives (and connect automatically, since the token came with the link).
fn initial_panel() -> Option<String> {
    web_sys::window()
        .and_then(|window| window.location().search().ok())
        .and_then(|search| web_sys::UrlSearchParams::new_with_str(&search).ok())
        .and_then(|params| params.get("plugin"))
        .filter(|name| !name.trim().is_empty())
}

fn initial_token() -> String {
    if let Some(window) = web_sys::window()
        && let Ok(search) = window.location().search()
        && let Ok(params) = web_sys::UrlSearchParams::new_with_str(&search)
        && let Some(token) = params.get("token")
    {
        let token = token.trim().to_owned();
        store_token(&token);
        return token;
    }
    stored_token()
}

/// Merges one live session summary into the sidebar list.
///
/// A known id is replaced in place (title/turns/usage change over time); a new
/// one is inserted newest-first so the list follows the journal, not the poll.
fn merge_session_summary(sessions: &mut Vec<SessionSummary>, incoming: SessionSummary) {
    if let Some(existing) = sessions
        .iter_mut()
        .find(|session| session.id == incoming.id)
    {
        *existing = incoming;
        return;
    }
    let index = sessions
        .iter()
        .position(|session| session.created_at < incoming.created_at)
        .unwrap_or(sessions.len());
    sessions.insert(index, incoming);
}

/// One `session` feed frame (`{"type":"session","session":{...}}`).
fn parse_session_feed(data: &str) -> Option<SessionSummary> {
    let value: Value = serde_json::from_str(data).ok()?;
    if value["type"].as_str() != Some("session") {
        return None;
    }
    serde_json::from_value(value["session"].clone()).ok()
}

/// Add the token query only when the shell has an explicit token. Loopback
/// shells authenticate their EventSource with the same-origin session cookie.
pub(crate) fn events_url(path: &str, token: &str) -> String {
    if token.trim().is_empty() {
        path.to_owned()
    } else {
        format!(
            "{path}?token={}",
            js_sys::encode_uri_component(token)
        )
    }
}

/// Live sidebar: the server pushes one `session` frame per created, renamed or
/// finished session, and `resync` when the shell fell behind.
fn connect_session_feed(token: String, sessions: RwSignal<Vec<SessionSummary>>) {
    let url = events_url("/v1/sessions/events", &token);
    let Ok(source) = EventSource::new(&url) else {
        return;
    };
    let on_session = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let Some(data) = event.data().as_string() else {
            return;
        };
        if let Ok(value) = serde_json::from_str::<Value>(&data)
            && let Some(removed) = value["removed"].as_str()
        {
            sessions.update(|list| list.retain(|session| session.id != removed));
            return;
        }
        if let Some(summary) = parse_session_feed(&data) {
            sessions.update(|list| merge_session_summary(list, summary));
        }
    });
    let token_resync = token.clone();
    let on_resync = Closure::<dyn FnMut(MessageEvent)>::new(move |_event: MessageEvent| {
        let token = token_resync.clone();
        spawn_local(async move {
            if let Ok(data) = get_json::<SessionsResponse>("/v1/sessions", &token).await {
                sessions.set(data.sessions);
            }
        });
    });
    let _ = source.add_event_listener_with_callback("session", on_session.as_ref().unchecked_ref());
    let _ = source.add_event_listener_with_callback("resync", on_resync.as_ref().unchecked_ref());
    SESSION_FEED.with(|slot| {
        *slot.borrow_mut() = Some((source, on_session, on_resync));
    });
}

const DRAFT_PREFIX: &str = "dshr-draft:";

fn draft_key(session: &str) -> String {
    format!("{DRAFT_PREFIX}{session}")
}

fn load_draft(session: &str) -> String {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(&draft_key(session)).ok().flatten())
        .unwrap_or_default()
}

fn save_draft(session: &str, text: &str) {
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return;
    };
    let key = draft_key(session);
    if text.is_empty() {
        let _ = storage.remove_item(&key);
    } else {
        let _ = storage.set_item(&key, text);
    }
}

fn clear_draft(session: &str) {
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.remove_item(&draft_key(session));
    }
}

fn stored_token() -> String {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item("dshr-token").ok().flatten())
        .unwrap_or_default()
}

fn store_token(token: &str) {
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.set_item("dshr-token", token);
    }
}

/// Add the bearer header only for an explicit token. A loopback server
/// authenticates the same-origin shell with its HttpOnly cookie instead.
pub(crate) fn with_auth(request: RequestBuilder, token: &str) -> RequestBuilder {
    if token.trim().is_empty() {
        request
    } else {
        request.header("Authorization", &format!("Bearer {token}"))
    }
}

async fn get_json<T: DeserializeOwned>(path: &str, token: &str) -> Result<T, String> {
    let response = with_auth(Request::get(path), token)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!(
            "HTTP {}: {}",
            response.status(),
            response.status_text()
        ));
    }
    response
        .json::<T>()
        .await
        .map_err(|error| error.to_string())
}

async fn post_json<T: DeserializeOwned>(
    path: &str,
    token: &str,
    body: &Value,
) -> Result<T, String> {
    let response = with_auth(Request::post(path), token)
        .header("Content-Type", "application/json")
        .json(body)
        .map_err(|error| error.to_string())?
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!(
            "HTTP {}: {}",
            response.status(),
            response.status_text()
        ));
    }
    response
        .json::<T>()
        .await
        .map_err(|error| error.to_string())
}

async fn put_json<T: DeserializeOwned>(
    path: &str,
    token: &str,
    body: &Value,
) -> Result<T, String> {
    let response = with_auth(Request::put(path), token)
        .header("Content-Type", "application/json")
        .json(body)
        .map_err(|error| error.to_string())?
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!(
            "HTTP {}: {}",
            response.status(),
            response.status_text()
        ));
    }
    response
        .json::<T>()
        .await
        .map_err(|error| error.to_string())
}

async fn patch_json<T: DeserializeOwned>(
    path: &str,
    token: &str,
    body: &Value,
) -> Result<T, String> {
    let response = with_auth(Request::patch(path), token)
        .header("Content-Type", "application/json")
        .json(body)
        .map_err(|error| error.to_string())?
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!(
            "HTTP {}: {}",
            response.status(),
            response.status_text()
        ));
    }
    response
        .json::<T>()
        .await
        .map_err(|error| error.to_string())
}

async fn delete_request(path: &str, token: &str) -> Result<(), String> {
    let response = with_auth(Request::delete(path), token)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!(
            "HTTP {}: {}",
            response.status(),
            response.status_text()
        ));
    }
    Ok(())
}

/// One slot registered by a plugin's client half.
///
/// A registration is rendered by its own iframe placed in the shell region the
/// slot name maps to (`region` comes from the bridge's DSH slot vocabulary
/// table). That is what lets a slot appear in the sidebar, a settings dialog or
/// under a message instead of as a tab inside one plugin panel.
#[derive(Clone, Debug, PartialEq)]
struct ClientSlot {
    plugin: String,
    name: String,
    id: String,
    title: String,
    order: i64,
    region: String,
    /// Reference slot kind (`single`/`list`/`keyed`/`chain`/`hoc`).
    kind: String,
    /// Shadowing priority (lower renders) and the keyed registration key.
    priority: i64,
    key: String,
    /// Child slot keys the entry declared; they mount through the parent anchor.
    children: Vec<String>,
}

/// One nested-slot anchor reported by a parent frame (`renderSlot` child).
#[derive(Clone, Debug, PartialEq)]
struct SlotAnchor {
    id: String,
    host: String,
    slot: String,
    owner_props: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Reference chain slot election state: candidates in render order, the index of
/// the frame currently mounted (the owner-renderer mounts ONE at a time), and
/// whether that frame won the election. `generation` re-elects when the owner
/// share changes (session switch, node data).
#[derive(Clone, Debug, PartialEq)]
struct ChainInstance {
    candidates: Vec<ClientSlot>,
    occurrence: String,
    token: String,
    index: usize,
    winner: bool,
    generation: String,
}

/// Shell state shared by slot-frame components through the Leptos context.
#[derive(Clone, Copy)]
struct UiState {
    slots: RwSignal<Vec<ClientSlot>>,
    token: RwSignal<String>,
    theme: RwSignal<String>,
    versions: RwSignal<BTreeMap<String, u32>>,
    /// Nested-slot anchors, keyed by the parent frame token.
    anchors: RwSignal<BTreeMap<String, Vec<SlotAnchor>>>,
    /// Chain election state, keyed by `<slot>|<occurrence>`.
    chains: RwSignal<BTreeMap<String, ChainInstance>>,
    /// Frame token -> error message for renderers whose frame crashed. A failed
    /// keyed-cell winner yields to the shell's built-in renderer (C5.2).
    renderer_errors: RwSignal<BTreeMap<String, String>>,
    /// Nested child frames: frame token -> (parent frame token, anchor id), so a
    /// child's measured height can be reserved in the parent's layout.
    nested: RwSignal<BTreeMap<String, (String, String)>>,
    /// Chat-view nodes (the conversation the shell projects for chat slots).
    nodes: RwSignal<Vec<ChatNode>>,
    /// Sidebar status line; the message copy action reports success there.
    status: RwSignal<String>,
}

/// Child slot keys declared by some registration: those mount through their
/// parent entry's anchor, never flatly in the shell region.
fn child_slot_keys(slots: &[ClientSlot]) -> std::collections::BTreeSet<String> {
    slots
        .iter()
        .flat_map(|slot| slot.children.iter().cloned())
        .collect()
}

/// Candidate order for a chain slot: lowest priority first, then explicit order,
/// then plugin/registration id (stable across registry messages).
fn chain_candidates(slots: &[ClientSlot], name: &str) -> Vec<ClientSlot> {
    let mut out: Vec<ClientSlot> = slots
        .iter()
        .filter(|slot| slot.name == name && slot.kind == "chain")
        .cloned()
        .collect();
    out.sort_by(|left, right| {
        left.priority
            .cmp(&right.priority)
            .then(left.order.cmp(&right.order))
            .then(left.plugin.cmp(&right.plugin))
            .then(left.id.cmp(&right.id))
    });
    out
}

fn encode(value: &str) -> String {
    js_sys::encode_uri_component(value)
        .as_string()
        .unwrap_or_default()
}

/// FNV-1a over a registration identity: frame tokens stay ASCII and short while
/// plugin names (`@scope/pkg`) and arbitrary slot ids never leak into the DOM id
/// or the `frame` query parameter.
fn token_hash(input: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn sanitize_id(text: &str) -> String {
    text.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_') {
                ch
            } else {
                '-'
            }
        })
        .collect()
}

/// DOM id of a frame; the token itself is opaque and assigned by the shell.
fn frame_dom_id(token: &str) -> String {
    format!("frame-{}", sanitize_id(token))
}

fn registry_token(plugin: &str) -> String {
    format!("registry:{}", token_hash(plugin))
}

/// Token of one rendered slot occurrence:
/// `slot:<region>:<registration hash>:<occurrence>`.
fn slot_token(slot: &ClientSlot, occurrence: &str) -> String {
    let occurrence = if occurrence.is_empty() {
        "0".to_owned()
    } else {
        sanitize_id(occurrence)
    };
    format!(
        "slot:{}:{}:{occurrence}",
        slot.region,
        token_hash(&format!("{}:{}", slot.plugin, slot.id)),
    )
}

fn frame_for_token(token: &str) -> Option<web_sys::HtmlIFrameElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id(&frame_dom_id(token))?
        .dyn_into::<web_sys::HtmlIFrameElement>()
        .ok()
}

fn post_message(target: &web_sys::Window, kind: &str, fields: &[(&str, &str)]) {
    let message = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&message, &"v".into(), &1u32.into());
    let _ = js_sys::Reflect::set(&message, &"ns".into(), &"dshr-shell".into());
    let _ = js_sys::Reflect::set(&message, &"type".into(), &kind.into());
    for (key, value) in fields {
        let _ = js_sys::Reflect::set(&message, &(*key).into(), &(*value).into());
    }
    let _ = target.post_message(&message.into(), "*");
}

/// Posts to the frame registered under `token` (theme change, diagnostics).
fn post_to_token(token: &str, kind: &str, fields: &[(&str, &str)]) {
    let Some(frame) = frame_for_token(token) else {
        return;
    };
    let Some(target) = frame.content_window() else {
        return;
    };
    post_message(&target, kind, fields);
}

/// Replies to `ctx.action(action, payload)`. The reply has to go back to the
/// frame that asked: after regional mounting several frames of one plugin are
/// alive at the same time, so addressing by plugin name would be ambiguous.
fn post_action_result(source: Option<js_sys::Object>, id: &str, ok: bool, error: &str) {
    let Some(source) = source else {
        return;
    };
    let message = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&message, &"v".into(), &1u32.into());
    let _ = js_sys::Reflect::set(&message, &"ns".into(), &"dshr-shell".into());
    let _ = js_sys::Reflect::set(&message, &"type".into(), &"action-result".into());
    let _ = js_sys::Reflect::set(&message, &"id".into(), &id.into());
    let _ = js_sys::Reflect::set(&message, &"ok".into(), &ok.into());
    if !error.is_empty() {
        let _ = js_sys::Reflect::set(&message, &"error".into(), &error.into());
    }
    let Ok(post) = js_sys::Reflect::get(&source, &"postMessage".into()) else {
        return;
    };
    let Some(post) = post.dyn_ref::<js_sys::Function>() else {
        return;
    };
    let _ = post.call2(&source, &message.into(), &"*".into());
}

/// Answers a frame's `configForms` read/mutate with the server snapshot (C5.6b).
///
/// The frame has no user token and no network access, so the shell performs the
/// request and hands back the stored document.
fn post_config_snapshot(
    source: Option<js_sys::Object>,
    id: &str,
    snapshot: Option<&str>,
    error: &str,
) {
    let Some(source) = source else {
        return;
    };
    let message = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&message, &"v".into(), &1u32.into());
    let _ = js_sys::Reflect::set(&message, &"ns".into(), &"dshr-shell".into());
    let _ = js_sys::Reflect::set(&message, &"type".into(), &"config-form-snapshot".into());
    let _ = js_sys::Reflect::set(&message, &"id".into(), &id.into());
    if let Some(snapshot) = snapshot {
        let _ = js_sys::Reflect::set(&message, &"snapshot".into(), &snapshot.into());
    }
    if !error.is_empty() {
        let _ = js_sys::Reflect::set(&message, &"error".into(), &error.into());
    }
    let Ok(post) = js_sys::Reflect::get(&source, &"postMessage".into()) else {
        return;
    };
    let Some(post) = post.dyn_ref::<js_sys::Function>() else {
        return;
    };
    let _ = post.call2(&source, &message.into(), &"*".into());
}

/// Largest snapshot one plugin store may keep in the page storage. Frames are
/// sandboxed but not trusted: a runaway store must not eat the whole quota.
const STORE_VALUE_LIMIT: usize = 64 * 1024;
/// Length limits of the two namespaced key parts.
const STORE_PLUGIN_LIMIT: usize = 128;
const STORE_KEY_LIMIT: usize = 256;

/// C5.6b-style page-storage key for one slot store (C3.2), or `None` when the
/// names cannot be stored safely.
fn store_storage_key(plugin: &str, key: &str) -> Option<String> {
    if plugin.is_empty() || key.is_empty() {
        return None;
    }
    if plugin.len() > STORE_PLUGIN_LIMIT || key.len() > STORE_KEY_LIMIT {
        return None;
    }
    if plugin.chars().any(char::is_control) || key.chars().any(char::is_control) {
        return None;
    }
    Some(format!("dshr.store.{plugin}.{key}"))
}

fn store_read(plugin: &str, key: &str) -> Option<String> {
    let name = store_storage_key(plugin, key)?;
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(&name).ok().flatten())
}

fn store_write(plugin: &str, key: &str, value: &str) -> Result<(), &'static str> {
    if value.len() > STORE_VALUE_LIMIT {
        return Err("store value is too large");
    }
    let name = store_storage_key(plugin, key).ok_or("invalid store key")?;
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return Err("page storage is unavailable");
    };
    storage
        .set_item(&name, value)
        .map_err(|_| "page storage rejected the write")
}

fn store_remove(plugin: &str, key: &str) {
    let Some(name) = store_storage_key(plugin, key) else {
        return;
    };
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    else {
        return;
    };
    let _ = storage.remove_item(&name);
}

/// Answers a frame's slot-store read/write/remove (C3.2). The reply addresses the
/// asking frame: several frames of one plugin can be alive at the same time.
fn post_store_result(source: Option<js_sys::Object>, id: &str, value: Option<&str>, error: &str) {
    let Some(source) = source else {
        return;
    };
    let message = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&message, &"v".into(), &1u32.into());
    let _ = js_sys::Reflect::set(&message, &"ns".into(), &"dshr-shell".into());
    let _ = js_sys::Reflect::set(&message, &"type".into(), &"store-result".into());
    let _ = js_sys::Reflect::set(&message, &"id".into(), &id.into());
    if let Some(value) = value {
        let _ = js_sys::Reflect::set(&message, &"value".into(), &value.into());
    }
    if !error.is_empty() {
        let _ = js_sys::Reflect::set(&message, &"error".into(), &error.into());
    }
    let Ok(post) = js_sys::Reflect::get(&source, &"postMessage".into()) else {
        return;
    };
    let Some(post) = post.dyn_ref::<js_sys::Function>() else {
        return;
    };
    let _ = post.call2(&source, &message.into(), &"*".into());
}

/// Pushes the live theme into every frame — registry and slot frames alike.
fn push_theme_all(theme: &str) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(frames) = document.query_selector_all("iframe") else {
        return;
    };
    for index in 0..frames.length() {
        let Some(node) = frames.item(index) else {
            continue;
        };
        let Ok(frame) = node.dyn_into::<web_sys::HtmlIFrameElement>() else {
            continue;
        };
        let Some(target) = frame.content_window() else {
            continue;
        };
        post_message(&target, "theme", &[("theme", theme)]);
    }
}

/// Pushes the host state (theme, sidebar width, current session, session list)
/// into every frame. `ctx.get('sessions')` and the `useTheme`/`useSession`/
/// `useSessions` hook props read it, so a React slot component re-renders when
/// the shell switches sessions or themes.
/// The reference `wide` layout: an expanded sidebar at least 200 px wide.
fn host_wide(collapsed: bool, width: i32) -> bool {
    !collapsed && width >= 200
}

fn push_host_state_all(
    theme: &str,
    session: Option<&str>,
    sessions: &[(String, String)],
    wide: bool,
) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Ok(frames) = document.query_selector_all("iframe") else {
        return;
    };
    let state = serde_json::json!({
        "theme": theme,
        "wide": wide,
        "session": session.map(|id| serde_json::json!({ "id": id, "title": id })),
        "sessions": sessions
            .iter()
            .map(|(id, title)| serde_json::json!({ "id": id, "title": title }))
            .collect::<Vec<_>>(),
    });
    let state = js_sys::JSON::parse(&state.to_string()).unwrap_or(wasm_bindgen::JsValue::NULL);
    for index in 0..frames.length() {
        let Some(node) = frames.item(index) else {
            continue;
        };
        let Ok(frame) = node.dyn_into::<web_sys::HtmlIFrameElement>() else {
            continue;
        };
        let Some(target) = frame.content_window() else {
            continue;
        };
        let message = js_sys::Object::new();
        let _ = js_sys::Reflect::set(&message, &"v".into(), &1u32.into());
        let _ = js_sys::Reflect::set(&message, &"ns".into(), &"dshr-shell".into());
        let _ = js_sys::Reflect::set(&message, &"type".into(), &"host-state".into());
        let _ = js_sys::Reflect::set(&message, &"state".into(), &state);
        let _ = target.post_message(&message.into(), "*");
    }
}

/// Applies the height a slot frame asked for, clamped to a range that works in
/// every region (a footer button and a full panel share the mechanism).
fn apply_frame_height(token: &str, height: f64) {
    let Some(frame) = frame_for_token(token) else {
        return;
    };
    let height = height.clamp(24.0, 640.0);
    let element: &web_sys::HtmlElement = frame.as_ref();
    let _ = element
        .style()
        .set_property("height", &format!("{height}px"));
}

fn field_of(value: &wasm_bindgen::JsValue, key: &str) -> String {
    js_sys::Reflect::get(value, &key.into())
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default()
}

fn number_of(value: &wasm_bindgen::JsValue, key: &str) -> f64 {
    js_sys::Reflect::get(value, &key.into())
        .ok()
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0)
}

/// One `anchor` bridge message (a child slot placeholder inside a parent frame).
fn read_anchor(data: &wasm_bindgen::JsValue) -> Option<SlotAnchor> {
    let id = field_of(data, "anchor");
    if id.is_empty() {
        return None;
    }
    let rect = js_sys::Reflect::get(data, &"rect".into()).unwrap_or(wasm_bindgen::JsValue::NULL);
    Some(SlotAnchor {
        id,
        host: field_of(data, "host"),
        slot: field_of(data, "slot"),
        owner_props: field_of(data, "ownerProps"),
        x: number_of(&rect, "x"),
        y: number_of(&rect, "y"),
        width: number_of(&rect, "width"),
        height: number_of(&rect, "height"),
    })
}

/// Builds a short diff preview for tools that change file contents.
///
/// The server sends the tool input with `tool_start`, so the shell can show
/// `-old`/`+new` lines without re-reading the session journal.
/// String array field of a bridge message (e.g. an entry's declared children).
fn read_strings(value: &wasm_bindgen::JsValue, key: &str) -> Vec<String> {
    let Ok(list) = js_sys::Reflect::get(value, &key.into()) else {
        return Vec::new();
    };
    let Ok(list) = list.dyn_into::<js_sys::Array>() else {
        return Vec::new();
    };
    list.iter().filter_map(|item| item.as_string()).collect()
}

/// Slots announced by a `slots` bridge message, ordered like the bridge does.
fn read_slots(data: &wasm_bindgen::JsValue, plugin: &str) -> Vec<ClientSlot> {
    let Ok(slots) = js_sys::Reflect::get(data, &"slots".into()) else {
        return Vec::new();
    };
    let Ok(slots) = slots.dyn_into::<js_sys::Array>() else {
        return Vec::new();
    };
    let mut out: Vec<ClientSlot> = slots
        .iter()
        .filter_map(|value| {
            let id = field_of(&value, "id");
            if id.is_empty() {
                return None;
            }
            let name = field_of(&value, "name");
            let name = if name.is_empty() {
                field_of(&value, "slot")
            } else {
                name
            };
            let title = field_of(&value, "title");
            let region = field_of(&value, "region");
            let kind = field_of(&value, "kind");
            let key = field_of(&value, "key");
            let children = read_strings(&value, "children");
            Some(ClientSlot {
                plugin: plugin.to_owned(),
                name: if name.is_empty() {
                    "panel".into()
                } else {
                    name
                },
                id: id.clone(),
                title: if title.is_empty() { id } else { title },
                order: number_of(&value, "order") as i64,
                region: if region.is_empty() {
                    "panel".into()
                } else {
                    region
                },
                kind: if kind.is_empty() { "list".into() } else { kind },
                priority: number_of(&value, "priority") as i64,
                key,
                children,
            })
        })
        .collect();
    out.sort_by(|left, right| left.order.cmp(&right.order).then(left.id.cmp(&right.id)));
    out
}

/// Mount order of the eager registry frames: `inject` dependencies first, then
/// `immediately` halves, then the rest by name; cycles are visited once.
fn registry_order(clients: &[ClientHalfInfo]) -> Vec<String> {
    fn visit(name: &str, clients: &[ClientHalfInfo], order: &mut Vec<String>) {
        if order.iter().any(|seen| seen == name) {
            return;
        }
        if let Some(half) = clients.iter().find(|half| half.name == name) {
            for dependency in &half.inject {
                visit(dependency, clients, order);
            }
        }
        order.push(name.to_owned());
    }
    let mut roots: Vec<&ClientHalfInfo> = clients.iter().collect();
    roots.sort_by(|left, right| {
        right
            .immediately
            .cmp(&left.immediately)
            .then(left.name.cmp(&right.name))
    });
    let mut order = Vec::new();
    for half in roots {
        visit(&half.name, clients, &mut order);
    }
    order
}

/// Renders one slot registration in its own sandboxed iframe, plus the nested
/// child-slot anchors the registration reported through `renderSlot`.
///
/// The frame loads the same bundle in `mode=slot`, so the bridge renders exactly
/// this registration and its `ctx.effect`s run in an isolated document. Nothing
/// about the shell layout reaches the plugin — except the anchors: the wrapper is
/// the positioning context, so a child slot frame mounts visually inside the
/// parent's `renderSlot` placeholder (reference hoc nesting between frames).
#[component]
fn SlotFrame(
    entry: ClientSlot,
    token: String,
    #[prop(default = String::new())] context: String,
    #[prop(default = String::new())] owner_props: String,
) -> AnyView {
    let ui = expect_context::<UiState>();
    let frame_id = frame_dom_id(&token);
    let title = format!("plugin slot: {}::{}", entry.plugin, entry.name);
    let version_plugin = entry.plugin.clone();
    // The initial theme travels in the URL; later changes are pushed as bridge
    // messages so toggling the theme never reloads a frame.
    let theme = if ui.theme.get_untracked() == "light" {
        "light"
    } else {
        "dark"
    };
    // Big owner shares (a whole chat node) do not fit a URL: they ride in a DOM
    // attribute and are pushed as an `owner-props` message once the frame is
    // ready, so the frame re-renders with the full share.
    let deferred_owner = owner_props.chars().count() > 3000;
    let owner_query = if owner_props.is_empty() || deferred_owner {
        String::new()
    } else {
        format!("&ownerProps={}", encode(&owner_props))
    };
    let owner_attribute = if deferred_owner {
        owner_props.clone()
    } else {
        String::new()
    };
    let base = format!(
        "/v1/plugins/{plugin}/host?token={token}&theme={theme}&frame={frame}&mode=slot&slot={name}&id={id}&context={context}{owner_query}",
        plugin = encode(&entry.plugin),
        token = encode(&ui.token.get_untracked()),
        theme = encode(theme),
        frame = encode(&token),
        name = encode(&entry.name),
        id = encode(&entry.id),
        context = encode(&context),
    );
    let src = move || {
        let version = ui.versions.get().get(&version_plugin).copied().unwrap_or(0);
        format!("{base}&v={version}")
    };
    let anchor_token = token.clone();
    let parent_token = token.clone();
    let frame_token = token.clone();
    // Leaving the DOM drops the anchors this frame reported.
    let cleanup_token = token.clone();
    on_cleanup(move || {
        ui.anchors.update(|map| {
            map.remove(&cleanup_token);
        });
    });
    let anchors = move || {
        ui.anchors
            .get()
            .get(&anchor_token)
            .cloned()
            .unwrap_or_default()
    };
    view! {
        <div class="slot-host" data-frame-token=frame_token>
            <iframe
                id=frame_id
                class="slot-frame"
                title=title
                sandbox="allow-scripts"
                data-frame-token=token.clone()
                data-region=entry.region.clone()
                data-plugin=entry.plugin.clone()
                data-slot=entry.name.clone()
                data-slot-id=entry.id.clone()
                data-owner-props=owner_attribute
                src=src
            ></iframe>
            <For
                each=anchors
                key=|anchor| anchor.id.clone()
                children=move |anchor| {
                    let style = format!(
                        "left:{}px;top:{}px;width:{}px;",
                        anchor.x,
                        anchor.y,
                        anchor.width.max(32.0)
                    );
                    view! {
                        <div class="nested-slot" style=style>
                            <NestedSeat
                                name=anchor.slot.clone()
                                owner_props=anchor.owner_props.clone()
                                occurrence=anchor.id.clone()
                                context="{}".to_owned()
                                parent=parent_token.clone()
                            />
                        </div>
                    }
                }
            />
        </div>
    }
    .into_any()
}

/// Mounts the registrations of one child slot key at its anchor inside the
/// parent wrapper. Chain children go through the same single owner-renderer.
#[component]
fn NestedSeat(
    name: String,
    #[prop(default = String::new())] owner_props: String,
    #[prop(default = String::new())] occurrence: String,
    #[prop(default = String::new())] context: String,
    #[prop(default = String::new())] parent: String,
) -> AnyView {
    let ui = expect_context::<UiState>();
    // Register every child frame token with its anchor so `resize` can reserve
    // the child's height in the parent's layout (two-way sizing without a
    // shared JS realm).
    let cleanup_anchor = occurrence.clone();
    on_cleanup(move || {
        ui.nested.update(|map| {
            map.retain(|_, value| value.1 != cleanup_anchor);
        });
    });
    let name_nested = name.clone();
    let occurrence_nested = occurrence.clone();
    let parent_nested = parent.clone();
    Effect::new(move |_| {
        let name = name_nested.clone();
        let anchor = occurrence_nested.clone();
        let parent = parent_nested.clone();
        if anchor.is_empty() {
            return;
        }
        let tokens: Vec<String> = ui
            .slots
            .get()
            .into_iter()
            .filter(|candidate| candidate.name == name && candidate.kind != "chain")
            .map(|candidate| slot_token(&candidate, &anchor))
            .collect();
        ui.nested.update(|map| {
            map.retain(|token, value| value.1 != anchor || tokens.contains(token));
            for token in &tokens {
                map.insert(token.clone(), (parent.clone(), anchor.clone()));
            }
        });
    });
    let slot_plain = name.clone();
    let occurrence_plain = occurrence.clone();
    let plain = move || {
        let name = slot_plain.clone();
        let occurrence = occurrence_plain.clone();
        ui.slots
            .get()
            .into_iter()
            .filter(|candidate| candidate.name == name && candidate.kind != "chain")
            .map(|candidate| {
                let token = slot_token(&candidate, &occurrence);
                (candidate, token)
            })
            .collect::<Vec<_>>()
    };
    let slot_chain = name.clone();
    let chain = move || !chain_candidates(&ui.slots.get(), &slot_chain).is_empty();
    let slot_chain_view = name.clone();
    let occurrence_chain = occurrence.clone();
    let context_chain = context.clone();
    let owner_chain = owner_props.clone();
    view! {
        <div class="nested-seat" data-slot=name.clone()>
            {move || chain().then(|| view! {
                <ChainHost
                    name=slot_chain_view.clone()
                    occurrence=occurrence_chain.clone()
                    context=context_chain.clone()
                    owner_props=owner_chain.clone()
                />
            })}
            <For
                each=plain
                key=|(slot, token)| (token.clone(), slot.plugin.clone(), slot.id.clone())
                children=move |(slot, token)| {
                    view! {
                        <SlotFrame
                            entry=slot
                            token=token
                            context=context.clone()
                            owner_props=owner_props.clone()
                        />
                    }
                }
            />
        </div>
    }
    .into_any()
}

/// Single owner-renderer for one chain slot.
///
/// Reference chain election renders the first registration whose `select(ownerProps)`
/// does not decline, with `{...ownerProps, matched}`. The shell mounts one
/// candidate frame at a time; a frame that declines reports `chain-unselected`
/// and the shell advances, so several `select === true` registrations never
/// render several frames (the round-102 per-frame filtering is gone).
#[component]
fn ChainHost(
    name: String,
    #[prop(optional)] occurrence: Option<String>,
    #[prop(optional)] context: Option<String>,
    #[prop(optional)] owner_props: Option<String>,
) -> AnyView {
    let ui = expect_context::<UiState>();
    let occurrence = occurrence.unwrap_or_default();
    let context = context.unwrap_or_default();
    let owner_props = owner_props.unwrap_or_default();
    let key = format!("{name}|{occurrence}");
    let generation = format!("{owner_props}|{context}");
    let name_effect = name.clone();
    let key_effect = key.clone();
    let occurrence_effect = occurrence.clone();
    let generation_effect = generation.clone();
    // (Re)initialise the election whenever the candidate set or the owner share
    // changes: a different session or node is a different election.
    Effect::new(move |_| {
        let candidates = chain_candidates(&ui.slots.get(), &name_effect);
        ui.chains.update(|map| {
            let existing = map.get(&key_effect).cloned();
            let same_candidates = existing
                .as_ref()
                .is_some_and(|state| state.candidates == candidates);
            let same_generation = existing
                .as_ref()
                .is_some_and(|state| state.generation == generation_effect);
            if same_candidates && same_generation {
                return;
            }
            if candidates.is_empty() {
                map.remove(&key_effect);
                return;
            }
            let token = slot_token(&candidates[0], &occurrence_effect);
            map.insert(
                key_effect.clone(),
                ChainInstance {
                    candidates,
                    occurrence: occurrence_effect.clone(),
                    token,
                    index: 0,
                    winner: false,
                    generation: generation_effect.clone(),
                },
            );
        });
    });
    let key_view = key.clone();
    let occurrence_view = occurrence.clone();
    let current = move || {
        let map = ui.chains.get();
        let state = map.get(&key_view)?;
        if state.index >= state.candidates.len() {
            return None;
        }
        Some((state.candidates[state.index].clone(), state.token.clone()))
    };
    view! {
        <div class="chain-host" data-chain=name.clone() data-occurrence=occurrence_view.clone()>
            {move || {
                current().map(|(slot, token)| {
                    view! {
                        <SlotFrame
                            entry=slot
                            token=token
                            context=context.clone()
                            owner_props=owner_props.clone()
                        />
                    }
                })
            }}
        </div>
    }
    .into_any()
}

/// Mount point of one shell region: renders one slot frame per registration the
/// bridge routed here. `occurrence` distinguishes repeated instances of the
/// same region (the second message, the fourth session row, ...).
///
/// Chain slots in the region are served by one `ChainHost` each (single owner
/// renderer), and slots declared as another entry's children are excluded: they
/// mount through their parent's anchor instead of flatly here.
#[component]
fn SlotRegion(
    region: &'static str,
    #[prop(optional)] occurrence: Option<String>,
    #[prop(optional)] context: Option<String>,
    #[prop(optional)] owner_props: Option<String>,
    /// Keyed-region occurrence key (`conversation.chat.node` node kind, ...).
    #[prop(optional)]
    entry_key: Option<String>,
) -> impl IntoView {
    let ui = expect_context::<UiState>();
    let occurrence = occurrence.unwrap_or_default();
    let context = context.unwrap_or_default();
    let owner_props = owner_props.unwrap_or_default();
    let entry_key = entry_key.unwrap_or_default();
    let occurrences = occurrence.clone();
    let each_occurrence = occurrence.clone();
    let key_filter = entry_key.clone();
    let plain = move || {
        let occurrence = each_occurrence.clone();
        let children = child_slot_keys(&ui.slots.get());
        let entry_key = key_filter.clone();
        ui.slots
            .get()
            .into_iter()
            .filter(|slot| {
                slot.region == region
                    && slot.kind != "chain"
                    && !children.contains(&slot.name)
                    && (entry_key.is_empty() || slot.kind != "keyed" || slot.key == entry_key)
            })
            .map(|slot| {
                let token = slot_token(&slot, &occurrence);
                (slot, token)
            })
            .collect::<Vec<_>>()
    };
    let chains = move || {
        let slots = ui.slots.get();
        let children = child_slot_keys(&slots);
        let mut names: Vec<String> = Vec::new();
        for slot in slots.iter() {
            if slot.region == region
                && slot.kind == "chain"
                && !children.contains(&slot.name)
                && !names.iter().any(|seen| seen == &slot.name)
            {
                names.push(slot.name.clone());
            }
        }
        names
    };
    let chain_occurrence = occurrence.clone();
    let chain_context = context.clone();
    let chain_owner = owner_props.clone();
    view! {
        <div class="slot-region" data-region=region data-occurrence=occurrences>
            <For
                each=chains
                key=|name| name.clone()
                children=move |name| {
                    view! {
                        <ChainHost
                            name=name
                            occurrence=chain_occurrence.clone()
                            context=chain_context.clone()
                            owner_props=chain_owner.clone()
                        />
                    }
                }
            />
            <For
                each=plain
                key=|(slot, token)| (token.clone(), slot.plugin.clone(), slot.id.clone())
                children=move |(slot, token)| {
                    view! {
                        <SlotFrame
                            entry=slot
                            token=token
                            context=context.clone()
                            owner_props=owner_props.clone()
                        />
                    }
                }
            />
        </div>
    }
}

/// Hidden eager frames: every client half is mounted at shell start so the shell
/// knows all slots (and their regions) before a panel is opened. This is the
/// "eager mount" half of ADR-013 §5's deferred phase.
#[component]
fn RegistryFrames(
    registry_frames: RwSignal<Vec<String>>,
    clients: RwSignal<Vec<ClientHalfInfo>>,
) -> impl IntoView {
    let ui = expect_context::<UiState>();
    view! {
        <div id="plugin-registry" hidden>
            <For
                each=move || {
                    let order = registry_frames.get();
                    let list = clients.get();
                    order
                        .into_iter()
                        .filter_map(|name| {
                            let half = list.iter().find(|half| half.name == name)?.clone();
                            let token = registry_token(&half.name);
                            Some((half, token))
                        })
                        .collect::<Vec<_>>()
                }
                key=|(half, _)| half.name.clone()
                children=move |(half, token)| {
                    let plugin = half.name.clone();
                    let version_plugin = plugin.clone();
                    let title = format!("plugin registry: {plugin}");
                    let theme = if ui.theme.get_untracked() == "light" {
                        "light"
                    } else {
                        "dark"
                    };
                    let base = format!(
                        "/v1/plugins/{plugin}/host?token={token}&theme={theme}&frame={frame}&mode=registry",
                        plugin = encode(&plugin),
                        token = encode(&ui.token.get_untracked()),
                        theme = encode(theme),
                        frame = encode(&token),
                    );
                    let src = move || {
                        let version = ui
                            .versions
                            .get()
                            .get(&version_plugin)
                            .copied()
                            .unwrap_or(0);
                        format!("{base}&v={version}")
                    };
                    view! {
                        <iframe
                            class="registry-frame"
                            title=title
                            sandbox="allow-scripts"
                            data-frame-token=token.clone()
                            data-plugin=plugin.clone()
                            src=src
                            hidden
                        ></iframe>
                    }
                }
            />
        </div>
    }
}

/// The plugin panel stage. Only the `panel` region keeps tab semantics: every
/// other region renders all its registrations side by side in place.
#[component]
fn PanelRegion(
    panel: RwSignal<Option<ClientHalfInfo>>,
    active_slot: RwSignal<Option<String>>,
    slots: RwSignal<Vec<ClientSlot>>,
    error: RwSignal<String>,
) -> impl IntoView {
    let panel_slots = Memo::new(move |_| {
        let Some(half) = panel.get() else {
            return Vec::new();
        };
        slots
            .get()
            .into_iter()
            .filter(|slot| slot.plugin == half.name && slot.region == "panel")
            .collect::<Vec<_>>()
    });
    // Keep the selected tab valid as registrations arrive or a plugin reloads.
    // Compare before writing: signals notify even when the value is unchanged,
    // and the stage is open before its first registration arrives (the panel
    // deep link runs ahead of the registry frame), which would otherwise be an
    // endless None -> None effect loop.
    Effect::new(move |_| {
        if panel.get().is_none() {
            return;
        }
        let ids = panel_slots.get();
        let valid = active_slot
            .get()
            .is_some_and(|id| ids.iter().any(|slot| slot.id == id));
        if !valid {
            let first = ids.first().map(|slot| slot.id.clone());
            if active_slot.get_untracked() != first {
                active_slot.set(first);
            }
        }
    });
    view! {
        <div
            id="plugin-stage"
            class=move || {
                if panel.get().is_some() {
                    "plugin-stage open"
                } else {
                    "plugin-stage"
                }
            }
        >
            <div class="plugin-stage-panel">
                {move || {
                    panel
                        .get()
                        .map(|half| {
                            let title = half.name.clone();
                            view! {
                                <div class="plugin-stage-head">
                                    <h3>{title}</h3>
                                    <div class="row plugin-tabs">
                                        <For
                                            each=move || panel_slots.get()
                                            key=|slot| slot.id.clone()
                                            children=move |slot| {
                                                let id_for_class = slot.id.clone();
                                                let id_for_click = slot.id.clone();
                                                let label = format!("{} · {}", slot.name, slot.title);
                                                view! {
                                                    <button
                                                        data-slot-id=slot.id.clone()
                                                        class=move || {
                                                            let active = active_slot
                                                                .get()
                                                                .is_some_and(|id| id == id_for_class);
                                                            if active { "active" } else { "" }
                                                        }
                                                        on:click=move |_| active_slot.set(Some(id_for_click.clone()))
                                                    >
                                                        {label}
                                                    </button>
                                                }
                                            }
                                        />
                                        <button on:click=move |_| {
                                            panel.set(None);
                                            active_slot.set(None);
                                        }>"Close"</button>
                                    </div>
                                    <p class="tool">{move || error.get()}</p>
                                </div>
                                <div class="plugin-stage-body slot-region" data-region="panel">
                                    {move || {
                                        let ids = panel_slots.get();
                                        let active = active_slot
                                            .get()
                                            .or_else(|| ids.first().map(|slot| slot.id.clone()));
                                        active
                                            .and_then(|id| ids.into_iter().find(|slot| slot.id == id))
                                            .map(|slot| {
                                                view! {
                                                    <SlotFrame
                                                        entry=slot.clone()
                                                        token=slot_token(&slot, "")
                                                        context="{}".to_owned()
                                                    />
                                                }
                                            })
                                    }}
                                </div>
                            }
                        })
                }}
            </div>
        </div>
    }
}

/// Applies a fresh client-half list: registry mount order, the list the eager
/// frames render from, and pruning of slots whose plugin disappeared.
fn apply_clients(
    clients: RwSignal<Vec<ClientHalfInfo>>,
    registry_frames: RwSignal<Vec<String>>,
    slots: RwSignal<Vec<ClientSlot>>,
    list: Vec<ClientHalfInfo>,
) {
    let order = registry_order(&list);
    slots.update(|all| all.retain(|slot| order.iter().any(|name| name == &slot.plugin)));
    registry_frames.set(order);
    clients.set(list);
}

/// Refresh the live plugin views after a control action (reload/toggle/install).
fn refresh_plugin_views(
    token: String,
    live: RwSignal<Vec<LivePlugin>>,
    clients: RwSignal<Vec<ClientHalfInfo>>,
    registry_frames: RwSignal<Vec<String>>,
    slots: RwSignal<Vec<ClientSlot>>,
) {
    spawn_local(async move {
        if let Ok(list) = get_json::<PluginStatusResponse>("/v1/plugins/status", &token).await {
            live.set(list.plugins);
        }
        if let Ok(list) = get_json::<ClientsResponse>("/v1/plugins/clients", &token).await {
            apply_clients(clients, registry_frames, slots, list.clients);
        }
    });
}

/// Turn ordinal of the chat the streaming answer belongs to.
fn current_turn(nodes: &[ChatNode]) -> usize {
    nodes.last().map(|node| node.turn).unwrap_or(0)
}

/// Appends streamed assistant text to the running node (or opens one).
fn push_text(nodes: RwSignal<Vec<ChatNode>>, streaming: RwSignal<bool>, text: &str) {
    nodes.update(|items| {
        if streaming.get_untracked()
            && let Some(last) = items.last_mut()
            && last.kind == "assistant-step"
            && last.status == "running"
        {
            last.text.push_str(text);
            return;
        }
        let turn = current_turn(items);
        let seq = items.len();
        let mut node = ChatNode::placeholder(seq);
        node.kind = "assistant-step".into();
        node.turn = turn;
        node.status = "running".into();
        node.text = text.to_owned();
        node.key = format!("{turn}:{seq}");
        items.push(node);
    });
    streaming.set(true);
}

/// Ensures a running assistant node exists for a tool call.
fn running_assistant(nodes: &mut Vec<ChatNode>) -> &mut ChatNode {
    let needs_push = !matches!(
        nodes.last(),
        Some(node) if node.kind == "assistant-step" && node.status == "running"
    );
    if needs_push {
        let turn = current_turn(nodes);
        let seq = nodes.len();
        let mut node = ChatNode::placeholder(seq);
        node.kind = "assistant-step".into();
        node.turn = turn;
        node.status = "running".into();
        node.key = format!("{turn}:{seq}");
        nodes.push(node);
    }
    nodes.last_mut().expect("running assistant node")
}

fn push_tool_start(
    nodes: RwSignal<Vec<ChatNode>>,
    streaming: RwSignal<bool>,
    name: &str,
    summary: &str,
    input: Value,
) {
    let preview = tool_diff_preview(name, &input);
    nodes.update(|items| {
        let node = running_assistant(items);
        let seq = node.calls.len();
        node.calls.push(ToolCallView {
            id: format!("call-{seq}"),
            name: name.to_owned(),
            input,
            summary: if summary.is_empty() {
                preview
            } else {
                format!("{summary}{preview}")
            },
            ok: None,
            result: String::new(),
        });
    });
    streaming.set(true);
}

fn push_tool_end(nodes: RwSignal<Vec<ChatNode>>, name: &str, ok: bool, content: &str) {
    nodes.update(|items| {
        let pending = items
            .iter_mut()
            .rev()
            .flat_map(|node| node.calls.iter_mut())
            .find(|call| call.name == name && call.ok.is_none());
        match pending {
            Some(call) => {
                call.ok = Some(ok);
                call.result = content.to_owned();
            }
            None => {
                let node = running_assistant(items);
                let seq = node.calls.len();
                node.calls.push(ToolCallView {
                    id: format!("call-{seq}"),
                    name: name.to_owned(),
                    input: Value::Null,
                    summary: String::new(),
                    ok: Some(ok),
                    result: content.to_owned(),
                });
            }
        }
    });
}

// The chat tile owns independent write-only signals; grouping them would add a
// wrapper struct used at exactly one call site.
#[allow(clippy::too_many_arguments)]
fn connect_events(
    session: String,
    token: String,
    nodes: RwSignal<Vec<ChatNode>>,
    streaming: RwSignal<bool>,
    busy: RwSignal<bool>,
    status: RwSignal<String>,
    approval: RwSignal<Option<ApprovalInfo>>,
    question: RwSignal<Option<QuestionInfo>>,
    usage: RwSignal<UsageView>,
    queue_version: RwSignal<u32>,
) {
    let url = events_url(
        &format!("/v1/sessions/{session}/events"),
        &token,
    );
    let Ok(source) = EventSource::new(&url) else {
        status.set("events: error".into());
        return;
    };
    let event_session = session.clone();
    let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
        let Some(data) = event.data().as_string() else {
            return;
        };
        let Ok(value) = serde_json::from_str::<Value>(&data) else {
            return;
        };
        match value["type"].as_str().unwrap_or_default() {
            "text" => {
                if let Some(text) = value["text"].as_str() {
                    push_text(nodes, streaming, text);
                }
            }
            "tool_start" => {
                let name = value["name"].as_str().unwrap_or("tool");
                let summary = value["summary"].as_str().unwrap_or("");
                // `input` travels as a JSON string (capped server-side), so it
                // has to be parsed before the diff fields can be read.
                let parsed: serde_json::Value = value["input"]
                    .as_str()
                    .and_then(|raw| serde_json::from_str(raw).ok())
                    .unwrap_or_default();
                push_tool_start(nodes, streaming, name, summary, parsed);
            }
            "tool_end" => {
                let name = value["name"].as_str().unwrap_or("tool");
                let ok = value["ok"].as_bool().unwrap_or(true);
                let content = value["content"].as_str().unwrap_or("").trim();
                push_tool_end(nodes, name, ok, content);
            }
            "question" => {
                question.set(Some(QuestionInfo {
                    id: value["id"].as_str().unwrap_or_default().to_owned(),
                    question: value["question"].as_str().unwrap_or_default().to_owned(),
                    options: value["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|option| option.as_str().map(ToOwned::to_owned))
                        .collect(),
                }));
            }
            "approval" => {
                approval.set(Some(ApprovalInfo {
                    id: value["id"].as_str().unwrap_or_default().to_owned(),
                    tool: value["tool"].as_str().unwrap_or_default().to_owned(),
                    summary: value["summary"].as_str().unwrap_or_default().to_owned(),
                    reason: value["reason"].as_str().unwrap_or_default().to_owned(),
                }));
            }
            "review" => {
                let tool = value["tool"].as_str().unwrap_or("tool");
                let allow = value["allow"].as_bool().unwrap_or(false);
                let reason = value["reason"].as_str().unwrap_or_default();
                status.set(format!(
                    "auto review · {tool} · {} · {reason}",
                    if allow { "allowed" } else { "denied" }
                ));
            }
            "queue" => {
                // The server started a persisted follow-up turn; re-read the
                // list so the dock drops the row it consumed. Ignore events
                // that belong to a session this stream is not showing.
                if value["session_id"].as_str() == Some(event_session.as_str()) {
                    queue_version.update(|version| *version += 1);
                }
            }
            "turn_started" => {
                // Server-started queued turn: the shell never sent this prompt
                // itself, so append the user row here.
                let text = value["prompt"].as_str().unwrap_or_default().to_owned();
                let images: Vec<String> = value["images"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|image| image.as_str().map(ToOwned::to_owned))
                    .collect();
                nodes.update(|items| {
                    let turn = items.iter().filter(|node| node.kind == "user").count() + 1;
                    let seq = items.len();
                    items.push(ChatNode {
                        key: format!("{turn}:{seq}"),
                        kind: "user".into(),
                        turn,
                        status: "settled".into(),
                        text: if text.trim().is_empty() {
                            "Queued attachment".to_owned()
                        } else {
                            text
                        },
                        reasoning: String::new(),
                        images,
                        calls: Vec::new(),
                        seq,
                        message_id: format!("m{seq}"),
                    });
                });
            }
            "done" => {
                streaming.set(false);
                busy.set(false);
                status.set("done".into());
                if let Ok(report) = serde_json::from_value::<UsageView>(value["usage"].clone()) {
                    usage.update(|total| {
                        total.input_tokens += report.input_tokens;
                        total.output_tokens += report.output_tokens;
                        total.cache_creation_input_tokens += report.cache_creation_input_tokens;
                        total.cache_read_input_tokens += report.cache_read_input_tokens;
                        total.last_input_tokens = report.input_tokens;
                        total.steps += value["steps"].as_u64().unwrap_or(0);
                    });
                }
                let text = value["text"].as_str().unwrap_or_default().to_owned();
                nodes.update(|items| {
                    if let Some(last) = items.last_mut()
                        && last.kind == "assistant-step"
                    {
                        if !text.is_empty() {
                            last.text = text.clone();
                        }
                        last.status = "settled".into();
                    } else if !text.is_empty() {
                        let turn = current_turn(items);
                        let seq = items.len();
                        let mut node = ChatNode::placeholder(seq);
                        node.turn = turn;
                        node.text = text.clone();
                        node.key = format!("{turn}:{seq}");
                        items.push(node);
                    }
                });
            }
            "cancelled" => {
                streaming.set(false);
                busy.set(false);
                status.set("cancelled".into());
                nodes.update(|items| {
                    if let Some(last) = items.last_mut() {
                        last.status = "interrupted".into();
                    }
                });
            }
            "error" => {
                streaming.set(false);
                busy.set(false);
                let message = value["message"].as_str().unwrap_or("error");
                status.set(format!("error: {message}"));
                nodes.update(|items| {
                    if let Some(last) = items.last_mut() {
                        last.status = "interrupted".into();
                    }
                });
            }
            _ => {}
        }
    });
    source.set_onmessage(Some(on_message.as_ref().unchecked_ref()));
    SOURCE.with(|slot| {
        if let Some((previous, _)) = slot.borrow_mut().take() {
            previous.close();
        }
        *slot.borrow_mut() = Some((source, on_message));
    });
}

/// Owner share of one chat node (reference `ChatNodeOwnerProps`): the node
/// itself plus the render-site callbacks, which travel as `$callback` markers.
fn chat_node_owner(node: &ChatNode) -> String {
    fn clip(text: &str, limit: usize) -> String {
        if text.chars().count() <= limit {
            return text.to_owned();
        }
        let mut out: String = text.chars().take(limit).collect();
        out.push('…');
        out
    }
    let blocks: Vec<Value> = if node.kind == "user" {
        Vec::new()
    } else {
        node.calls
            .iter()
            .map(|call| {
                serde_json::json!({
                    "kind": "tool-call",
                    "id": call.id,
                    "name": call.name,
                    "status": match call.ok {
                        Some(true) => "done",
                        Some(false) => "error",
                        None => "running",
                    },
                    "summary": clip(&call.summary, 240),
                })
            })
            .collect()
    };
    // dshr holds image bytes inline (base64 data URLs); only share them when the
    // bundle stays small, otherwise a plugin gets the count and the `*.images`
    // seats render them.
    let images: Vec<String> = node.images.iter().take(4).cloned().collect();
    let shared_images = if serde_json::to_string(&images)
        .map(|json| json.len() <= 16_000)
        .unwrap_or(false)
    {
        images
    } else {
        Vec::new()
    };
    let data = serde_json::json!({
        "status": node.status,
        "turn": node.turn,
        "step": 0,
        "time": 0,
        "blocks": blocks,
        "text": clip(&node.text, 3000),
        "images": shared_images,
        "imageCount": node.images.len(),
    });
    serde_json::json!({
        "node": {
            "key": node.key,
            "kind": node.kind,
            "data": data,
            "location": {"kind": "turn", "turn": node.turn},
        },
        "selectedCallId": null,
        "cwd": "",
        "fileMentions": null,
        "openFile": {"$callback": "openFile"},
        "inspectCall": {"$callback": "inspectCall"},
        "forkAt": {"$callback": "forkAt"},
        "loadImage": {"$callback": "loadImage"},
    })
    .to_string()
}

/// One tool call card (reference `ToolCall` row subset): the `tool.call.toolview`
/// seat mounts under it with the call as owner props, and `inspectCall` is a
/// forwarded owner callback the plugin can invoke.
#[component]
fn ToolCallCard(call: ToolCallView, occurrence: String) -> impl IntoView {
    let status = match call.ok {
        Some(true) => "ok",
        Some(false) => "error",
        None => "running",
    };
    let owner = serde_json::json!({
        "callId": call.id,
        "toolName": call.name,
        "block": {
            "kind": if call.ok.is_some() { "tool-result" } else { "tool-call" },
            "name": call.name,
            "input": call.input,
            "result": call.result,
        },
        "cwd": "",
        "selected": false,
        "openFile": {"$callback": "openFile"},
        "inspectCall": {"$callback": "inspectCall"},
    })
    .to_string();
    let context = serde_json::json!({"call": call.id, "name": call.name}).to_string();
    let name = call.name.clone();
    let call_name = call.name.clone();
    let summary = call.summary.clone();
    let summary_lines: Vec<(String, &'static str)> = summary
        .lines()
        .map(|line| (format!("{line}\n"), diff_line_class(line)))
        .collect();
    let result = call.result.clone();
    let call_id = call.id.clone();
    view! {
        <div class="tool-card" data-call=call_id data-status=status>
            <div class="tool-head">
                <strong>{name}</strong>
                <span class="tool-status">{status}</span>
            </div>
            {(!summary_lines.is_empty()).then(|| view! {
                <pre class="tool-diff">
                    {summary_lines.into_iter().map(|(line, class)| view! {
                        <span class=class>{line}</span>
                    }).collect_view()}
                </pre>
            })}
            {(!result.is_empty()).then(|| view! { <pre class="tool-output">{result.clone()}</pre> })}
            <SlotRegion
                region="tool.card"
                occurrence=occurrence
                context=context
                owner_props=owner
                entry_key=call_name
            />
        </div>
    }
}

/// Tool calls of one assistant node, keyed by call so streaming appends cards
/// without remounting the ones already on screen.
#[component]
fn ToolCallList(index: usize) -> impl IntoView {
    let ui = expect_context::<UiState>();
    let calls = move || {
        ui.nodes
            .get()
            .get(index)
            .map(|node| node.calls.clone())
            .unwrap_or_default()
    };
    view! {
        <For
            each=calls
            key=|call| call.id.clone()
            children=move |call| {
                let occurrence = call.id.clone();
                view! { <ToolCallCard call=call occurrence=occurrence /> }
            }
        />
    }
}

/// Reasoning body of one assistant node (reference
/// `conversation.chat.reasoning.body` single seat over the built-in disclosure).
#[component]
fn ChatReasoning(
    index: usize,
    occurrence: String,
    context: String,
    owner_props: String,
) -> impl IntoView {
    let ui = expect_context::<UiState>();
    let reasoning = move || {
        ui.nodes
            .get()
            .get(index)
            .map(|node| node.reasoning.clone())
            .unwrap_or_default()
    };
    view! {
        <Show when=move || !reasoning().trim().is_empty()>
            <details class="reasoning">
                <summary>"Reasoning"</summary>
                <SlotRegion
                    region="chat.reasoning"
                    occurrence=occurrence.clone()
                    context=context.clone()
                    owner_props=owner_props.clone()
                />
                <pre class="reasoning-text">{reasoning}</pre>
            </details>
        </Show>
    }
}

/// Message images (reference `conversation.chat.message.images` /
/// `conversation.chat.user.images` single seats).
#[component]
fn ChatImages(
    images: Vec<String>,
    region: &'static str,
    occurrence: String,
    context: String,
    owner_props: String,
) -> impl IntoView {
    let present = images.clone();
    let list = Signal::derive(move || images.clone());
    view! {
        <Show when=move || !present.is_empty()>
            <div class="chat-images">
                <For
                    each=move || list.get()
                    key=|url| url.clone()
                    children=move |url| view! { <img class="chat-image" src=url /> }
                />
                <SlotRegion
                    region=region
                    occurrence=occurrence.clone()
                    context=context.clone()
                    owner_props=owner_props.clone()
                />
            </div>
        </Show>
    }
}

/// Priority of the shell's built-in chat-node renderer in the keyed cell.
///
/// The reference chat package is an ordinary SlotMap entry, so `dsh-genui`
/// shadows `assistant-step` with `priority: -1` and captures the built-in
/// component. The shell keeps the shadowing contract; the capture half is
/// impossible for a Leptos view inside a sandboxed frame (documented in
/// ADR-042) and a plugin with the default priority keeps the built-in view.
const CORE_RENDERER_PRIORITY: i64 = 0;

/// Node kinds the shell's core chat view owns.
fn is_core_chat_kind(kind: &str) -> bool {
    matches!(kind, "user" | "assistant-step")
}

/// Which renderer owns one `conversation.chat.node` cell.
#[derive(Clone, Debug, PartialEq)]
enum ChatNodeRenderer {
    /// The shell's built-in view (no registration, a non-shadowing one, or a
    /// crashed winner).
    Builtin,
    /// A plugin frame, identified by the token the shell mounts for it.
    Plugin { token: String },
}

/// Resolves one chat-node cell: built-in view or the winning plugin frame.
///
/// `errors` holds frame tokens that reported a crash; a crashed winner yields
/// to the built-in view, so a broken renderer never leaves an empty message.
fn chat_node_renderer(
    slots: &[ClientSlot],
    kind: &str,
    occurrence: &str,
    errors: &BTreeMap<String, String>,
) -> ChatNodeRenderer {
    let core = is_core_chat_kind(kind);
    let mut candidates: Vec<&ClientSlot> = slots
        .iter()
        .filter(|slot| {
            slot.name == "conversation.chat.node" && slot.kind == "keyed" && slot.key == kind
        })
        .filter(|slot| !core || slot.priority < CORE_RENDERER_PRIORITY)
        .collect();
    candidates.sort_by(|left, right| {
        left.priority
            .cmp(&right.priority)
            .then(left.order.cmp(&right.order))
            .then(left.plugin.cmp(&right.plugin))
            .then(left.id.cmp(&right.id))
    });
    match candidates.first() {
        None => ChatNodeRenderer::Builtin,
        Some(slot) => {
            let token = slot_token(slot, occurrence);
            if errors.contains_key(&token) {
                ChatNodeRenderer::Builtin
            } else {
                ChatNodeRenderer::Plugin { token }
            }
        }
    }
}

/// One conversation row: the reference chat view's node seat.
///
/// The keyed `conversation.chat.node` renderer replaces the built-in view when a
/// plugin shadows that cell (core kinds: a negative priority); the per-node
/// surfaces (reasoning, images, text interaction, user.before chain) mount
/// around it.
#[component]
fn ChatNodeRow(index: usize) -> impl IntoView {
    let ui = expect_context::<UiState>();
    let initial = ui
        .nodes
        .get_untracked()
        .get(index)
        .cloned()
        .unwrap_or_else(|| ChatNode::placeholder(index));
    let key = initial.key.clone();
    let kind = initial.kind.clone();
    let turn = initial.turn;
    let occurrence = key.clone();
    let context = serde_json::json!({"node": key, "kind": kind, "index": index}).to_string();
    let owner = chat_node_owner(&initial);
    let is_user = kind == "user";
    let images = initial.images.clone();
    let user_owner = serde_json::json!({
        "source": {"role": "user", "index": index},
        "kind": "user",
        "node": {"key": initial.key, "kind": "user", "data": {"text": initial.text}},
    })
    .to_string();
    // `.message` stays on the row: the legacy `message.action` extension seat
    // and the existing smoke/e2e selectors key off it.
    let class = if is_user {
        "chat-node message user".to_owned()
    } else {
        "chat-node message assistant".to_owned()
    };
    let role = if is_user { "user" } else { "assistant" };
    let action_context = serde_json::json!({"index": index, "role": role}).to_string();
    let action_occurrence = index.to_string();
    // Whether a plugin renders this node kind instead of the built-in view.
    // Only `slots` is tracked, so streamed text never remounts the slot frame.
    // The core kinds are ordinary entries of the same keyed cell at
    // `CORE_RENDERER_PRIORITY`, so a plugin that opts in with a lower priority
    // (the reference `dsh-genui` uses `priority: -1`) shadows them; a
    // registration at the default priority keeps the built-in view.
    let kind_renderer = kind.clone();
    let occurrence_renderer = occurrence.clone();
    let renderer = move || {
        chat_node_renderer(
            &ui.slots.get(),
            &kind_renderer,
            &occurrence_renderer,
            &ui.renderer_errors.get(),
        )
    };
    let replaced = move || matches!(renderer(), ChatNodeRenderer::Plugin { .. });
    let kind_state = kind.clone();
    let occurrence_state = occurrence.clone();
    let state_attr = move || match chat_node_renderer(
        &ui.slots.get(),
        &kind_state,
        &occurrence_state,
        &ui.renderer_errors.get(),
    ) {
        ChatNodeRenderer::Builtin => "builtin".to_owned(),
        ChatNodeRenderer::Plugin { .. } => "plugin".to_owned(),
    };
    let kind_token = kind.clone();
    let occurrence_token = occurrence.clone();
    let token_attr = move || match chat_node_renderer(
        &ui.slots.get(),
        &kind_token,
        &occurrence_token,
        &ui.renderer_errors.get(),
    ) {
        ChatNodeRenderer::Builtin => String::new(),
        ChatNodeRenderer::Plugin { token } => token,
    };
    let entry_key = kind.clone();
    let owner_slot = owner.clone();
    let context_slot = context.clone();
    let occurrence_slot = occurrence.clone();
    let node_key = key.clone();
    let node_kind = kind.clone();
    view! {
        <div
            class=class
            data-chat-flow-key=node_key
            data-chat-flow-kind=node_kind
            data-turn=turn.to_string()
            data-renderer-state=state_attr
            data-renderer-token=token_attr
        >
            {move || {
                if replaced() {
                    view! {
                        <SlotRegion
                            region="chat.node"
                            entry_key=entry_key.clone()
                            occurrence=occurrence_slot.clone()
                            context=context_slot.clone()
                            owner_props=owner_slot.clone()
                        />
                    }
                        .into_any()
                } else {
                    let text = move || {
                        ui.nodes
                            .get()
                            .get(index)
                            .map(|node| node.text.clone())
                            .unwrap_or_default()
                    };
                    if is_user {
                        view! { <div class="bubble">{text}</div> }.into_any()
                    } else {
                        view! {
                            <div class="assistant-text">
                                <Markdown text=text() />
                            </div>
                            <ToolCallList index=index />
                        }
                            .into_any()
                    }
                }
            }}
            {if is_user {
                view! {
                    <SlotRegion
                        region="chat.user.before"
                        occurrence=occurrence.clone()
                        context=context.clone()
                        owner_props=user_owner.clone()
                    />
                    <SlotRegion
                        region="message.action"
                        occurrence=action_occurrence.clone()
                        context=action_context.clone()
                        owner_props=user_owner.clone()
                    />
                    <ChatImages
                        images=images.clone()
                        region="chat.user.images"
                        occurrence=occurrence.clone()
                        context=context.clone()
                        owner_props=owner.clone()
                    />
                }
                    .into_any()
            } else {
                view! {
                    <ChatReasoning
                        index=index
                        occurrence=occurrence.clone()
                        context=context.clone()
                        owner_props=owner.clone()
                    />
                    <ChatImages
                        images=images.clone()
                        region="chat.images"
                        occurrence=occurrence.clone()
                        context=context.clone()
                        owner_props=owner.clone()
                    />
                    <SlotRegion
                        region="chat.text-interaction"
                        occurrence=occurrence.clone()
                        context=context.clone()
                        owner_props=owner.clone()
                    />
                    <SlotRegion
                        region="message.action"
                        occurrence=action_occurrence.clone()
                        context=action_context.clone()
                    />
                }
                    .into_any()
            }}
            <button
                class="message-copy"
                title="Copy message text"
                on:click=move |_| copy_node_text(ui.nodes, index, ui.status)
            ><Icon name="copy" /></button>
        </div>
    }
}

/// Turn tail row: the `conversation.chat.turnTail` seat plus the assistant
/// actions seat, mounted once per finished turn (reference `TurnTailNodeView`).
#[component]
fn ChatTurnTail(turn: usize, seq: usize, message_id: String) -> impl IntoView {
    let owner = serde_json::json!({
        "turn": turn,
        "seq": seq,
        "openFile": {"$callback": "openFile"},
    })
    .to_string();
    let actions_owner = serde_json::json!({"messageId": message_id}).to_string();
    let context = serde_json::json!({"turn": turn, "seq": seq}).to_string();
    let jump_label = format!("Turn {}", turn + 1);
    view! {
        <div class="turn-tail" data-turn-tail=turn.to_string()>
            <button
                class="turn-jump"
                on:click=move |_| {
                    let selector = format!("[data-turn=\"{turn}\"]");
                    if let Some(element) = web_sys::window()
                        .and_then(|window| window.document())
                        .and_then(|document| document.query_selector(&selector).ok().flatten())
                    {
                        element.scroll_into_view();
                    }
                }
            >{jump_label}</button>
            <SlotRegion
                region="chat.turnTail"
                occurrence=format!("tail-{turn}")
                context=context.clone()
                owner_props=owner
            />
            <SlotRegion
                region="chat.assistant-actions"
                occurrence=format!("actions-{turn}")
                context=context
                owner_props=actions_owner
            />
        </div>
    }
}

#[derive(Clone, PartialEq)]
struct UiAttachment {
    id: u32,
    name: String,
    media_type: String,
    data: String,
    preview: String,
}

/// File types the composer accepts. Mirrors the server's classification:
/// images travel as image blocks, PDFs are reduced to text server-side and
/// text-like files are inlined.
fn attachment_accepted(media_type: &str, name: &str) -> bool {
    if matches!(
        media_type,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    ) || media_type == "application/pdf"
    {
        return true;
    }
    if media_type.starts_with("text/")
        || matches!(
            media_type,
            "application/json"
                | "application/xml"
                | "application/yaml"
                | "application/x-yaml"
                | "application/toml"
                | "application/csv"
                | "application/x-ndjson"
        )
    {
        return true;
    }
    let extension = name
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    (media_type.is_empty() || media_type == "application/octet-stream")
        && matches!(
            extension.as_str(),
            "pdf" | "txt"
                | "text"
                | "md"
                | "markdown"
                | "log"
                | "json"
                | "jsonl"
                | "csv"
                | "tsv"
                | "xml"
                | "yaml"
                | "yml"
                | "toml"
                | "ini"
                | "cfg"
                | "conf"
                | "rs"
                | "py"
                | "js"
                | "ts"
                | "tsx"
                | "jsx"
                | "go"
                | "java"
                | "rb"
                | "sh"
                | "zsh"
                | "sql"
                | "html"
                | "css"
                | "tex"
        )
}

fn attachment_kind(media_type: &str, name: &str) -> &'static str {
    if media_type == "application/pdf" || name.to_ascii_lowercase().ends_with(".pdf") {
        "PDF"
    } else if media_type.starts_with("image/") {
        "IMG"
    } else {
        "TXT"
    }
}

/// Image previews of the user bubble: non-image attachments have an empty
/// preview and must not become an empty `<img>` (or inflate imageCount).
fn attachment_previews(attachments: &[UiAttachment]) -> Vec<String> {
    attachments
        .iter()
        .filter(|attachment| !attachment.preview.is_empty())
        .map(|attachment| attachment.preview.clone())
        .collect()
}

fn read_attachment_files(
    files: web_sys::FileList,
    attachments: RwSignal<Vec<UiAttachment>>,
    next_id: RwSignal<u32>,
    note: RwSignal<String>,
) {
    for index in 0..files.length() {
        let Some(file) = files.get(index) else {
            continue;
        };
        let file_media = file.type_().to_ascii_lowercase();
        let name = file.name();
        if file.size() > 8.0 * 1024.0 * 1024.0 {
            note.set(format!("{name} is larger than 8 MiB"));
            continue;
        }
        if !attachment_accepted(&file_media, &name) {
            note.set(format!("{name} has an unsupported type"));
            continue;
        }
        if attachments.get_untracked().len() >= 5 {
            note.set("At most 5 attachments per message".to_owned());
            break;
        }
        let Ok(reader) = web_sys::FileReader::new() else {
            continue;
        };
        let reader_for_load = reader.clone();
        let onload = Closure::once_into_js(move |_event: web_sys::Event| {
            let Ok(result) = reader_for_load.result() else {
                return;
            };
            let Some(url) = result.as_string() else {
                return;
            };
            let Some((prefix, data)) = url.split_once(',') else {
                return;
            };
            let declared = prefix
                .trim_start_matches("data:")
                .split(';')
                .next()
                .unwrap_or_default()
                .to_owned();
            let media_type = if file_media.is_empty() || file_media == "application/octet-stream" {
                declared
            } else {
                file_media
            };
            let data = data.to_owned();
            // Only images get an inline preview; other files render as chips.
            let preview = if media_type.starts_with("image/") {
                url
            } else {
                String::new()
            };
            let id = next_id.get_untracked();
            next_id.set(id + 1);
            attachments.update(|list| {
                list.push(UiAttachment {
                    id,
                    name,
                    media_type,
                    data,
                    preview,
                });
            });
            note.set(String::new());
        });
        reader.set_onload(Some(onload.unchecked_ref()));
        let _ = reader.read_as_data_url(&file);
    }
}

/// One message held back while a turn is running. The shell queues locally
/// because the server answers 409 to a turn started while one is active; the
/// queue drains one item at a time when that turn settles.
#[derive(Clone, PartialEq)]
struct QueuedTurn {
    id: u32,
    text: String,
    preset: String,
    access: String,
    attachments: Vec<UiAttachment>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct SessionQueueResponse {
    #[serde(default)]
    turns: Vec<Value>,
}

fn queued_turn_value(item: &QueuedTurn) -> Value {
    serde_json::json!({
        "prompt": item.text,
        "preset": item.preset,
        "access": item.access,
        "attachments": item
            .attachments
            .iter()
            .map(|attachment| serde_json::json!({
                "name": attachment.name,
                "media_type": attachment.media_type,
                "data": attachment.data,
            }))
            .collect::<Vec<_>>(),
    })
}

fn queued_turn_from_value(value: &Value, id: u32) -> Option<QueuedTurn> {
    let text = value["prompt"].as_str().unwrap_or_default().to_owned();
    let attachments: Vec<UiAttachment> = value["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, attachment)| {
            let media_type = attachment["media_type"].as_str()?.to_owned();
            let data = attachment["data"].as_str()?.to_owned();
            let name = attachment["name"].as_str().unwrap_or_default().to_owned();
            let preview = if media_type.starts_with("image/") {
                format!("data:{media_type};base64,{data}")
            } else {
                String::new()
            };
            Some(UiAttachment {
                id: index as u32 + 1,
                name,
                media_type,
                data,
                preview,
            })
        })
        .collect();
    if text.trim().is_empty() && attachments.is_empty() {
        return None;
    }
    let preset = value["preset"]
        .as_str()
        .filter(|preset| PRESET_OPTIONS.iter().any(|option| option.key == *preset))
        .unwrap_or("coding")
        .to_owned();
    let access = value["access"]
        .as_str()
        .filter(|access| ACCESS_OPTIONS.iter().any(|option| option.key == *access))
        .unwrap_or("workspace_write")
        .to_owned();
    Some(QueuedTurn {
        id,
        text,
        preset,
        access,
        attachments,
    })
}

#[derive(Clone, PartialEq)]
struct TodoItemView {
    content: String,
    status: String,
}

/// Latest plan from the transcript: the `todo` tool replaces the whole list on
/// every call, so the last call's input is the current plan. A reload rebuilds
/// the same calls from the session journal, so the panel survives navigation.
fn current_todos(nodes: &[ChatNode]) -> Vec<TodoItemView> {
    for node in nodes.iter().rev() {
        for call in node.calls.iter().rev() {
            if call.name != "todo" {
                continue;
            }
            let Some(items) = call.input.get("items").and_then(Value::as_array) else {
                continue;
            };
            return items
                .iter()
                .filter_map(|item| {
                    Some(TodoItemView {
                        content: item.get("content")?.as_str()?.to_owned(),
                        status: item
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or("pending")
                            .to_owned(),
                    })
                })
                .collect();
        }
    }
    Vec::new()
}

/// Starts one turn: the user node is projected immediately and the request is
/// fired without waiting, so the composer is free for the next message.
#[allow(clippy::too_many_arguments)]
fn dispatch_turn(
    session: String,
    token: String,
    preset: String,
    access: String,
    text: String,
    attachments: Vec<UiAttachment>,
    nodes: RwSignal<Vec<ChatNode>>,
    busy: RwSignal<bool>,
    streaming: RwSignal<bool>,
    status: RwSignal<String>,
) {
    let images = attachment_previews(&attachments);
    nodes.update(|items| {
        let turn = items.iter().filter(|node| node.kind == "user").count() + 1;
        let seq = items.len();
        items.push(ChatNode {
            key: format!("{turn}:{seq}"),
            kind: "user".into(),
            turn,
            status: "settled".into(),
            text: text.clone(),
            reasoning: String::new(),
            images,
            calls: Vec::new(),
            seq,
            message_id: format!("m{seq}"),
        });
    });
    busy.set(true);
    streaming.set(false);
    let attachment_values: Vec<Value> = attachments
        .into_iter()
        .map(|attachment| {
            serde_json::json!({
                "name": attachment.name,
                "media_type": attachment.media_type,
                "data": attachment.data,
            })
        })
        .collect();
    spawn_local(async move {
        let result = post_json::<Value>(
            &format!("/v1/sessions/{session}/turns"),
            &token,
            &serde_json::json!({
                "prompt": text,
                "preset": preset,
                "access": access,
                "attachments": attachment_values,
            }),
        )
        .await;
        if let Err(error) = result {
            status.set(format!("error: {error}"));
            busy.set(false);
        }
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PresetOption {
    key: &'static str,
    label: &'static str,
    role: &'static str,
    description: &'static str,
}

const PRESET_OPTIONS: [PresetOption; 4] = [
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

fn preset_options(query: &str) -> Vec<PresetOption> {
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

fn preset_label(key: &str) -> &'static str {
    PRESET_OPTIONS
        .iter()
        .find(|option| option.key == key)
        .map_or("Coding", |option| option.label)
}

fn preset_role(key: &str) -> &'static str {
    PRESET_OPTIONS
        .iter()
        .find(|option| option.key == key)
        .map_or("Engineer", |option| option.role)
}

fn preset_icon(key: &str) -> &'static str {
    match key {
        "plan" => "shield",
        "coding" => "code",
        "question" => "help",
        _ => "network",
    }
}

/// Account rows show an em dash instead of an empty cell when the server has
/// not reported a field (e.g. an older server without the identity handshake).
fn or_dash(value: &str) -> String {
    if value.trim().is_empty() {
        "—".to_owned()
    } else {
        value.to_owned()
    }
}

/// New sessions start as Coding until the health handshake reports the home's
/// `ui.default_preset`; the per-session choice is persisted by the server.
fn initial_preset() -> String {
    "coding".to_owned()
}

#[derive(Clone, Copy)]
struct AccessOption {
    key: &'static str,
    label: &'static str,
    description: &'static str,
    experimental: bool,
}

const ACCESS_OPTIONS: [AccessOption; 4] = [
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

fn access_label(key: &str) -> &'static str {
    ACCESS_OPTIONS
        .iter()
        .find(|option| option.key == key)
        .map_or("Workspace write", |option| option.label)
}

fn access_available(server: &str, key: &str) -> bool {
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
fn sends_on_enter(enabled: bool, shift: bool, meta: bool, ctrl: bool, composing: bool) -> bool {
    !shift && !composing && (enabled || meta || ctrl)
}

fn initial_access() -> String {
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item("dshr-access").ok().flatten())
        .filter(|value| ACCESS_OPTIONS.iter().any(|option| option.key == value))
        .unwrap_or_else(|| "workspace_write".to_owned())
}

fn store_access(value: &str) {
    if let Some(storage) =
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    {
        let _ = storage.set_item("dshr-access", value);
    }
}

#[component]
fn PackageCard(
    package: PackageHit,
    average: f64,
    count: usize,
    on_install: Callback<String>,
    on_info: Callback<String>,
    on_review: Callback<String>,
) -> impl IntoView {
    let name = package.name.clone();
    let install_name = name.clone();
    let info_name = name.clone();
    let review_name = name.clone();
    let category = package.category.clone();
    view! {
        <article class="plugin-card">
            <div class="plugin-card-head">
                <div class="plugin-art"><Icon name="plugins" /></div>
                <div class="plugin-card-copy">
                    <h4>{package.name.clone()}</h4>
                    <p>{package.description.clone()}</p>
                </div>
            </div>
            <div class="plugin-card-meta">
                {(!category.is_empty()).then(|| view! { <span class="plugin-tag">{category}</span> })}
                <span class="plugin-rating">{format!("★ {average:.1} ({count})")}</span>
            </div>
            <div class="plugin-card-actions">
                <button class="primary" on:click=move |_| on_install.run(install_name.clone())>"Install"</button>
                <button on:click=move |_| on_info.run(info_name.clone())>"Info"</button>
                <button on:click=move |_| on_review.run(review_name.clone())>"Review"</button>
            </div>
        </article>
    }
}

#[component]
fn App() -> impl IntoView {
    let token = RwSignal::new(initial_token());
    let status = RwSignal::new(String::from("offline"));
    let sessions = RwSignal::new(Vec::<SessionSummary>::new());
    let session_query = RwSignal::new(String::new());
    // Client-side filter over the loaded sidebars: title, id or model.
    let visible_sessions = Memo::new(move |_| {
        let query = session_query.get().trim().to_lowercase();
        let all = sessions.get();
        if query.is_empty() {
            return all;
        }
        all.into_iter()
            .filter(|session| session_matches(session, &query))
            .collect()
    });
    let nodes = RwSignal::new(Vec::<ChatNode>::new());
    let providers = RwSignal::new(Vec::<ProviderInfo>::new());
    let active_model = RwSignal::new(ActiveModel::default());
    let current = RwSignal::new(None::<String>);
    let prompt = RwSignal::new(String::new());
    let attachments = RwSignal::new(Vec::<UiAttachment>::new());
    // Why the last picked file was refused; cleared by the next accepted file.
    let attachment_note = RwSignal::new(String::new());
    let usage = RwSignal::new(UsageView::default());
    let attachment_next_id = RwSignal::new(0u32);
    let preset = RwSignal::new(initial_preset());
    // Server-side default for new sessions (`ui.default_preset`); separate from
    // `preset`, which is the mode of the session currently open.
    let default_preset = RwSignal::new(String::from("coding"));
    // Enter sends by default; General can turn it into a plain newline.
    let enter_to_send = RwSignal::new(true);
    let access = RwSignal::new(initial_access());
    let server_access = RwSignal::new(String::from("workspace_write"));
    let access_menu_open = RwSignal::new(false);
    let full_access_confirm = RwSignal::new(false);
    let full_access_ack = RwSignal::new(false);
    let preset_menu_open = RwSignal::new(false);
    let preset_index = RwSignal::new(0usize);
    let slash_query = Memo::new(move |_| {
        let value = prompt.get();
        let rest = value.strip_prefix('/')?;
        if rest.contains(char::is_whitespace) {
            None
        } else {
            Some(rest.to_lowercase())
        }
    });
    let visible_presets = Memo::new(move |_| {
        let query = if preset_menu_open.get() {
            String::new()
        } else {
            slash_query.get().unwrap_or_default()
        };
        preset_options(&query)
    });
    let show_preset_menu = move || preset_menu_open.get() || slash_query.get().is_some();
    let context_window = Memo::new(move |_| {
        let active = active_model.get();
        providers
            .get()
            .into_iter()
            .find(|provider| provider.id == active.provider)
            .and_then(|provider| {
                provider
                    .models
                    .into_iter()
                    .find(|model| model.id == active.model)
                    .and_then(|model| model.context_window)
            })
    });
    let busy = RwSignal::new(false);
    let streaming = RwSignal::new(false);
    let at_bottom = RwSignal::new(true);
    let queue = RwSignal::new(Vec::<QueuedTurn>::new());
    let queue_next_id = RwSignal::new(1u32);
    // False between selecting a session and reading its persisted queue: the
    // persistence effect must not overwrite the file with the empty local list.
    let queue_synced = RwSignal::new(true);
    // Bumped by the server's `queue` SSE event; the shell re-reads the
    // persisted list instead of guessing which turn the server started.
    let queue_version = RwSignal::new(0u32);
    // Command palette (Cmd/Ctrl+K).
    let palette_open = RwSignal::new(false);
    let palette_query = RwSignal::new(String::new());
    let palette_index = RwSignal::new(0usize);
    let todo_collapsed = RwSignal::new(true);
    let approval = RwSignal::new(None::<ApprovalInfo>);
    let question = RwSignal::new(None::<QuestionInfo>);
    let answer = RwSignal::new(String::new());
    let tools = RwSignal::new(Vec::<ToolInfo>::new());
    let plugins_open = RwSignal::new(false);
    let plugins_tab = RwSignal::new("discover".to_string());
    let plugin_query = RwSignal::new(String::new());
    let plugin_hits = RwSignal::new(Vec::<PackageHit>::new());
    let installed_plugins = RwSignal::new(Vec::<InstalledPlugin>::new());
    // Registry check results, keyed by plugin alias; empty until the user asks.
    let plugin_updates = RwSignal::new(BTreeMap::<String, PluginUpdate>::new());
    let checking_updates = RwSignal::new(false);
    let featured = RwSignal::new(Vec::<PackageHit>::new());
    let ratings = RwSignal::new(BTreeMap::<String, u8>::new());
    let reviews = RwSignal::new(BTreeMap::<String, ReviewSummary>::new());
    let plugin_status = RwSignal::new(String::new());
    let plugin_info = RwSignal::new(None::<PluginInfoView>);
    let clients = RwSignal::new(Vec::<ClientHalfInfo>::new());
    let live_plugins = RwSignal::new(Vec::<LivePlugin>::new());
    let initial_panel = initial_panel();
    let panel_plugin = RwSignal::new(None::<ClientHalfInfo>);
    let pending_panel = RwSignal::new(initial_panel.clone());
    // Every client half is mounted at startup as a hidden registry frame, in
    // `inject` order: that is how the shell knows every slot (and its region)
    // before a panel is opened. Slot frames themselves are mounted per region.
    let registry_frames = RwSignal::new(Vec::<String>::new());
    let slots = RwSignal::new(Vec::<ClientSlot>::new());
    // Selected `panel`-region slot of the open plugin stage.
    let active_slot = RwSignal::new(None::<String>);
    // Bumped after a plugin reload so every frame of that plugin fetches the
    // new bundle.
    let frame_versions = RwSignal::new(BTreeMap::<String, u32>::new());
    let panel_error = RwSignal::new(String::new());
    // Nested-slot anchors and chain election state live in the shell context so
    // SlotFrame/ChainHost components and the window message handler share them.
    let anchors = RwSignal::new(BTreeMap::<String, Vec<SlotAnchor>>::new());
    let chains = RwSignal::new(BTreeMap::<String, ChainInstance>::new());
    let renderer_errors = RwSignal::new(BTreeMap::<String, String>::new());
    let nested = RwSignal::new(BTreeMap::<String, (String, String)>::new());
    // Owner-callback surfaces: `openFile` opens a file inspector, `inspectCall`
    // opens the tool call that a plugin asked about.
    let file_preview = RwSignal::new(None::<FilePreview>);
    let call_inspector = RwSignal::new(None::<Value>);
    let open_file = move |path: String| {
        if path.trim().is_empty() {
            status.set("openFile: empty path".into());
            return;
        }
        let token_value = token.get_untracked();
        let requested = path.clone();
        file_preview.set(Some(FilePreview {
            path: path.clone(),
            content: String::new(),
            error: String::new(),
            loading: true,
        }));
        spawn_local(async move {
            let route = format!("/v1/workspace/file?path={}", encode(&requested));
            match get_json::<Value>(&route, &token_value).await {
                Ok(value) => {
                    let content = value["content"].as_str().unwrap_or_default().to_owned();
                    let truncated = value["truncated"].as_bool().unwrap_or(false);
                    file_preview.set(Some(FilePreview {
                        path: value["path"]
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or(requested.clone()),
                        content,
                        error: if truncated {
                            "truncated to the preview limit".to_owned()
                        } else {
                            String::new()
                        },
                        loading: false,
                    }));
                }
                Err(error) => {
                    file_preview.set(Some(FilePreview {
                        path: requested,
                        content: String::new(),
                        error,
                        loading: false,
                    }));
                }
            }
        });
    };
    let inspect_call = move |call_id: String| {
        let found = nodes
            .get_untracked()
            .iter()
            .flat_map(|node| node.calls.iter())
            .find(|call| call.id == call_id)
            .map(|call| {
                serde_json::json!({
                    "id": call.id,
                    "name": call.name,
                    "input": call.input,
                    "ok": call.ok,
                    "result": call.result,
                })
            });
        match found {
            Some(value) => call_inspector.set(Some(value)),
            None => status.set(format!("inspectCall: unknown call '{call_id}'")),
        }
    };

    let bump_frame = move |name: &str| {
        let name = name.to_owned();
        frame_versions.update(|versions| {
            let version = versions.entry(name).or_insert(0);
            *version += 1;
        });
    };

    let open_panel = move |half: ClientHalfInfo| {
        panel_error.set(String::new());
        // The stage picks the first `panel` registration once it arrives.
        active_slot.set(None);
        panel_plugin.set(Some(half));
    };

    let close_panel = move || {
        panel_plugin.set(None);
        active_slot.set(None);
        panel_error.set(String::new());
    };
    let version = RwSignal::new(String::new());
    // Labels mount before any fetch resolves, so Russian is the initial guess
    // and the first health reply corrects it. Mirrors `ui.language`'s default.
    let lang = RwSignal::new(dshr_i18n::Lang::Ru);
    let account = RwSignal::new(AccountInfo::default());
    // General settings: the select mirrors `ui.language`; empty means "not
    // loaded yet" so the first render falls back to the lang signal.
    let settings_language = RwSignal::new(String::new());
    let settings_ui_status = RwSignal::new(String::new());
    // Read-only mirror of the desktop shell's updater state file.
    let desktop_update = RwSignal::new(DesktopUpdateResponse::default());
    let custom_frame = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .is_some_and(|search| search.contains("frame=custom"))
        && web_sys::window()
            .and_then(|window| js_sys::Reflect::get(&window, &"__TAURI__".into()).ok())
            .is_some_and(|value| !value.is_undefined());
    let initial_theme = web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item("dshr-theme").ok().flatten())
        .or_else(|| {
            web_sys::window()
                .and_then(|window| window.location().search().ok())
                .filter(|search| search.contains("theme=light"))
                .map(|_| "light".to_owned())
        })
        .unwrap_or_else(|| "dark".to_owned());
    let initial_sidebar_collapsed = web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item("dshr-sidebar-collapsed").ok().flatten())
        .is_some_and(|value| value == "1");
    let sidebar_collapsed = RwSignal::new(initial_sidebar_collapsed);
    let sidebar_mobile_open = RwSignal::new(false);
    let initial_sidebar_width = web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item("dshr-sidebar-width").ok().flatten())
        .and_then(|value| value.parse::<i32>().ok())
        .map_or(280, |width| width.clamp(264, 420));
    let sidebar_width = RwSignal::new(initial_sidebar_width);
    // Derived once per boolean flip: dragging the width must not remount slot
    // frames on every pointer move.
    let wide_layout = Memo::new(move |_| host_wide(sidebar_collapsed.get(), sidebar_width.get()));
    let resizing_sidebar = RwSignal::new(false);
    let resize_start_x = RwSignal::new(0);
    let resize_start_width = RwSignal::new(initial_sidebar_width);
    let toggle_sidebar = move || {
        let collapsed = !sidebar_collapsed.get_untracked();
        sidebar_collapsed.set(collapsed);
        if let Some(storage) =
            web_sys::window().and_then(|window| window.local_storage().ok().flatten())
        {
            let _ = storage.set_item("dshr-sidebar-collapsed", if collapsed { "1" } else { "0" });
        }
    };
    let settings_open = RwSignal::new(false);
    let settings_tab = RwSignal::new("connection".to_owned());
    let settings_brave = RwSignal::new(String::new());
    let settings_search = RwSignal::new(String::new());
    let load_search = move || {
        let value = token.get_untracked();
        spawn_local(async move {
            match get_json::<SearchConfigResponse>("/v1/config/search", &value).await {
                Ok(config) => {
                    let source = if config.env_override {
                        "env".to_owned()
                    } else if config.source.is_empty() {
                        "не задан".to_owned()
                    } else {
                        config.source.clone()
                    };
                    settings_search.set(if config.configured {
                        let base = if config.base_url.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", config.base_url)
                        };
                        format!("configured ({source}) {}{base}", config.api_key_masked)
                    } else {
                        "Brave Search key не задан: web_search вернёт ошибку".to_owned()
                    });
                }
                Err(error) => settings_search.set(format!("error: {error}")),
            }
        });
    };
    let settings_server = RwSignal::new(String::new());
    let load_ui_config = move || {
        let value = token.get_untracked();
        spawn_local(async move {
            match get_json::<UiConfigResponse>("/v1/config/ui", &value).await {
                Ok(config) => {
                    if !config.language.is_empty() {
                        lang.set(dshr_i18n::Lang::parse(&config.language));
                        settings_language.set(config.language.clone());
                    }
                    if PRESET_OPTIONS.iter().any(|option| option.key == config.default_preset) {
                        default_preset.set(config.default_preset.clone());
                    }
                    enter_to_send.set(config.enter_to_send);
                    settings_ui_status.set(format!(
                        "language: {} · default: {}",
                        config.language, config.default_preset
                    ));
                }
                Err(error) => settings_ui_status.set(format!("error: {error}")),
            }
        });
    };
    let load_desktop_update = move || {
        let value = token.get_untracked();
        spawn_local(async move {
            if let Ok(state) = get_json::<DesktopUpdateResponse>("/v1/desktop/update", &value).await {
                desktop_update.set(state);
            }
        });
    };
    let save_enter_to_send = move |enabled: bool| {
        let token_value = token.get_untracked();
        let status = settings_ui_status;
        spawn_local(async move {
            let body = serde_json::json!({"enter_to_send": enabled});
            match post_json::<Value>("/v1/config/ui", &token_value, &body).await {
                Ok(_) => {
                    enter_to_send.set(enabled);
                    status.set(format!(
                        "Enter {}",
                        if enabled { "sends" } else { "inserts a newline" }
                    ));
                }
                Err(error) => status.set(format!("error: {error}")),
            }
        });
    };
    let save_default_preset = move |value: String| {
        let token_value = token.get_untracked();
        let status = settings_ui_status;
        spawn_local(async move {
            let body = serde_json::json!({"default_preset": value.clone()});
            match post_json::<Value>("/v1/config/ui", &token_value, &body).await {
                Ok(_) => {
                    default_preset.set(value.clone());
                    // No session is open: the composer is about to start one,
                    // so it should show the mode it will actually use.
                    if current.get_untracked().is_none() {
                        preset.set(value.clone());
                    }
                    status.set(format!("default preset: {value}"));
                }
                Err(error) => status.set(format!("error: {error}")),
            }
        });
    };
    let save_language = move |language: String| {
        let value = token.get_untracked();
        let status = settings_ui_status;
        spawn_local(async move {
            let body = serde_json::json!({"language": language.clone()});
            match post_json::<Value>("/v1/config/ui", &value, &body).await {
                Ok(_) => {
                    lang.set(dshr_i18n::Lang::parse(&language));
                    settings_language.set(language.clone());
                    status.set(format!("language saved: {language}"));
                }
                Err(error) => status.set(format!("error: {error}")),
            }
        });
    };
    let save_credential_onboarding = move |enabled: bool| {
        let value = token.get_untracked();
        let status = settings_ui_status;
        spawn_local(async move {
            match post_json::<Value>(
                "/v1/config/ui",
                &value,
                &serde_json::json!({"credential_onboarding": enabled}),
            )
            .await
            {
                Ok(_) => {
                    account.update(|info| info.credential_onboarding = enabled);
                    status.set(format!(
                        "credential onboarding: {}",
                        if enabled { "on" } else { "off" }
                    ));
                }
                Err(error) => status.set(format!("error: {error}")),
            }
        });
    };
    // The Account section is a read-only projection of the health handshake;
    // a refresh re-reads the same fields the startup path got.
    let load_account = move || {
        let value = token.get_untracked();
        spawn_local(async move {
            if let Ok(health) = get_json::<HealthResponse>("/v1/health", &value).await {
                apply_health(
                    health,
                    version,
                    lang,
                    account,
                    server_access,
                    access,
                    default_preset,
                    preset,
                    current,
                    enter_to_send,
                );
            }
        });
    };
    let load_server = move || {
        let value = token.get_untracked();
        spawn_local(async move {
            let origin = web_sys::window()
                .and_then(|window| window.location().origin().ok())
                .unwrap_or_default();
            let health = match get_json::<Value>("/v1/health", &value).await {
                Ok(answer) => answer
                    .get("status")
                    .and_then(|status| status.as_str())
                    .unwrap_or("ok")
                    .to_owned(),
                Err(error) => format!("error: {error}"),
            };
            let model = match get_json::<ModelConfigResponse>("/v1/config/model", &value).await {
                Ok(config) => {
                    let effort = config
                        .reasoning_effort
                        .map(|level| format!(" · reasoning {level}"))
                        .unwrap_or_default();
                    format!("{} · {}{effort}", config.active_provider, config.model)
                }
                Err(_) => "unknown".to_owned(),
            };
            settings_server.set(format!(
                "{origin} · health: {health} · active: {model}\nРежим (встроенный сервер / attach) и URL задаются в Settings десктопа."
            ));
        });
    };
    let save_search = move || {
        let value = token.get_untracked();
        let body = serde_json::json!({
            "api_key": settings_brave.get_untracked(),
        });
        spawn_local(async move {
            match post_json::<Value>("/v1/config/search", &value, &body).await {
                Ok(_) => {
                    settings_search.set("saved".into());
                    settings_brave.set(String::new());
                }
                Err(error) => settings_search.set(format!("error: {error}")),
            }
        });
    };
    // Deep link used by the desktop shell: `#settings` opens this surface.
    {
        let open_settings = settings_open;
        let load_s = load_search;
        let load_srv = load_server;
        let load_acct = load_account;
        let load_ui = load_ui_config;
        Effect::new(move |_| {
            let hash = web_sys::window()
                .and_then(|window| window.location().hash().ok())
                .unwrap_or_default();
            let search = web_sys::window()
                .and_then(|window| window.location().search().ok())
                .unwrap_or_default();
            if hash == "#settings" || search.contains("settings=1") {
                open_settings.set(true);
                load_s();
                load_srv();
                load_acct();
                load_ui();
            }
        });
    }
    let theme = RwSignal::new(initial_theme);
    let apply_theme = move |value: String| {
        let document = web_sys::window().and_then(|window| window.document());
        if let Some(root) = document
            .as_ref()
            .and_then(|document| document.document_element())
        {
            // `data-theme` stays for the legacy CSS and plugin frames; the
            // official token sheet keys its dark palette off the body marker.
            let _ = root.set_attribute("data-theme", &value);
        }
        if let Some(body) = document.as_ref().and_then(|document| document.body()) {
            if value == "dark" {
                let _ = body.set_attribute("data-ds-dark-theme", "");
            } else {
                let _ = body.remove_attribute("data-ds-dark-theme");
            }
        }
        if let Some(storage) =
            web_sys::window().and_then(|window| window.local_storage().ok().flatten())
        {
            let _ = storage.set_item("dshr-theme", &value);
        }
        // Every mounted frame follows the shell theme without a reload.
        push_theme_all(&value);
    };
    apply_theme(theme.get_untracked());
    provide_context(UiState {
        slots,
        token,
        theme,
        versions: frame_versions,
        anchors,
        chains,
        renderer_errors,
        nested,
        nodes,
        status,
    });
    Effect::new(move |_| {
        let _ = nodes.get();
        scroll_messages_to_bottom();
    });
    // Host state for C-lite hook props and `ctx.get('sessions')`. The sidebar is
    // always expanded in the dshr shell, so `wide` is constant for now.
    let session_entries = move || {
        sessions
            .get_untracked()
            .iter()
            .map(|session| (session.id.clone(), session.model.clone()))
            .collect::<Vec<_>>()
    };
    let broadcast_host_state = move || {
        let entries = session_entries();
        let current_session = current.get_untracked();
        // `wide` follows the real sidebar geometry: a collapsed rail or a
        // dragged-narrow sidebar is not the reference "wide" layout.
        let wide = wide_layout.get_untracked();
        push_host_state_all(&theme.get_untracked(), current_session.as_deref(), &entries, wide);
    };
    {
        let token_value = token.get_untracked();
        spawn_local(async move {
            if let Ok(health) = get_json::<HealthResponse>("/v1/health", &token_value).await {
                apply_health(
                    health,
                    version,
                    lang,
                    account,
                    server_access,
                    access,
                    default_preset,
                    preset,
                    current,
                    enter_to_send,
                );
            }
        });
    }

    let refresh_sessions = move || {
        let value = token.get_untracked();
        if !value.is_empty() {
            store_token(&value);
        }
        let status = status;
        spawn_local(async move {
            match get_json::<SessionsResponse>("/v1/sessions", &value).await {
                Ok(data) => {
                    sessions.set(data.sessions);
                    broadcast_host_state();
                    if let Ok(health) = get_json::<HealthResponse>("/v1/health", &value).await {
                        apply_health(
                    health,
                    version,
                    lang,
                    account,
                    server_access,
                    access,
                    default_preset,
                    preset,
                    current,
                    enter_to_send,
                );
                    }
                    if let Ok(data) =
                        get_json::<ProvidersResponse>("/v1/config/providers", &value).await
                    {
                        active_model.set(data.active);
                        providers.set(data.providers);
                    }
                    if let Ok(installed) =
                        get_json::<InstalledResponse>("/v1/plugins/installed", &value).await
                    {
                        installed_plugins.set(installed.plugins);
                    }
                    if let Ok(catalog) =
                        get_json::<PackagesResponse>("/v1/plugins/catalog", &value).await
                    {
                        featured.set(catalog.packages);
                    }
                    if let Ok(data) =
                        get_json::<RatingsResponse>("/v1/plugins/ratings", &value).await
                    {
                        ratings.set(data.ratings);
                    }
                    if let Ok(data) =
                        get_json::<ReviewsResponse>("/v1/plugins/reviews", &value).await
                    {
                        reviews.set(data.plugins);
                    }
                    if let Ok(list) =
                        get_json::<ClientsResponse>("/v1/plugins/clients", &value).await
                    {
                        let halves = list.clients;
                        apply_clients(clients, registry_frames, slots, halves.clone());
                        if let Some(name) = pending_panel.get_untracked()
                            && let Some(half) =
                                halves.iter().find(|half| half.name == name).cloned()
                        {
                            pending_panel.set(None);
                            open_panel(half);
                        }
                    }
                    if let Ok(list) =
                        get_json::<PluginStatusResponse>("/v1/plugins/status", &value).await
                    {
                        live_plugins.set(list.plugins);
                    }
                    match get_json::<ToolsResponse>("/v1/tools", &value).await {
                        Ok(list) => tools.set(list.tools),
                        Err(error) => plugin_status.set(format!("tools: {error}")),
                    }
                    status.set("connected".into());
                }
                Err(error) => status.set(format!("error: {error}")),
            }
        });
    };

    // A token from the URL or localStorage connects without requiring a click:
    // every client half is mounted eagerly, so the shell needs the plugin list
    // before the first paint.
    Effect::new(move |_| refresh_sessions());
    connect_session_feed(token.get_untracked(), sessions);
    Effect::new(move |_| {
        let Some(window) = web_sys::window() else {
            return;
        };
        let handler = Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(
            move |event: web_sys::KeyboardEvent| {
                if (event.meta_key() || event.ctrl_key())
                    && event.key().eq_ignore_ascii_case("k")
                {
                    event.prevent_default();
                    palette_open.update(|open| *open = !*open);
                    if palette_open.get_untracked() {
                        palette_query.set(String::new());
                        palette_index.set(0);
                    }
                }
            },
        );
        let _ = window
            .add_event_listener_with_callback("keydown", handler.as_ref().unchecked_ref());
        handler.forget();
    });

    let save_permission = move || {
        let Some(id) = current.get_untracked() else {
            return;
        };
        let value = token.get_untracked();
        let preset_value = preset.get_untracked();
        let access_value = access.get_untracked();
        spawn_local(async move {
            let _ = put_json::<Value>(
                &format!("/v1/sessions/{id}/permission"),
                &value,
                &serde_json::json!({
                    "preset": preset_value,
                    "access": access_value,
                }),
            )
            .await;
        });
    };

    let open_session = move |id: String| {
        let value = token.get_untracked();
        // Do not persist the empty list over the previous session's queue
        // while the session switch is in flight.
        queue_synced.set(false);
        current.set(Some(id.clone()));
        queue.set(Vec::new());
        // Attachments and the draft are per session too; the draft survives a
        // switch/reload in localStorage, attachments do not (they are bytes).
        attachments.set(Vec::new());
        attachment_note.set(String::new());
        prompt.set(load_draft(&id));
        nodes.set(Vec::new());
        streaming.set(false);
        approval.set(None);
        usage.set(UsageView::default());
        let id_for_load = id.clone();
        let value_for_load = value.clone();
        let status = status;
        let permission_id = id.clone();
        let permission_token = value.clone();
        spawn_local(async move {
            if let Ok(data) = get_json::<PermissionResponse>(
                &format!("/v1/sessions/{permission_id}/permission"),
                &permission_token,
            )
            .await
            {
                if let Some(value) = data.preset {
                    preset.set(value);
                }
                if let Some(value) = data.access {
                    access.set(value);
                }
            }
        });
        spawn_local(async move {
            match get_json::<SessionResponse>(
                &format!("/v1/sessions/{id_for_load}"),
                &value_for_load,
            )
            .await
            {
                Ok(data) => {
                    nodes.set(build_chat_nodes(&data.messages));
                    usage.set(data.usage);
                    status.set(id_for_load.clone());
                }
                Err(error) => status.set(format!("error: {error}")),
            }
        });
        // Restore the persisted follow-up queue for this session; local turns
        // queued before the read completes are kept after it.
        let queue_id = id.clone();
        let queue_token = value.clone();
        spawn_local(async move {
            let restored: Vec<QueuedTurn> = get_json::<SessionQueueResponse>(
                &format!("/v1/sessions/{queue_id}/queue"),
                &queue_token,
            )
            .await
            .ok()
            .map(|data| {
                data.turns
                    .iter()
                    .enumerate()
                    .filter_map(|(index, value)| queued_turn_from_value(value, index as u32 + 1))
                    .collect()
            })
            .unwrap_or_default();
            // A slower GET for the previous session must not write its queue
            // into the newly selected one.
            if current.get_untracked().as_deref() != Some(queue_id.as_str()) {
                return;
            }
            let had_restored = !restored.is_empty();
            queue.update(|list| {
                let mut merged = restored;
                merged.append(list);
                for (index, item) in merged.iter_mut().enumerate() {
                    item.id = index as u32 + 1;
                }
                *list = merged;
            });
            queue_next_id.set(queue.get_untracked().len() as u32 + 1);
            queue_synced.set(true);
            if had_restored {
                // An idle server starts the restored turn even without a
                // local send; a busy one ignores the request.
                let _ = post_json::<Value>(
                    &format!("/v1/sessions/{queue_id}/queue/drain"),
                    &queue_token,
                    &serde_json::json!({}),
                )
                .await;
            }
        });
        connect_events(
            id,
            value,
            nodes,
            streaming,
            busy,
            status,
            approval,
            question,
            usage,
            queue_version,
        );
        broadcast_host_state();
    };

    let new_session = move || {
        let value = token.get_untracked();
        let status = status;
        spawn_local(async move {
            match post_json::<NewSessionResponse>("/v1/sessions", &value, &serde_json::json!({}))
                .await
            {
                Ok(data) => {
                    let id = data.session.id.clone();
                    status.set(format!("session {id}"));
                    // Select the new session immediately: `send` refuses to run
                    // without an active session, and the sidebar entry only
                    // appears after a refresh.
                    nodes.set(Vec::new());
                    streaming.set(false);
                    prompt.set(String::new());
                    attachments.set(Vec::new());
                    attachment_note.set(String::new());
                    queue_synced.set(false);
                    queue.set(Vec::new());
                    queue_synced.set(true);
                    approval.set(None);
                    usage.set(UsageView::default());
                    current.set(Some(id.clone()));
                    broadcast_host_state();
                    save_permission();
                    connect_events(
                        id,
                        value.clone(),
                        nodes,
                        streaming,
                        busy,
                        status,
                        approval,
                        question,
                        usage,
                        queue_version,
                    );
                    refresh_sessions();
                }
                Err(error) => status.set(format!("error: {error}")),
            }
        });
    };

    let rename_session = move |id: String, current: String| {
        let Some(title) = web_sys::window()
            .and_then(|window| {
                window
                    .prompt_with_message_and_default("Rename session", &current)
                    .ok()
                    .flatten()
            })
        else {
            return;
        };
        let title = title.trim().to_owned();
        if title.is_empty() {
            return;
        }
        let token_value = token.get_untracked();
        let status = status;
        spawn_local(async move {
            match patch_json::<Value>(
                &format!("/v1/sessions/{id}"),
                &token_value,
                &serde_json::json!({ "title": title }),
            )
            .await
            {
                Ok(_) => {
                    sessions.update(|list| {
                        if let Some(session) = list.iter_mut().find(|session| session.id == id) {
                            session.title = Some(title.clone());
                        }
                    });
                    status.set(format!("renamed: {title}"));
                }
                Err(error) => status.set(format!("rename error: {error}")),
            }
        });
    };

    let delete_session = move |id: String| {
        let Some(window) = web_sys::window() else {
            return;
        };
        if !window
            .confirm_with_message("Delete this session and its journal?")
            .unwrap_or(false)
        {
            return;
        }
        let token_value = token.get_untracked();
        spawn_local(async move {
            match delete_request(&format!("/v1/sessions/{id}"), &token_value).await {
                Ok(()) => {
                    clear_draft(&id);
                    if current.get_untracked().as_deref() == Some(id.as_str()) {
                        close_events();
                        current.set(None);
                        nodes.set(Vec::new());
                        queue.set(Vec::new());
                        usage.set(UsageView::default());
                    }
                    status.set("session deleted".into());
                    sessions.update(|list| list.retain(|session| session.id != id));
                }
                Err(error) => status.set(format!("delete error: {error}")),
            }
        });
    };

    let send = move || {
        let Some(session) = current.get_untracked() else {
            status.set("no session".into());
            return;
        };
        let value = prompt.get_untracked();
        let attachment_values = attachments.get_untracked();
        if value.trim().is_empty() && attachment_values.is_empty() {
            return;
        }
        let token_value = token.get_untracked();
        let preset_value = preset.get_untracked();
        let access_value = access.get_untracked();
        prompt.set(String::new());
        clear_draft(&session);
        attachments.set(Vec::new());
        attachment_note.set(String::new());
        // A running turn owns the session (the server answers 409 otherwise), so
        // the next message waits in the local queue and drains on `done`.
        if busy.get_untracked() {
            let id = queue_next_id.get_untracked();
            queue_next_id.set(id + 1);
            queue.update(|list| {
                list.push(QueuedTurn {
                    id,
                    text: value,
                    preset: preset_value,
                    access: access_value,
                    attachments: attachment_values,
                });
            });
            return;
        }
        dispatch_turn(
            session,
            token_value,
            preset_value,
            access_value,
            value,
            attachment_values,
            nodes,
            busy,
            streaming,
            status,
        );
    };

    // Persist the follow-up queue next to the session journal, so a reload or a
    // server restart does not lose it. The shell owns the list and PUTs it whole.
    Effect::new(move |_| {
        let items = queue.get();
        let synced = queue_synced.get();
        let Some(session) = current.get() else {
            return;
        };
        if !synced {
            return;
        }
        let token_value = token.get_untracked();
        spawn_local(async move {
            let turns: Vec<Value> = items.iter().map(queued_turn_value).collect();
            let _ = put_json::<Value>(
                &format!("/v1/sessions/{session}/queue"),
                &token_value,
                &serde_json::json!({ "turns": turns }),
            )
            .await;
        });
    });

    // Server-driven queue: a `queue` SSE event means the server consumed an
    // entry, so re-read the persisted list instead of guessing.
    Effect::new(move |_| {
        let version = queue_version.get();
        let Some(session) = current.get() else {
            return;
        };
        if version == 0 || !queue_synced.get_untracked() {
            return;
        }
        let token_value = token.get_untracked();
        spawn_local(async move {
            if let Ok(data) = get_json::<SessionQueueResponse>(
                &format!("/v1/sessions/{session}/queue"),
                &token_value,
            )
            .await
            {
                if current.get_untracked().as_deref() != Some(session.as_str()) {
                    return;
                }
                let restored: Vec<QueuedTurn> = data
                    .turns
                    .iter()
                    .enumerate()
                    .filter_map(|(index, value)| queued_turn_from_value(value, index as u32 + 1))
                    .collect();
                queue.set(restored);
                queue_next_id.set(queue.get_untracked().len() as u32 + 1);
            }
        });
    });

    // One window listener for the whole page: every mounted plugin iframe —
    // the eager registry frame and the per-region slot frames — reports here.
    {
        let on_message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            let data = event.data();
            if !data.is_object() || field_of(&data, "ns") != "dshr-client" {
                return;
            }
            let plugin = field_of(&data, "plugin");
            let frame = field_of(&data, "frame");
            let mode = field_of(&data, "mode");
            let source = event.source();
            match field_of(&data, "type").as_str() {
                "ready" => {
                    // Frames get their theme from the host page; pushing it on
                    // ready keeps a reloaded frame consistent with the shell.
                    let theme = theme.get_untracked();
                    post_to_token(&frame, "theme", &[("theme", theme.as_str())]);
                    // A reloaded document replaces its own anchors.
                    anchors.update(|map| {
                        map.remove(&frame);
                    });
                    // Large owner shares travel out of band, after ready.
                    if let Some(element) = frame_for_token(&frame)
                        && let Some(owner) = element.get_attribute("data-owner-props")
                        && !owner.is_empty()
                    {
                        post_to_token(&frame, "owner-props", &[("ownerProps", owner.as_str())]);
                    }
                    broadcast_host_state();
                }
                "slots" => {
                    // Only the eager registry frame defines the shell registry.
                    // Slot frames load the same bundle and re-register the same
                    // slots; letting them write here would duplicate frames.
                    if mode == "slot" {
                        return;
                    }
                    let registered = read_slots(&data, &plugin);
                    slots.update(|all| {
                        all.retain(|slot| slot.plugin != plugin);
                        all.extend(registered);
                        all.sort_by(|left, right| {
                            left.region
                                .cmp(&right.region)
                                .then(left.plugin.cmp(&right.plugin))
                                .then(left.order.cmp(&right.order))
                                .then(left.id.cmp(&right.id))
                        });
                    });
                }
                "anchor" => {
                    // A parent frame reported a `renderSlot` placeholder: the
                    // declared child slot mounts over this box (hoc nesting).
                    if let Some(anchor) = read_anchor(&data) {
                        anchors.update(|map| {
                            let list = map.entry(frame.clone()).or_default();
                            match list.iter_mut().find(|item| item.id == anchor.id) {
                                Some(existing) => *existing = anchor,
                                None => list.push(anchor),
                            }
                        });
                    }
                }
                "anchor-clear" => {
                    let id = field_of(&data, "anchor");
                    anchors.update(|map| {
                        if let Some(list) = map.get_mut(&frame) {
                            list.retain(|item| item.id != id);
                        }
                    });
                }
                "chain-unselected" => {
                    // The mounted candidate declined: advance the single owner
                    // renderer to the next registration (reference election).
                    let token_now = frame.clone();
                    chains.update(|map| {
                        for state in map.values_mut() {
                            if state.token != token_now || state.winner {
                                continue;
                            }
                            state.index += 1;
                            state.token = if state.index < state.candidates.len() {
                                slot_token(&state.candidates[state.index], &state.occurrence)
                            } else {
                                String::new()
                            };
                            break;
                        }
                    });
                }
                "resize" => {
                    let height = number_of(&data, "height");
                    apply_frame_height(&frame, height);
                    // A nested child frame reports its height back to the parent
                    // so the anchor placeholder reserves the space it occupies.
                    if let Some((parent, anchor)) = nested.get_untracked().get(&frame).cloned() {
                        let height = format!("{height}");
                        post_to_token(
                            &parent,
                            "anchor-size",
                            &[("anchor", anchor.as_str()), ("height", height.as_str())],
                        );
                    }
                    // The chain candidate rendered: it owns the slot.
                    let token_now = frame.clone();
                    chains.update(|map| {
                        for state in map.values_mut() {
                            if state.token == token_now && !state.winner {
                                state.winner = true;
                                break;
                            }
                        }
                    });
                }
                "error" => {
                    let message = field_of(&data, "message");
                    let message = if message.is_empty() {
                        "plugin error".to_owned()
                    } else {
                        message
                    };
                    // A crashed renderer must not leave an empty keyed cell: the
                    // resolver below falls back to the built-in view (C5.2).
                    renderer_errors.update(|map| {
                        map.insert(frame.clone(), message.clone());
                    });
                    // A panel-stage error belongs to the stage head; errors from
                    // a sidebar/settings/message frame surface in the status bar.
                    if frame.starts_with("slot:panel:") {
                        panel_error.set(message);
                    } else {
                        status.set(format!("{plugin}: {message}"));
                    }
                    // A broken chain candidate must not block the election.
                    let token_now = frame.clone();
                    chains.update(|map| {
                        for state in map.values_mut() {
                            if state.token != token_now || state.winner {
                                continue;
                            }
                            state.index += 1;
                            state.token = if state.index < state.candidates.len() {
                                slot_token(&state.candidates[state.index], &state.occurrence)
                            } else {
                                String::new()
                            };
                            break;
                        }
                    });
                }
                "config-form-read" => {
                    let id = field_of(&data, "id");
                    let entry = field_of(&data, "entry");
                    let value = token.get_untracked();
                    let source = source.clone();
                    spawn_local(async move {
                        let path = format!("/v1/config-forms/{entry}");
                        match get_json::<Value>(&path, &value).await {
                            Ok(snapshot) => {
                                post_config_snapshot(source, &id, Some(&snapshot.to_string()), "")
                            }
                            Err(error) => post_config_snapshot(source, &id, None, &error),
                        }
                    });
                }
                "config-form-mutate" => {
                    let id = field_of(&data, "id");
                    let entry = field_of(&data, "entry");
                    let value = token.get_untracked();
                    let source = source.clone();
                    let ops = js_sys::Reflect::get(&data, &"ops".into())
                        .unwrap_or(wasm_bindgen::JsValue::NULL);
                    let ops_json = js_sys::JSON::stringify(&ops)
                        .ok()
                        .and_then(|value| value.as_string())
                        .unwrap_or_else(|| "[]".to_owned());
                    let ops: Value = serde_json::from_str(&ops_json).unwrap_or_default();
                    // JSON numbers arrive as f64; the server field is u64, so a
                    // raw 0.0 would be rejected as a float.
                    let expected = js_sys::Reflect::get(&data, &"expected_revision".into())
                        .ok()
                        .and_then(|value| value.as_f64())
                        .filter(|revision| *revision >= 0.0 && revision.is_finite())
                        .map(|revision| revision as u64);
                    let body = serde_json::json!({
                        "ops": ops,
                        "expected_revision": expected,
                    });
                    spawn_local(async move {
                        let path = format!("/v1/config-forms/{entry}");
                        match post_json::<Value>(&path, &value, &body).await {
                            Ok(snapshot) => {
                                post_config_snapshot(source, &id, Some(&snapshot.to_string()), "")
                            }
                            Err(error) => post_config_snapshot(source, &id, None, &error),
                        }
                    });
                }
                "store" => {
                    // C3.2: slot-store persistence. A sandboxed frame has an
                    // opaque origin and therefore no storage of its own, so the
                    // shell keeps its snapshots in the page storage, namespaced
                    // by the plugin name from the message envelope.
                    let id = field_of(&data, "id");
                    let op = field_of(&data, "op");
                    let key = field_of(&data, "store_key");
                    let source = source.clone();
                    match op.as_str() {
                        "read" => {
                            let value = store_read(&plugin, &key);
                            post_store_result(source, &id, value.as_deref(), "");
                        }
                        "write" => {
                            let value = field_of(&data, "value");
                            let error = store_write(&plugin, &key, &value).err().unwrap_or("");
                            post_store_result(source, &id, None, error);
                        }
                        "remove" => {
                            store_remove(&plugin, &key);
                            post_store_result(source, &id, None, "");
                        }
                        _ => post_store_result(source, &id, None, "unsupported store op"),
                    }
                }
                "action" => {
                    let action = field_of(&data, "action");
                    let id = field_of(&data, "id");
                    let payload = js_sys::Reflect::get(&data, &"payload".into())
                        .unwrap_or(wasm_bindgen::JsValue::NULL);
                    match action.as_str() {
                        "close" => {
                            post_action_result(source, &id, true, "");
                            close_panel();
                        }
                        "compose" => {
                            let text = field_of(&payload, "text");
                            prompt.update(|value| {
                                if !value.is_empty() && !value.ends_with('\n') {
                                    value.push('\n');
                                }
                                value.push_str(&text);
                            });
                            post_action_result(source, &id, true, "");
                        }
                        "callback" => {
                            // Owner props carrying functions: the shell owns the
                            // implementation, the frame only had a marker.
                            let name = field_of(&payload, "name");
                            let first = js_sys::Reflect::get(&payload, &"args".into())
                                .ok()
                                .and_then(|args| {
                                    let list = js_sys::Array::from(&args);
                                    (list.length() > 0).then(|| list.get(0))
                                })
                                .and_then(|value| value.as_string())
                                .unwrap_or_default();
                            match name.as_str() {
                                "settings.section.close" => {
                                    settings_open.set(false);
                                    post_action_result(source, &id, true, "");
                                }
                                "openFile" => {
                                    open_file(first);
                                    post_action_result(source, &id, true, "");
                                }
                                "inspectCall" => {
                                    inspect_call(first);
                                    post_action_result(source, &id, true, "");
                                }
                                "forkAt" => {
                                    status.set(format!("fork point {first}"));
                                    post_action_result(source, &id, true, "");
                                }
                                "loadImage" => {
                                    post_action_result(source, &id, true, "");
                                }
                                other => post_action_result(
                                    source,
                                    &id,
                                    false,
                                    &format!("unsupported owner callback '{other}'"),
                                ),
                            }
                        }
                        "notify" => {
                            let message = field_of(&payload, "message");
                            status.set(if message.is_empty() {
                                "plugin notification".into()
                            } else {
                                message
                            });
                            post_action_result(source, &id, true, "");
                        }
                        "reload" => {
                            let token_value = token.get_untracked();
                            let name = plugin.clone();
                            let reply = source.clone();
                            let reloaded = plugin.clone();
                            spawn_local(async move {
                                let body = serde_json::json!({"name": name});
                                let result =
                                    post_json::<Value>("/v1/plugins/reload", &token_value, &body)
                                        .await;
                                match &result {
                                    Ok(_) => {
                                        post_action_result(reply, &id, true, "");
                                        bump_frame(&reloaded);
                                    }
                                    Err(error) => post_action_result(reply, &id, false, error),
                                }
                                refresh_plugin_views(
                                    token_value,
                                    live_plugins,
                                    clients,
                                    registry_frames,
                                    slots,
                                );
                            });
                        }
                        other => {
                            post_action_result(
                                source,
                                &id,
                                false,
                                &format!("unsupported action '{other}'"),
                            );
                        }
                    }
                }
                _ => {}
            }
        });
        if let Some(window) = web_sys::window() {
            let _ = window
                .add_event_listener_with_callback("message", on_message.as_ref().unchecked_ref());
        }
        PANEL_LISTENER.with(|slot| *slot.borrow_mut() = Some(on_message));
    }

    let reload_plugin = move |name: String| {
        let token_value = token.get_untracked();
        plugin_status.set(format!("reloading {name}…"));
        let reloaded = name.clone();
        spawn_local(async move {
            let body = serde_json::json!({"name": name});
            match post_json::<Value>("/v1/plugins/reload", &token_value, &body).await {
                Ok(value) => {
                    let failures = value["errors"].as_array().map_or(0, Vec::len);
                    plugin_status.set(if failures == 0 {
                        "reloaded".into()
                    } else {
                        format!("reload failed: {value}")
                    });
                    if failures == 0 {
                        bump_frame(&reloaded);
                    }
                }
                Err(error) => plugin_status.set(format!("reload error: {error}")),
            }
            refresh_plugin_views(token_value, live_plugins, clients, registry_frames, slots);
        });
    };

    let install_package = move |name: String| {
        let token_value = token.get_untracked();
        plugin_status.set(format!("installing {name}…"));
        spawn_local(async move {
            let body = serde_json::json!({"name": name});
            let request = with_auth(
                gloo_net::http::Request::post("/v1/plugins/install"),
                &token_value,
            )
            .header("Content-Type", "application/json")
                .body(body.to_string());
            let result = match request {
                Ok(request) => request.send().await,
                Err(error) => {
                    plugin_status.set(format!("install error: {error}"));
                    return;
                }
            };
            match result {
                Ok(response) if response.ok() => {
                    plugin_status.set(format!(
                        "installed {name} — it will appear once the config watcher reloads"
                    ));
                    refresh_plugin_views(
                        token_value,
                        live_plugins,
                        clients,
                        registry_frames,
                        slots,
                    );
                }
                Ok(response) => {
                    plugin_status.set(format!("install failed: HTTP {}", response.status()))
                }
                Err(error) => plugin_status.set(format!("install error: {error}")),
            }
        });
    };

    let show_info = move |name: String| {
        let token_value = token.get_untracked();
        plugin_status.set(format!("loading {name}…"));
        spawn_local(async move {
            let encoded = js_sys::encode_uri_component(&name);
            let url = format!("/v1/plugins/info?name={encoded}");
            match get_json::<PluginInfoView>(&url, &token_value).await {
                Ok(info) => {
                    plugin_status.set(format!("{}@{} — {}", info.name, info.version, info.description));
                    plugin_info.set(Some(info));
                }
                Err(error) => plugin_status.set(format!("info error: {error}")),
            }
        });
    };

    let check_updates = move || {
        let token_value = token.get_untracked();
        let status = plugin_status;
        plugin_updates.set(BTreeMap::new());
        checking_updates.set(true);
        spawn_local(async move {
            // The server resolves the newest version that still satisfies each
            // wrapper range, so `^1.0.0` is never offered a 2.0.0 update.
            match get_json::<PluginUpdatesResponse>("/v1/plugins/updates", &token_value).await {
                Ok(response) => {
                    let checked = response.plugins.len();
                    let found = response
                        .plugins
                        .into_iter()
                        .map(|entry| {
                            (
                                entry.name,
                                PluginUpdate {
                                    latest: entry.latest,
                                    error: entry.error,
                                },
                            )
                        })
                        .collect();
                    plugin_updates.set(found);
                    status.set(format!("checked {checked} plugin update(s)"));
                }
                Err(error) => status.set(format!("update check error: {error}")),
            }
            checking_updates.set(false);
        });
    };

    let update_plugin = move |name: String| {
        let token_value = token.get_untracked();
        plugin_status.set(format!("updating {name}…"));
        spawn_local(async move {
            let body = serde_json::json!({"name": name.clone()});
            match post_json::<Value>("/v1/plugins/update", &token_value, &body).await {
                Ok(value) => {
                    let ok = value["ok"].as_bool().unwrap_or(false);
                    let version = value["version"].as_str().unwrap_or_default().to_owned();
                    if ok {
                        plugin_status.set(if version.is_empty() {
                            format!("updated {name}")
                        } else {
                            format!("updated {name} to v{version}")
                        });
                    } else {
                        plugin_status.set(format!(
                            "update failed: {}",
                            value["output"].as_str().unwrap_or_default()
                        ));
                    }
                    plugin_updates.update(|map| {
                        map.remove(&name);
                    });
                    refresh_plugin_views(
                        token_value.clone(),
                        live_plugins,
                        clients,
                        registry_frames,
                        slots,
                    );
                    if let Ok(installed) =
                        get_json::<InstalledResponse>("/v1/plugins/installed", &token_value).await
                    {
                        installed_plugins.set(installed.plugins);
                    }
                }
                Err(error) => plugin_status.set(format!("update error: {error}")),
            }
        });
    };

    let write_review = move |name: String| {
        let rating = js_sys::eval("window.prompt('Rating 1-5', '5')")
            .ok()
            .and_then(|value| value.as_string())
            .and_then(|value| value.trim().parse::<u8>().ok());
        let Some(rating) = rating.filter(|rating| (1..=5).contains(rating)) else {
            return;
        };
        let text = js_sys::eval("window.prompt('Review (optional)', '')")
            .ok()
            .and_then(|value| value.as_string())
            .unwrap_or_default();
        let token_value = token.get_untracked();
        spawn_local(async move {
            let body = serde_json::json!({"name": name, "rating": rating, "text": text});
            if let Ok(request) = with_auth(
                gloo_net::http::Request::post("/v1/plugins/review"),
                &token_value,
            )
            .header("Content-Type", "application/json")
                .body(body.to_string())
            {
                let _ = request.send().await;
                plugin_status.set("review saved".into());
            }
        });
    };

    let plugin_action = move |path: &'static str, body: serde_json::Value| {
        let token_value = token.get_untracked();
        plugin_status.set("working…".into());
        spawn_local(async move {
            let request = with_auth(gloo_net::http::Request::post(path), &token_value)
                .header("Content-Type", "application/json")
                .body(body.to_string());
            match request {
                Ok(request) => match request.send().await {
                    Ok(response) if response.ok() => {
                        plugin_status.set("done".into());
                        refresh_plugin_views(
                            token_value.clone(),
                            live_plugins,
                            clients,
                            registry_frames,
                            slots,
                        );
                    }
                    Ok(response) => {
                        plugin_status.set(format!("failed: HTTP {}", response.status()));
                    }
                    Err(error) => plugin_status.set(format!("failed: {error}")),
                },
                Err(error) => plugin_status.set(format!("failed: {error}")),
            }
        });
    };

    let search_plugins = move || {
        let query = plugin_query.get_untracked();
        if query.trim().is_empty() {
            return;
        }
        let token_value = token.get_untracked();
        plugin_status.set("searching…".into());
        spawn_local(async move {
            let url = format!(
                "/v1/plugins/search?q={}",
                js_sys::encode_uri_component(&query)
            );
            match get_json::<PackagesResponse>(&url, &token_value).await {
                Ok(data) => {
                    let count = data.packages.len();
                    plugin_hits.set(data.packages);
                    plugin_status.set(format!("{count} package(s)"));
                }
                Err(error) => plugin_status.set(format!("error: {error}")),
            }
        });
    };

    let install_cb = Callback::new(move |name: String| install_package(name));
    let info_cb = Callback::new(move |name: String| show_info(name));
    let review_cb = Callback::new(move |name: String| write_review(name));
    let shown_packages = Memo::new(move |_| {
        if plugin_query.get().trim().is_empty() {
            featured.get()
        } else {
            plugin_hits.get()
        }
    });

    let run_palette = move |id: String| {
        palette_open.set(false);
        match id.as_str() {
            "new" => new_session(),
            "settings" => {
                settings_open.set(true);
                settings_tab.set("connection".into());
                load_search();
                load_account();
                load_ui_config();
                load_desktop_update();
            }
            "plugins" => plugins_open.set(true),
            "theme" => {
                let next = if theme.get_untracked() == "dark" {
                    "light"
                } else {
                    "dark"
                };
                theme.set(next.to_owned());
                apply_theme(next.to_owned());
                broadcast_host_state();
            }
            "sidebar" => toggle_sidebar(),
            "export" => {
                if let Some(id) = current.get_untracked()
                    && let Some(window) = web_sys::window()
                {
                    let url = format!(
                        "/v1/sessions/{id}/export?token={}",
                        token.get_untracked()
                    );
                    let _ = window.open_with_url(&url);
                }
            }
            other if other.starts_with("session:") => {
                open_session(other["session:".len()..].to_owned());
            }
            _ => {}
        }
    };

    let cancel = move || {
        let Some(session) = current.get_untracked() else {
            return;
        };
        let value = token.get_untracked();
        spawn_local(async move {
            let _ = post_json::<Value>(
                &format!("/v1/sessions/{session}/cancel"),
                &value,
                &serde_json::json!({}),
            )
            .await;
        });
    };

    let answer_question = move |value_for_answer: String| {
        let Some(info) = question.get_untracked() else {
            return;
        };
        let Some(session) = current.get_untracked() else {
            return;
        };
        let token_value = token.get_untracked();
        question.set(None);
        answer.set(String::new());
        spawn_local(async move {
            let _ = post_json::<Value>(
                &format!("/v1/sessions/{session}/questions/{}", info.id),
                &token_value,
                &serde_json::json!({"answer": value_for_answer}),
            )
            .await;
        });
    };

    let resolve = move |approved: bool| {
        let Some(info) = approval.get_untracked() else {
            return;
        };
        let Some(session) = current.get_untracked() else {
            return;
        };
        let value = token.get_untracked();
        approval.set(None);
        spawn_local(async move {
            let _ = post_json::<Value>(
                &format!("/v1/sessions/{session}/approvals/{}", info.id),
                &value,
                &serde_json::json!({"approved": approved}),
            )
            .await;
        });
    };

    // Chat rows are keyed by (session, node key) and read their content from the
    // node signal: streaming must not remount a row, because that would reload
    // the slot frames mounted under it.
    let node_rows = move || {
        let session = current.get().unwrap_or_default();
        let list = nodes.get();
        let mut rows = Vec::with_capacity(list.len());
        for (index, node) in list.iter().enumerate() {
            let tail = list
                .get(index + 1)
                .map(|next| next.turn != node.turn)
                .unwrap_or(true);
            rows.push((
                session.clone(),
                index,
                node.key.clone(),
                node.turn,
                node.seq,
                node.message_id.clone(),
                tail,
            ));
        }
        rows
    };

    view! {
        {move || custom_frame.then(|| view! {
            <div class="titlebar" data-tauri-drag-region="true">
                <strong>"dshr"</strong>
                <div class="spacer" data-tauri-drag-region="true"></div>
                <button on:click=move |_| { let _ = js_sys::eval("window.__TAURI__.window.getCurrentWindow().minimize()"); }>"–"</button>
                <button on:click=move |_| { let _ = js_sys::eval("window.__TAURI__.window.getCurrentWindow().toggleMaximize()"); }>"□"</button>
                <button on:click=move |_| { let _ = js_sys::eval("window.__TAURI__.window.getCurrentWindow().close()"); }>"×"</button>
            </div>
        })}
        <div
            class="app-shell"
            class:sidebar-collapsed=move || sidebar_collapsed.get()
            class:sidebar-open=move || sidebar_mobile_open.get()
            style=move || format!("--dshr-sidebar-width: {}px", sidebar_width.get())
            on:pointermove=move |event: web_sys::PointerEvent| {
                if !resizing_sidebar.get_untracked() {
                    return;
                }
                let delta = event.client_x() - resize_start_x.get_untracked();
                sidebar_width.set((resize_start_width.get_untracked() + delta).clamp(264, 420));
            }
            on:pointerup=move |_event: web_sys::PointerEvent| {
                if !resizing_sidebar.get_untracked() {
                    return;
                }
                resizing_sidebar.set(false);
                if let Some(storage) =
                    web_sys::window().and_then(|window| window.local_storage().ok().flatten())
                {
                    let _ = storage.set_item("dshr-sidebar-width", &sidebar_width.get_untracked().to_string());
                }
            }
        >
            <aside class="app-sidebar">
                <header class="sidebar-head">
                    <SlotRegion region="shell.leading" />
                    <button
                        class="sidebar-toggle"
                        title="Toggle sidebar"
                        on:click=move |_| toggle_sidebar()
                    ><Icon name="chevron-left" /></button>
                    <strong class="brand">"dshr"</strong>
                    <span class="spacer"></span>
                    <button on:click=move |_| {
                        settings_open.set(true);
                        settings_tab.set("connection".into());
                        load_search();
                        load_account();
                        load_ui_config();
                        load_desktop_update();
                    }><Icon name="settings" /><span>"Settings"</span></button>
                    <button on:click=move |_| {
                        let next = if theme.get_untracked() == "dark" { "light" } else { "dark" };
                        theme.set(next.to_owned());
                        apply_theme(next.to_owned());
                        broadcast_host_state();
                    }><Icon name="moon" /><span>"Theme"</span></button>
                </header>
                <button
                    class="sidebar-new"
                    on:click=move |_| new_session()
                ><Icon name="plus" /><span>"New session"</span></button>
                <label class="sidebar-search">
                    <Icon name="search" />
                    <input
                        type="search"
                        placeholder="Search sessions"
                        aria-label="Search sessions"
                        prop:value=move || session_query.get()
                        on:input=move |event| session_query.set(event_target_value(&event))
                    />
                    {move || (!session_query.get().is_empty()).then(|| view! {
                        <button
                            type="button"
                            class="sidebar-search-clear"
                            title="Clear search"
                            on:click=move |_| session_query.set(String::new())
                        ><Icon name="x" /></button>
                    })}
                </label>
                <div id="sessions" class="sidebar-sessions">
                <SlotRegion region="sidebar.top" />
                {move || {
                    (visible_sessions.get().is_empty() && !sessions.get().is_empty()).then(|| view! {
                        <p class="sidebar-empty">"No matching sessions"</p>
                    })
                }}
                <For
                    each=move || {
                        let mut groups = Vec::new();
                        let mut previous = String::new();
                        for session in visible_sessions.get() {
                            let day = session_day(&session.created_at);
                            let header = (day != previous).then(|| day.clone());
                            previous = day;
                            groups.push((header, session));
                        }
                        groups
                    }
                    // The title is part of the key: renaming a session must
                    // re-render the row (For reuses children by key).
                    key=|(_, session)| (session.id.clone(), session.title.clone())
                    children=move |(header, session)| {
                        let id = session.id.clone();
                        let occurrence = session.id.clone();
                        let title = session
                            .title
                            .clone()
                            .filter(|title| !title.trim().is_empty())
                            .unwrap_or_else(|| session.id[..session.id.len().min(8)].to_owned());
                        let meta = format!("{} · {} turns", session.model, session.turns);
                        let rename_id = id.clone();
                        let rename_title = title.clone();
                        let delete_id = id.clone();
                        let active = current.get().as_deref() == Some(session.id.as_str());
                        let context = serde_json::json!({ "session": session.id }).to_string();
                        view! {
                            {header.map(|day| view! { <div class="session-group">{day}</div> })}
                            <div class="session-row">
                                <button
                                    class="session"
                                    class:active=active
                                    on:click=move |_| open_session(id.clone())
                                >
                                    <span class="session-title">{title}</span>
                                    <span class="session-meta">{meta}</span>
                                </button>
                                <button
                                    class="session-rename"
                                    title="Rename session"
                                    on:click=move |_| rename_session(rename_id.clone(), rename_title.clone())
                                ><Icon name="edit" /></button>
                                <button
                                    class="session-delete"
                                    title="Delete session"
                                    on:click=move |_| delete_session(delete_id.clone())
                                ><Icon name="trash" /></button>
                                {move || {
                                    let owner = if wide_layout.get() {
                                        "{\"wide\":true}"
                                    } else {
                                        "{\"wide\":false}"
                                    };
                                    view! {
                                        <SlotRegion
                                            region="sidebar.session.action"
                                            occurrence=occurrence.clone()
                                            context=context.clone()
                                            owner_props=owner.to_string()
                                        />
                                    }
                                }}
                            </div>
                        }
                    }
                />
                </div>
                <SlotRegion region="sidebar.footer" />
                <div class="sidebar-actions">
                    <button on:click=move |_| plugins_open.set(true)><Icon name="plugins" /><span>"Plugins"</span></button>
                    {move || current.get().map(|id| {
                        let href = format!(
                            "/v1/sessions/{id}/export?token={}",
                            token.get()
                        );
                        view! {
                            <a
                                class="sidebar-export"
                                href=href
                                download=format!("{id}.md")
                                title="Export this session as Markdown"
                            ><Icon name="download" /><span>"Export"</span></a>
                        }
                    })}
                </div>
                <div class="sidebar-status">
                    <span id="status">{move || status.get()}</span>
                    <span id="version">{move || version.get()}</span>
                </div>
                <div
                    class="sidebar-resize"
                    title="Resize sidebar"
                    on:pointerdown=move |event: web_sys::PointerEvent| {
                        event.prevent_default();
                        resize_start_x.set(event.client_x());
                        resize_start_width.set(sidebar_width.get_untracked());
                        resizing_sidebar.set(true);
                    }
                ></div>
            </aside>
            <button
                class="sidebar-drawer-toggle"
                title="Open sidebar"
                on:click=move |_| sidebar_mobile_open.update(|open| *open = !*open)
            ><Icon name="menu" /></button>
            <main class="app-main">
                <section id="chat" class="conversation">
                    <div class="conversation-head">
                        <div class="conversation-heading">
                            <div class="conversation-title">{move || {
                                let session_id = current.get();
                                sessions
                                    .get()
                                    .into_iter()
                                    .find(|summary| Some(&summary.id) == session_id.as_ref())
                                    .and_then(|summary| summary.title)
                                    .filter(|title| !title.trim().is_empty())
                                    .unwrap_or_else(|| "New session".to_owned())
                            }}</div>
                            <div class="conversation-meta">{move || {
                                let session_id = current.get();
                                sessions
                                    .get()
                                    .into_iter()
                                    .find(|summary| Some(&summary.id) == session_id.as_ref())
                                    .map(|summary| {
                                        let tokens = usage.get().total_tokens();
                                        if tokens == 0 {
                                            format!("{} · {} turns", summary.model, summary.turns)
                                        } else {
                                            format!(
                                                "{} · {} turns · {} tokens",
                                                summary.model,
                                                summary.turns,
                                                format_tokens(tokens),
                                            )
                                        }
                                    })
                                    .unwrap_or_else(|| "Select or create a session".to_owned())
                            }}</div>
                        </div>
                        <SlotRegion region="conversation.header" />
                    </div>
                    <div
                        id="messages"
                        on:scroll=move |event: web_sys::Event| {
                            if let Some(target) = event
                                .current_target()
                                .and_then(|target| target.dyn_into::<web_sys::Element>().ok())
                            {
                                let distance = target.scroll_height()
                                    - target.scroll_top()
                                    - target.client_height();
                                at_bottom.set(distance < 120);
                            }
                        }
                    >
                    {move || current.get().is_none().then(|| view! {
                        <div class="empty-hero">
                            <h2>"What can I help you with?"</h2>
                            <p>"Ask anything, or start a new session from the sidebar."</p>
                        </div>
                    })}
                    <SlotRegion
                        region="chat.flow"
                        occurrence="flow".to_string()
                        context="{}".to_string()
                    />
                    <For
                        each=node_rows
                        key=|row| (row.0.clone(), row.2.clone())
                        children=move |row| {
                            let (_, index, _, turn, seq, message_id, tail) = row;
                            view! {
                                <ChatNodeRow index=index />
                                {tail.then(|| view! {
                                    <ChatTurnTail turn=turn seq=seq message_id=message_id />
                                })}
                            }
                        }
                    />
                </div>
                {move || {
                    let items = queue.get();
                    if items.is_empty() {
                        return None;
                    }
                    let count = items.len();
                    Some(view! {
                        <section class="queue-dock" data-testid="queue-dock" aria-label="Queued messages">
                            <div class="queue-dock-head">
                                <Icon name="queue" />
                                <span class="queue-dock-title">{format!("Queued ({count})")}</span>
                                <span class="queue-dock-note">"Sent when the current turn finishes"</span>
                                <button
                                    type="button"
                                    class="queue-dock-clear"
                                    on:click=move |_| queue.set(Vec::new())
                                >"Clear"</button>
                            </div>
                            <ul class="queue-dock-list">
                                {items.into_iter().enumerate().map(|(position, item)| {
                                    let id = item.id;
                                    let last = count.saturating_sub(1);
                                    let images = item
                                        .attachments
                                        .iter()
                                        .filter(|attachment| attachment.media_type.starts_with("image/"))
                                        .count();
                                    let files = item.attachments.len() - images;
                                    let preview = if item.text.trim().is_empty() {
                                        if images > 0 {
                                            "Image attachment".to_owned()
                                        } else {
                                            "File attachment".to_owned()
                                        }
                                    } else {
                                        item.text.clone()
                                    };
                                    let mode = preset_label(&item.preset);
                                    view! {
                                        <li class="queue-dock-item" data-queue-id=id.to_string()>
                                            <span class="queue-dock-mode">{mode}</span>
                                            <span class="queue-dock-text">{preview}</span>
                                            {(images > 0).then(|| view! {
                                                <span class="queue-dock-files">{format!("{images} img")}</span>
                                            })}
                                            {(files > 0).then(|| view! {
                                                <span class="queue-dock-files">{format!("{files} file")}</span>
                                            })}
                                            <button
                                                type="button"
                                                class="queue-dock-move"
                                                title="Move up"
                                                disabled=position == 0
                                                on:click=move |_| {
                                                    queue.update(|list| {
                                                        if position > 0 {
                                                            list.swap(position, position - 1);
                                                        }
                                                    });
                                                }
                                            ><Icon name="chevron-up" /></button>
                                            <button
                                                type="button"
                                                class="queue-dock-move"
                                                title="Move down"
                                                disabled=position == last
                                                on:click=move |_| {
                                                    queue.update(|list| {
                                                        if position < list.len().saturating_sub(1) {
                                                            list.swap(position, position + 1);
                                                        }
                                                    });
                                                }
                                            ><Icon name="chevron-down" /></button>
                                            <button
                                                type="button"
                                                class="queue-dock-edit"
                                                title="Edit queued message"
                                                on:click=move |_| {
                                                    let mut taken = None;
                                                    queue.update(|list| {
                                                        if let Some(position) = list
                                                            .iter()
                                                            .position(|entry| entry.id == id)
                                                        {
                                                            taken = Some(list.remove(position));
                                                        }
                                                    });
                                                    if let Some(entry) = taken {
                                                        if let Some(session) = current.get_untracked() {
                                                            save_draft(&session, &entry.text);
                                                        }
                                                        prompt.set(entry.text);
                                                        preset.set(entry.preset);
                                                        access.set(entry.access);
                                                        attachments.set(entry.attachments);
                                                        attachment_note.set(String::new());
                                                    }
                                                }
                                            ><Icon name="edit" /></button>
                                            <button
                                                type="button"
                                                class="queue-dock-remove"
                                                title="Remove queued message"
                                                on:click=move |_| {
                                                    queue.update(|list| list.retain(|entry| entry.id != id));
                                                }
                                            ><Icon name="x" /></button>
                                        </li>
                                    }
                                }).collect_view()}
                            </ul>
                        </section>
                    })
                }}
                {move || {
                    let todos = current_todos(&nodes.get());
                    if todos.is_empty() {
                        return None;
                    }
                    let done = todos.iter().filter(|item| item.status == "completed").count();
                    let active = todos.iter().filter(|item| item.status == "in_progress").count();
                    let pending = todos.len() - done - active;
                    let progress = [
                        (done > 0).then(|| format!("{done} done")),
                        (active > 0).then(|| format!("{active} active")),
                        (pending > 0).then(|| format!("{pending} pending")),
                    ]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" · ");
                    let collapsed = todo_collapsed.get();
                    Some(view! {
                        <section class="todo-dock" data-testid="todo-panel" aria-label="Plan">
                            <button
                                type="button"
                                class="todo-dock-head"
                                aria-expanded=(!collapsed).to_string()
                                on:click=move |_| todo_collapsed.update(|value| *value = !*value)
                            >
                                <Icon name="checklist" />
                                <span class="todo-dock-title">"Plan"</span>
                                <span class="todo-dock-progress">{progress}</span>
                                <span class="todo-dock-chevron"><Icon name="chevron-down" /></span>
                            </button>
                            {(!collapsed).then(|| view! {
                                <ul class="todo-dock-list">
                                    {todos.into_iter().map(|item| {
                                        let status = item.status.clone();
                                        let label = match status.as_str() {
                                            "completed" => "done",
                                            "in_progress" => "in progress",
                                            _ => "pending",
                                        };
                                        view! {
                                            <li class="todo-dock-item" data-status=status>
                                                <span class="todo-dock-dot" title=label></span>
                                                <span class="todo-dock-content">{item.content}</span>
                                            </li>
                                        }
                                    }).collect_view()}
                                </ul>
                            })}
                        </section>
                    })
                }}
                <form
                    on:submit=move |event| {
                        event.prevent_default();
                        send();
                    }
                    on:dragover=move |event: web_sys::DragEvent| {
                        event.prevent_default();
                    }
                    on:drop=move |event: web_sys::DragEvent| {
                        event.prevent_default();
                        if let Some(files) = event.data_transfer().and_then(|data| data.files()) {
                            read_attachment_files(files, attachments, attachment_next_id, attachment_note);
                        }
                    }
                >
                    {move || (!attachment_note.get().is_empty()).then(|| view! {
                        <p class="attachment-note" role="status">{move || attachment_note.get()}</p>
                    })}
                    {move || show_preset_menu().then(|| view! {
                        <div class="preset-menu" role="listbox" aria-label="Mode">
                            <div class="preset-menu-head">
                                <span>"Mode"</span>
                                <span class="preset-menu-hint">"type / to switch"</span>
                            </div>
                            <For
                                each=move || visible_presets.get()
                                key=|option| option.key
                                children=move |option| {
                                    let option_key = option.key;
                                    let active = move || preset.get() == option_key;
                                    let selected = move || {
                                        visible_presets
                                            .get()
                                            .get(preset_index.get())
                                            .is_some_and(|entry| entry.key == option_key)
                                    };
                                    view! {
                                        <button
                                            type="button"
                                            class="preset-option"
                                            class:active=active
                                            class:selected=selected
                                            role="option"
                                            aria-selected=move || active().to_string()
                                            on:click=move |_| {
                                                preset.set(option_key.to_owned());
                                                save_permission();
                                                preset_menu_open.set(false);
                                                if prompt.get_untracked().starts_with('/') {
                                                    prompt.set(String::new());
                                                }
                                                preset_index.set(0);
                                            }
                                        >
                                            <span class="preset-option-icon"><Icon name=preset_icon(option_key) /></span>
                                            <span class="preset-option-copy">
                                                <span class="preset-option-title">
                                                    <strong>{option.label}</strong>
                                                    <span class="preset-role">{option.role}</span>
                                                </span>
                                                <span class="preset-desc">{option.description}</span>
                                            </span>
                                            {move || active().then(|| view! { <Icon name="check" /> })}
                                        </button>
                                    }
                                }
                            />
                            {move || visible_presets.get().is_empty().then(|| view! {
                                <p class="preset-empty">"No matching mode"</p>
                            })}
                        </div>
                    })}
                    {move || access_menu_open.get().then(|| view! {
                        <div class="access-menu" role="listbox" aria-label="Access level">
                            <div class="preset-menu-head">
                                <span>"Access level"</span>
                                <span class="preset-menu-hint">
                                    {move || format!("server: {}", access_label(&server_access.get()))}
                                </span>
                            </div>
                            {ACCESS_OPTIONS.into_iter().map(|option| {
                                let option_key = option.key;
                                let available = access_available(&server_access.get(), option_key);
                                let active = move || access.get() == option_key;
                                view! {
                                    <button
                                        type="button"
                                        class="access-option"
                                        class:active=active
                                        class:disabled=!available
                                        disabled=!available
                                        role="option"
                                        aria-selected=move || active().to_string()
                                        title=if !available {
                                            "Not available with this server permission mode"
                                        } else if option.experimental {
                                            "Experimental: a reviewer decides approvals automatically"
                                        } else {
                                            option.description
                                        }
                                        on:click=move |_| {
                                            if !available {
                                                return;
                                            }
                                            if option_key == "danger_full" {
                                                full_access_ack.set(false);
                                                full_access_confirm.set(true);
                                                access_menu_open.set(false);
                                                return;
                                            }
                                            access.set(option_key.to_owned());
                                            store_access(option_key);
                                            save_permission();
                                            access_menu_open.set(false);
                                        }
                                    >
                                        <span class="preset-option-icon">
                                            <Icon name=match option_key {
                                                "read_only" => "shield",
                                                "workspace_write" => "code",
                                                "danger_full" => "network",
                                                _ => "help",
                                            } />
                                        </span>
                                        <span class="preset-option-copy">
                                            <span class="preset-option-title">
                                                <strong>{option.label}</strong>
                                                {option.experimental.then(|| view! { <span class="exp-badge">"EXP"</span> })}
                                            </span>
                                            <span class="preset-desc">{option.description}</span>
                                        </span>
                                        {move || active().then(|| view! { <Icon name="check" /> })}
                                    </button>
                                }
                            }).collect_view()}
                            <p class="access-note">
                                "Plan, Question and Orchestration run read-only; this level applies to Coding and delegated workers."
                            </p>
                        </div>
                    })}
                    {move || (!attachments.get().is_empty()).then(|| view! {
                        <div class="attachment-strip">
                            <For
                                each=move || attachments.get()
                                key=|attachment| attachment.id
                                children=move |attachment| {
                                    let id = attachment.id;
                                    let name = attachment.name.clone();
                                    let is_image = attachment.media_type.starts_with("image/")
                                        && !attachment.preview.is_empty();
                                    let kind = attachment_kind(&attachment.media_type, &name);
                                    let media = attachment.media_type.clone();
                                    view! {
                                        <div class="attachment-thumb" class:file=!is_image title=name.clone() data-media=media>
                                            {is_image.then(|| view! {
                                                <img src=attachment.preview alt=name.clone() />
                                            })}
                                            {(!is_image).then(|| view! {
                                                <span class="attachment-file-icon"><Icon name="paperclip" /></span>
                                                <span class="attachment-file-copy">
                                                    <span class="attachment-file-name">{name.clone()}</span>
                                                    <span class="attachment-file-kind">{kind}</span>
                                                </span>
                                            })}
                                            <button
                                                type="button"
                                                title="Remove attachment"
                                                on:click=move |_| attachments.update(|list| list.retain(|item| item.id != id))
                                            ><Icon name="x" /></button>
                                        </div>
                                    }
                                }
                            />
                        </div>
                    })}
                    <textarea
                        rows="3"
                        placeholder="Ask dshr… (type / for modes)"
                        prop:value=move || prompt.get()
                        on:input=move |event| {
                            let value = event_target_value(&event);
                            prompt.set(value.clone());
                            if let Some(session) = current.get_untracked() {
                                save_draft(&session, &value);
                            }
                            preset_index.set(0);
                            access_menu_open.set(false);
                            if !value.starts_with('/') {
                                preset_menu_open.set(false);
                            }
                        }
                        on:keydown=move |event: web_sys::KeyboardEvent| {
                            if show_preset_menu() {
                                let options = visible_presets.get_untracked();
                                match event.key().as_str() {
                                    "ArrowDown" => {
                                        event.prevent_default();
                                        preset_index.update(|index| {
                                            *index = (*index + 1) % options.len().max(1);
                                        });
                                        return;
                                    }
                                    "ArrowUp" => {
                                        event.prevent_default();
                                        preset_index.update(|index| {
                                            *index = if *index == 0 {
                                                options.len().saturating_sub(1)
                                            } else {
                                                *index - 1
                                            };
                                        });
                                        return;
                                    }
                                    "Escape" => {
                                        event.prevent_default();
                                        preset_menu_open.set(false);
                                        if slash_query.get_untracked().is_some() {
                                            prompt.set(String::new());
                                        }
                                        return;
                                    }
                                    "Enter" if !options.is_empty() => {
                                        event.prevent_default();
                                        let option = options[preset_index.get_untracked().min(options.len() - 1)];
                                        preset.set(option.key.to_owned());
                                        save_permission();
                                        preset_menu_open.set(false);
                                        if prompt.get_untracked().starts_with('/') {
                                            prompt.set(String::new());
                                        }
                                        preset_index.set(0);
                                        return;
                                    }
                                    _ => {}
                                }
                            }
                            if event.key() == "Enter"
                                && sends_on_enter(
                                    enter_to_send.get_untracked(),
                                    event.shift_key(),
                                    event.meta_key(),
                                    event.ctrl_key(),
                                    event.is_composing(),
                                )
                            {
                                event.prevent_default();
                                send();
                            }
                        }
                        on:paste=move |event: web_sys::ClipboardEvent| {
                            if let Some(data) = event.clipboard_data()
                                && let Some(files) = data.files()
                                && files.length() > 0
                            {
                                event.prevent_default();
                                read_attachment_files(
                                    files,
                                    attachments,
                                    attachment_next_id,
                                    attachment_note,
                                );
                            }
                        }
                    ></textarea>
                    <div class="row">
                        {move || providers.get().iter().any(|provider| !provider.models.is_empty()).then(|| view! {
                            <select
                                class="composer-model"
                                prop:value=move || {
                                    let active = active_model.get();
                                    format!("{}|{}", active.provider, active.model)
                                }
                                on:change=move |event| {
                                    let choice = event_target_value(&event);
                                    let Some((provider, model)) = choice.split_once('|') else {
                                        return;
                                    };
                                    let provider = provider.to_owned();
                                    let model = model.to_owned();
                                    let value = token.get_untracked();
                                    if value.is_empty() {
                                        return;
                                    }
                                    spawn_local(async move {
                                        let body = serde_json::json!({
                                            "provider": provider,
                                            "model": model,
                                        });
                                        match post_json::<Value>("/v1/config/model", &value, &body)
                                            .await
                                        {
                                            Ok(_) => {
                                                active_model.update(|active| {
                                                    active.provider = provider;
                                                    active.model = model;
                                                    active.reasoning_effort = None;
                                                });
                                                status.set("model updated".into());
                                            }
                                            Err(error) => {
                                                status.set(format!("error: {error}"));
                                            }
                                        }
                                    });
                                }
                            >
                                {providers.get().into_iter().map(|provider| {
                                    let provider_id = provider.id.clone();
                                    let label = provider.display_name.clone();
                                    view! {
                                        <optgroup label=label>
                                            {provider.models.into_iter().map(|model| {
                                                let value = format!("{}|{}", provider_id, model.id);
                                                let label = model.name.unwrap_or_else(|| model.id.clone());
                                                view! { <option value=value>{label}</option> }
                                            }).collect_view()}
                                        </optgroup>
                                    }
                                }).collect_view()}
                            </select>
                        })}
                        {move || {
                            let state = usage.get();
                            let window = context_window.get();
                            let used = state.last_input_tokens;
                            current.get()?;
                            let percent = window
                                .filter(|window| *window > 0)
                                .map(|window| ((used as f64 / window as f64) * 100.0).min(100.0))
                                .unwrap_or(0.0);
                            let label = match window {
                                Some(window) => format!("{} / {}", format_tokens(used), format_tokens(window)),
                                None => format!("{} ctx", format_tokens(used)),
                            };
                            let title = format!(
                                "Context: {} input / {} output tokens · {} steps",
                                state.input_tokens,
                                state.output_tokens,
                                state.steps,
                            );
                            Some(view! {
                                <div class="context-meter" title=title>
                                    <span class="context-track">
                                        <span class="context-fill" style=format!("width: {percent:.1}%")></span>
                                    </span>
                                    <span>{label}</span>
                                </div>
                            })
                        }}
                        <label class="attach-button" title="Attach image">
                            <Icon name="paperclip" />
                            <input
                                type="file"
                                accept="image/*,.pdf,.txt,.md,.markdown,.json,.jsonl,.csv,.tsv,.xml,.yaml,.yml,.toml,.log,.ini,.cfg,.conf,.rs,.py,.js,.ts,.tsx,.go,.java,.rb,.sh,.sql,.html,.css,.tex"
                                multiple
                                on:change=move |event: web_sys::Event| {
                                    if let Some(input) = event
                                        .target()
                                        .and_then(|target| target.dyn_into::<web_sys::HtmlInputElement>().ok())
                                    {
                                        if let Some(files) = input.files() {
                                            read_attachment_files(files, attachments, attachment_next_id, attachment_note);
                                        }
                                        input.set_value("");
                                    }
                                }
                            />
                        </label>
                        <button
                            type="button"
                            class="preset-chip"
                            title="Turn mode"
                            on:click=move |_| {
                                preset_menu_open.update(|open| *open = !*open);
                                access_menu_open.set(false);
                                preset_index.set(0);
                            }
                        >
                            <Icon name="shield" />
                            <span>{move || preset_label(&preset.get())}</span>
                            <span class="preset-chip-role">{move || preset_role(&preset.get())}</span>
                            <Icon name="chevron-down" />
                        </button>
                        <button
                            type="button"
                            class="access-chip"
                            title="Access level"
                            on:click=move |_| {
                                access_menu_open.update(|open| *open = !*open);
                                preset_menu_open.set(false);
                                if prompt.get_untracked().starts_with('/') {
                                    prompt.set(String::new());
                                }
                            }
                        >
                            <Icon name="shield" />
                            <span>{move || access_label(&access.get())}</span>
                            <Icon name="chevron-down" />
                        </button>
                        <button
                            type="submit"
                            title=move || if busy.get() { "Queue message" } else { "Send" }
                        >{move || if busy.get() { "Queue" } else { "Send" }}</button>
                        <button type="button" on:click=move |_| cancel()>"Cancel"</button>
                        {move || {
                            let session_id = current.get();
                            let session = sessions.get().into_iter().find(|summary| {
                                Some(&summary.id) == session_id.as_ref()
                            });
                            let owner = serde_json::json!({
                                "sessionId": session_id,
                                "session": session.map(|summary| serde_json::json!({
                                    "id": summary.id,
                                    "model": summary.model,
                                    "turns": summary.turns,
                                })),
                                "pendingInteraction": null,
                            })
                            .to_string();
                            view! {
                                <SlotRegion region="composer.actions" owner_props=owner.clone() />
                                <SlotRegion region="composer.chain" owner_props=owner />
                            }
                        }}
                    </div>
                </form>
                {move || (!at_bottom.get()).then(|| view! {
                    <button
                        class="scroll-bottom"
                        title="Scroll to latest"
                        on:click=move |_| {
                            scroll_messages_to_bottom();
                            at_bottom.set(true);
                        }
                    ><Icon name="chevron-down" /></button>
                })}
                </section>
            </main>
        </div>
        <SlotRegion region="shell.bottom" />
        <SlotRegion region="settings.models.sign-in" />
        <Onboarding token=token lang=lang />
        <SlotRegion region="shell.overlay" />
        <RegistryFrames registry_frames=registry_frames clients=clients />
        {move || full_access_confirm.get().then(|| view! {
            <div class="modal-mask" on:click=move |_| full_access_confirm.set(false)></div>
            <dialog open class="confirm-dialog" aria-modal="true">
                <h3><Icon name="alert" /><span>"Enable full access?"</span></h3>
                <p>
                    "Full access shortens the approval loop and lets the agent perform more actions directly, including sensitive operations, file changes and external commands. Use it only when you trust the current task."
                </p>
                <label class="confirm-check">
                    <input
                        type="checkbox"
                        prop:checked=move || full_access_ack.get()
                        on:change=move |event| full_access_ack.set(event_target_checked(&event))
                    />
                    <span>"I understand the risks and want to continue"</span>
                </label>
                <div class="confirm-actions">
                    <button on:click=move |_| full_access_confirm.set(false)>"Cancel"</button>
                    <button
                        class="primary"
                        disabled=move || !full_access_ack.get()
                        on:click=move |_| {
                            access.set("danger_full".to_owned());
                            store_access("danger_full");
                            save_permission();
                            full_access_confirm.set(false);
                            full_access_ack.set(false);
                        }
                    >"Enable full access"</button>
                </div>
            </dialog>
        })}
        {move || settings_open.get().then(|| view! {
            <div class="modal-mask" on:click=move |_| settings_open.set(false)></div>
            <dialog open class="settings-dialog" aria-modal="true">
                <SlotRegion region="settings.icon" />
                <h3>"Settings"</h3>
                <button
                    class="settings-close"
                    title="Close settings"
                    on:click=move |_| settings_open.set(false)
                ><Icon name="x" /><span>"Close"</span></button>
                <div class="settings">
                    <nav class="settings-nav">
                        <button
                            class:active=move || settings_tab.get() == "account"
                            on:click=move |_| { settings_tab.set("account".into()); load_account(); }
                        ><Icon name="user" /><span>"Account"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "general"
                            on:click=move |_| {
                                settings_tab.set("general".into());
                                load_ui_config();
                                load_desktop_update();
                            }
                        ><Icon name="sun" /><span>"General"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "presets"
                            on:click=move |_| { settings_tab.set("presets".into()); load_ui_config(); }
                        ><Icon name="network" /><span>"Agent presets"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "connection"
                            on:click=move |_| { settings_tab.set("connection".into()); load_server(); }
                        ><Icon name="link" /><span>"Connection"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "models"
                            on:click=move |_| settings_tab.set("models".into())
                        ><Icon name="data" /><span>"Models"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "search"
                            on:click=move |_| { settings_tab.set("search".into()); load_search(); }
                        ><Icon name="search" /><span>"Web search"</span></button>
                        <button
                            class:active=move || settings_tab.get() == "plugins"
                            on:click=move |_| settings_tab.set("plugins".into())
                        ><Icon name="plugins" /><span>"Built-in plugins"</span></button>

                    </nav>
                    <div class="settings-body">
                        {move || (settings_tab.get() == "account").then(|| view! {
                            <div class="settings-section">
                                <h4>"Account"</h4>
                                <p class="tool">
                                    "dshr has no cloud account: this home is the local identity the server runs with. Provider credentials and sign-in live in Models or in the desktop Settings window."
                                </p>
                                <dl class="account-grid">
                                    <div>
                                        <dt>"Version"</dt>
                                        <dd>{move || or_dash(&account.get().version)}</dd>
                                    </div>
                                    <div>
                                        <dt>"Profile"</dt>
                                        <dd>{move || or_dash(&account.get().profile)}</dd>
                                    </div>
                                    <div>
                                        <dt>"Home"</dt>
                                        <dd><code>{move || or_dash(&account.get().home)}</code></dd>
                                    </div>
                                    <div>
                                        <dt>"Workspace"</dt>
                                        <dd><code>{move || or_dash(&account.get().workspace)}</code></dd>
                                    </div>
                                    <div>
                                        <dt>"Permission"</dt>
                                        <dd>{move || access_label(&server_access.get())}</dd>
                                    </div>
                                    <div>
                                        <dt>"License"</dt>
                                        <dd>{move || or_dash(&account.get().license)}</dd>
                                    </div>
                                    <div>
                                        <dt>"Desktop shell"</dt>
                                        <dd>{move || if account.get().desktop { "yes" } else { "no" }}</dd>
                                    </div>
                                </dl>
                                <p class="tool">
                                    "File inspection and tool approvals stay inside the workspace above."
                                </p>
                                <div class="row">
                                    <button on:click=move |_| load_account()>"Refresh"</button>
                                    <button on:click=move |_| settings_tab.set("models".into())>"Open Models"</button>
                                    <button on:click=move |_| { settings_tab.set("connection".into()); load_server(); }>"Open Connection"</button>
                                </div>
                            </div>
                        })}
                        {move || (settings_tab.get() == "connection").then(|| view! {
                            <div>
                                <p class="tool">"Loopback sessions authenticate automatically. For a remote server, open its URL with ?token=… or use the desktop attach settings."</p>
                                <p class="tool" style="white-space: pre-wrap">{move || settings_server.get()}</p>
                                <p class="tool">"API key, провайдер и сервер задаются на одном экране Settings десктопа (Sign in with DeepSeek, desktop.env / desktop-server.json). Веб-UI показывает состояние подключения."</p>
                                <div class="row">
                                    <button on:click=move |_| load_server()>"Refresh"</button>
                                </div>
                            </div>
                        })}
                        {move || (settings_tab.get() == "general").then(|| view! {
                            <div class="settings-section">
                                <h4>"General"</h4>
                                <p class="tool">
                                    "Appearance and language apply immediately in this browser; ui.language is stored in config.yaml so every client of this home sees it."
                                </p>
                                <div class="settings-field">
                                    <span class="settings-field-label">"Theme"</span>
                                    <div class="row">
                                        <button
                                            class:active=move || theme.get() == "dark"
                                            on:click=move |_| {
                                                theme.set("dark".into());
                                                apply_theme("dark".into());
                                                broadcast_host_state();
                                            }
                                        >"Dark"</button>
                                        <button
                                            class:active=move || theme.get() == "light"
                                            on:click=move |_| {
                                                theme.set("light".into());
                                                apply_theme("light".into());
                                                broadcast_host_state();
                                            }
                                        >"Light"</button>
                                    </div>
                                </div>
                                <div class="settings-field">
                                    <label class="settings-field-label" for="settings-language">"Language"</label>
                                    <select
                                        id="settings-language"
                                        prop:value=move || {
                                            let value = settings_language.get();
                                            if value.is_empty() {
                                                lang.get().code().to_owned()
                                            } else {
                                                value
                                            }
                                        }
                                        on:change=move |event| save_language(event_target_value(&event))
                                    >
                                        <option value="en">"English"</option>
                                        <option value="ru">"Русский"</option>
                                    </select>
                                    <span class="tool">{move || settings_ui_status.get()}</span>
                                </div>
                                <div class="settings-field">
                                    <span class="settings-field-label">"Credential onboarding"</span>
                                    <button
                                        type="button"
                                        class="switch"
                                        class:on=move || account.get().credential_onboarding
                                        role="switch"
                                        aria-checked=move || account.get().credential_onboarding.to_string()
                                        title="Offer the first-run DeepSeek key step"
                                        on:click=move |_| save_credential_onboarding(!account.get_untracked().credential_onboarding)
                                    ><span class="switch-knob"></span></button>
                                    <span class="tool">"Applies to the next page load."</span>
                                </div>
                                {move || {
                                    let update = desktop_update.get();
                                    if !update.available {
                                        return None;
                                    }
                                    let status = update.status.clone().unwrap_or_default();
                                    let phase = status["phase"].as_str().unwrap_or("unknown");
                                    let version = status["version"].as_str().unwrap_or_default();
                                    let error = status["errorKind"].as_str().unwrap_or_default();
                                    let detail = status["detail"].as_str().unwrap_or_default();
                                    let mut line = format!("{} · {phase}", update.channel);
                                    if !version.is_empty() {
                                        line.push_str(&format!(" · {version}"));
                                    }
                                    if !error.is_empty() {
                                        line.push_str(&format!(" · {error}"));
                                    }
                                    if !detail.is_empty() {
                                        line.push_str(&format!(" — {detail}"));
                                    }
                                    Some(view! {
                                        <div class="settings-field" data-desktop-update>
                                            <span class="settings-field-label">"Desktop update"</span>
                                            <span class="tool">{line}</span>
                                        </div>
                                    })
                                }}
                                <div class="settings-field">
                                    <span class="settings-field-label">"Enter"</span>
                                    <button
                                        type="button"
                                        class="switch"
                                        class:on=move || enter_to_send.get()
                                        role="switch"
                                        aria-checked=move || enter_to_send.get().to_string()
                                        data-setting="enter-to-send"
                                        title="Enter sends the message"
                                        on:click=move |_| save_enter_to_send(!enter_to_send.get_untracked())
                                    ><span class="switch-knob"></span></button>
                                    <span class="tool">
                                        "On: Enter sends, Shift+Enter is a newline. Off: Enter is a newline, Ctrl/Cmd+Enter sends."
                                    </span>
                                </div>
                            </div>
                        })}
                        {move || (settings_tab.get() == "presets").then(|| view! {
                            <div class="settings-section">
                                <h4>"Agent presets"</h4>
                                <p class="tool">
                                    "The composer runs a turn under one role. Plan, Question and Orchestration are read-only; Coding uses the access level selected next to the mode chip."
                                </p>
                                <div class="preset-grid">
                                    {PRESET_OPTIONS.into_iter().map(|option| {
                                        let key = option.key;
                                        let is_default = move || default_preset.get() == key;
                                        let mode = match key {
                                            "coding" => "Uses the access level",
                                            _ => "Read only",
                                        };
                                        view! {
                                            <article class="preset-card" class:active=is_default data-preset=key>
                                                <div class="preset-card-head">
                                                    <span class="preset-card-icon"><Icon name=preset_icon(key) /></span>
                                                    <div class="preset-card-title">
                                                        <strong>{option.label}</strong>
                                                        <span class="preset-card-role">{option.role}</span>
                                                    </div>
                                                    {move || is_default().then(|| view! {
                                                        <span class="preset-card-badge">"Default"</span>
                                                    })}
                                                </div>
                                                <p class="preset-card-desc">{option.description}</p>
                                                <div class="preset-card-foot">
                                                    <span class="preset-card-mode">{mode}</span>
                                                    <button
                                                        type="button"
                                                        class="preset-default-button"
                                                        disabled=is_default
                                                        on:click=move |_| save_default_preset(key.to_owned())
                                                    >{move || if is_default() { "Default for new sessions" } else { "Make default" }}</button>
                                                </div>
                                            </article>
                                        }
                                    }).collect_view()}
                                </div>
                                <p class="tool">
                                    "The default applies to new sessions; an open session keeps the mode persisted for it. Change one turn's mode from the chip in the composer."
                                </p>
                            </div>
                        })}
                        {move || (settings_tab.get() == "models").then(|| view! {
                            <ModelsSettings token=token lang=lang />
                        })}
                        {move || (settings_tab.get() == "search").then(|| view! {
                            <div class="settings-section">
                                <h4>"Web search"</h4>
                                <div class="row">
                                    <label>"Brave Search API key"</label>
                                    <input
                                        placeholder="leave empty to keep the saved key"
                                        prop:value=move || settings_brave.get()
                                        on:input=move |event| settings_brave.set(event_target_value(&event))
                                    />
                                </div>
                                <p class="tool">{move || settings_search.get()}</p>
                                <div class="row">
                                    <button on:click=move |_| save_search()>"Save key"</button>
                                    <button on:click=move |_| load_search()>"Refresh"</button>
                                </div>
                            </div>
                        })}

                        {move || (settings_tab.get() == "plugins").then(|| view! {
                            <div class="settings-section">
                                <h4>"Built-in plugins"</h4>
                                <p class="tool">"Inspect the plugins this deployment ships. Configure or install more on the Plugins page."</p>
                                <div class="settings-plugin-list">
                                    <For
                                        each=move || installed_plugins.get()
                                        key=|plugin| plugin.name.clone()
                                        children=move |plugin| {
                                            let name = plugin.name.clone();
                                            let toggle_name = plugin.name.clone();
                                            let enabled = plugin.enabled;
                                            view! {
                                                <div class="settings-plugin-row">
                                                    <Icon name="plugins" />
                                                    <div class="settings-plugin-copy">
                                                        <strong>{name}</strong>
                                                        <span>{if enabled { "Enabled" } else { "Disabled" }}</span>
                                                    </div>
                                                    <button
                                                        class="switch"
                                                        class:on=enabled
                                                        role="switch"
                                                        aria-checked=enabled.to_string()
                                                        title=if enabled { "Disable plugin" } else { "Enable plugin" }
                                                        on:click=move |_| plugin_action(
                                                            "/v1/plugins/toggle",
                                                            serde_json::json!({"name": toggle_name.clone(), "enabled": !enabled}),
                                                        )
                                                    ><span class="switch-knob"></span></button>
                                                </div>
                                            }
                                        }
                                    />
                                </div>
                                <div class="row">
                                    <button on:click=move |_| { settings_open.set(false); plugins_open.set(true); }>"Open Plugins"</button>
                                </div>
                            </div>
                        })}
                        <SlotRegion
                            region="settings.section"
                            owner_props="{\"close\":{\"$callback\":\"settings.section.close\"}}".to_string()
                        />
                        <SlotRegion region="settings.action" />
                    </div>
                </div>
            </dialog>
        })}
        {move || file_preview.get().map(|preview| view! {
            <dialog open class="inspector" data-file=preview.path.clone()>
                <h3>{format!("File · {}", preview.path)}</h3>
                <div class="row">
                    <button on:click=move |_| file_preview.set(None)>"Close"</button>
                    {(!preview.error.is_empty()).then(|| view! { <span class="tool">{preview.error.clone()}</span> })}
                    {preview.loading.then(|| view! { <span class="tool">"loading…"</span> })}
                </div>
                <pre class="file-content">{preview.content.clone()}</pre>
            </dialog>
        })}
        {move || call_inspector.get().map(|value| {
            let call_id = value["id"].as_str().unwrap_or_default().to_owned();
            let pretty = serde_json::to_string_pretty(&value).unwrap_or_default();
            view! {
                <dialog open class="inspector" data-call=call_id>
                    <h3>"Tool call"</h3>
                    <pre class="call-json">{pretty}</pre>
                    <div class="row">
                        <button on:click=move |_| call_inspector.set(None)>"Close"</button>
                    </div>
                </dialog>
            }
        })}
        {move || plugins_open.get().then(|| view! {
            <div class="modal-mask" on:click=move |_| plugins_open.set(false)></div>
            <dialog open class="plugins-dialog" aria-modal="true">
                <header class="plugins-head">
                    <div>
                        <h3>"Plugins"</h3>
                        <p>"Extend dshr with Cordis plugins, MCP tools and client panels."</p>
                    </div>
                    <button
                        class="plugins-close"
                        title="Close plugins"
                        on:click=move |_| plugins_open.set(false)
                    ><Icon name="x" /><span>"Close"</span></button>
                </header>
                <div class="plugins-toolbar">
                    <div class="plugins-tabs" role="tablist">
                        {[
                            ("discover", "Discover"),
                            ("installed", "Installed"),
                            ("builtin", "Built-in"),
                        ].into_iter().map(|(id, label)| {
                            let selected_id = id.to_string();
                            let click_id = selected_id.clone();
                            view! {
                                <button
                                    role="tab"
                                    class:active=move || plugins_tab.get() == selected_id
                                    on:click=move |_| plugins_tab.set(click_id.clone())
                                >{label}</button>
                            }
                        }).collect_view()}
                    </div>
                    <div class="plugins-search">
                        <input
                            placeholder="Search plugins…"
                            prop:value=move || plugin_query.get()
                            on:input=move |event| plugin_query.set(event_target_value(&event))
                            on:keydown=move |event: web_sys::KeyboardEvent| {
                                if event.key() == "Enter" {
                                    event.prevent_default();
                                    search_plugins();
                                }
                            }
                        />
                        <button on:click=move |_| search_plugins()>"Search"</button>
                        <SlotRegion region="plugins.add" />
                    </div>
                </div>
                <p class="plugins-status">{move || plugin_status.get()}</p>
                <div class="plugins-body">
                    {move || (plugins_tab.get() == "discover").then(|| view! {
                        <div class="plugins-group">
                            <h4 class="plugins-group-title">
                                {move || if plugin_query.get().trim().is_empty() { "Featured" } else { "Search results" }}
                            </h4>
                            <Show when=move || !shown_packages.get().is_empty() fallback=|| view! {
                                <p class="plugins-empty">"No plugins found."</p>
                            }>
                                <div class="plugins-grid">
                                    <For
                                        each=move || shown_packages.get()
                                        key=|package| package.name.clone()
                                        children=move |package| {
                                            let review = reviews
                                                .get()
                                                .get(&package.name)
                                                .map(|summary| (summary.average, summary.count))
                                                .unwrap_or((0.0, 0));
                                            view! {
                                                <PackageCard
                                                    package=package
                                                    average=review.0
                                                    count=review.1
                                                    on_install=install_cb
                                                    on_info=info_cb
                                                    on_review=review_cb
                                                />
                                            }
                                        }
                                    />
                                </div>
                            </Show>
                        </div>
                    })}
                    {move || (plugins_tab.get() == "installed").then(|| view! {
                        <div class="plugins-group">
                            <div class="plugins-group-head">
                                <h4 class="plugins-group-title">"Installed plugins"</h4>
                                <button
                                    class="plugin-check-updates"
                                    disabled=move || checking_updates.get()
                                        || installed_plugins.get().iter().all(|plugin| plugin.package.is_none())
                                    on:click=move |_| check_updates()
                                >{move || if checking_updates.get() { "Checking…" } else { "Check for updates" }}</button>
                            </div>
                            <Show when=move || !installed_plugins.get().is_empty() fallback=|| view! {
                                <p class="plugins-empty">"No Cordis plugins installed."</p>
                            }>
                                <div class="plugins-grid">
                                    <For
                                        each=move || installed_plugins.get()
                                        key=|plugin| plugin.name.clone()
                                        children=move |plugin| {
                                            let name = plugin.name.clone();
                                            let state_name = plugin.name.clone();
                                            let toggle_name = plugin.name.clone();
                                            let remove_name = plugin.name.clone();
                                            let update_name = plugin.name.clone();
                                            let update_version = plugin.version.clone().unwrap_or_default();
                                            let version = plugin.version.clone().unwrap_or_default();
                                            let package = plugin.package.clone().unwrap_or_default();
                                            let version_label = if version.is_empty() {
                                                "version unknown".to_owned()
                                            } else if package.is_empty() {
                                                format!("v{version}")
                                            } else {
                                                format!("{package} v{version}")
                                            };
                                            let enabled = plugin.enabled;
                                            let state = move || {
                                                let live = live_plugins.get().into_iter()
                                                    .find(|item| item.name == state_name);
                                                match live {
                                                    Some(item) if item.running => format!(
                                                        "Running · {} tool(s) · generation {}",
                                                        item.tools.len(),
                                                        item.generation,
                                                    ),
                                                    Some(item) => item.error
                                                        .clone()
                                                        .unwrap_or_else(|| "Stopped".into()),
                                                    None => "Not running".into(),
                                                }
                                            };
                                            view! {
                                                <article class="plugin-card plugin-installed" data-plugin=name.clone()>
                                                    <div class="plugin-card-head">
                                                        <div class="plugin-art"><Icon name="plugins" /></div>
                                                        <div class="plugin-card-copy">
                                                            <h4>{name.clone()}</h4>
                                                            <p class="plugin-version" data-version=version.clone()>{version_label}</p>
                                                            <p>{state}</p>
                                                        </div>
                                                        <button
                                                            class="switch"
                                                            class:on=enabled
                                                            role="switch"
                                                            aria-checked=enabled.to_string()
                                                            title=if enabled { "Disable plugin" } else { "Enable plugin" }
                                                            on:click=move |_| plugin_action(
                                                                "/v1/plugins/toggle",
                                                                serde_json::json!({"name": toggle_name.clone(), "enabled": !enabled}),
                                                            )
                                                        ><span class="switch-knob"></span></button>
                                                    </div>
                                                    <div class="plugin-card-actions">
                                                        {move || {
                                                            let installed = update_version.clone();
                                                            match update_state(&installed, plugin_updates.get().get(&update_name)) {
                                                                UpdateState::Available(latest) => {
                                                                    let target = update_name.clone();
                                                                    view! {
                                                                        <button
                                                                            class="primary"
                                                                            on:click=move |_| update_plugin(target.clone())
                                                                        >{format!("Update to {latest}")}</button>
                                                                    }.into_any()
                                                                }
                                                                UpdateState::Current => view! {
                                                                    <span class="plugin-update-note">"Up to date"</span>
                                                                }.into_any(),
                                                                UpdateState::Failed => view! {
                                                                    <span class="plugin-update-note error">"Update check failed"</span>
                                                                }.into_any(),
                                                                UpdateState::Unknown => ().into_any(),
                                                            }
                                                        }}
                                                        <button on:click=move |_| plugin_action(
                                                            "/v1/plugins/remove",
                                                            serde_json::json!({"name": remove_name.clone()}),
                                                        )>"Remove"</button>
                                                    </div>
                                                </article>
                                            }
                                        }
                                    />
                                </div>
                            </Show>
                        </div>
                    })}
                    {move || (plugins_tab.get() == "builtin").then(|| view! {
                        <div class="plugins-group">
                            <h4 class="plugins-group-title">"Client panels"</h4>
                            <Show when=move || !clients.get().is_empty() fallback=|| view! {
                                <p class="plugins-empty">"No client panels are mounted."</p>
                            }>
                                <div class="plugins-grid">
                                    <For
                                        each=move || clients.get()
                                        key=|client| client.name.clone()
                                        children=move |client| {
                                            let open_client = client.clone();
                                            let reload_name = client.name.clone();
                                            let package = client.package.clone().unwrap_or_default();
                                            let bundle = client.bundle.clone();
                                            view! {
                                                <article class="plugin-card">
                                                    <div class="plugin-card-head">
                                                        <div class="plugin-art"><Icon name="plugins" /></div>
                                                        <div class="plugin-card-copy">
                                                            <h4>{client.name.clone()}</h4>
                                                            <p>{format!("{package} · {bundle}")}</p>
                                                        </div>
                                                    </div>
                                                    <div class="plugin-card-actions">
                                                        <button class="primary" on:click=move |_| open_panel(open_client.clone())>"Open"</button>
                                                        <button on:click=move |_| reload_plugin(reload_name.clone())>"Reload"</button>
                                                    </div>
                                                </article>
                                            }
                                        }
                                    />
                                </div>
                            </Show>
                            <h4 class="plugins-group-title">"Agent tools"</h4>
                            <div class="plugin-tool-list">
                                <For
                                    each=move || tools.get()
                                    key=|tool| tool.name.clone()
                                    children=move |tool| view! {
                                        <div class="plugin-tool-row">
                                            <strong>{tool.name}</strong>
                                            <span>{tool.description}</span>
                                        </div>
                                    }
                                />
                            </div>
                        </div>
                    })}
                    <SlotRegion region="plugins.detail" />
                </div>
            </dialog>
        })}
        {move || plugin_info.get().map(|info| {
            let install_name = info.name.clone();
            view! {
                <div class="modal-mask" on:click=move |_| plugin_info.set(None)></div>
                <dialog open class="plugin-detail" aria-modal="true">
                    <header class="plugin-detail-head">
                        <div class="plugin-art"><Icon name="plugins" /></div>
                        <div class="plugin-detail-title">
                            <h3>{info.name.clone()}</h3>
                            <span>{format!("v{}", info.version)}</span>
                        </div>
                        <button
                            class="plugins-close"
                            title="Close plugin details"
                            on:click=move |_| plugin_info.set(None)
                        ><Icon name="x" /><span>"Close"</span></button>
                    </header>
                    <p class="plugin-detail-desc">{info.description.clone()}</p>
                    {(!info.homepage.is_empty()).then(|| view! {
                        <p class="plugin-detail-link">{format!("Homepage: {}", info.homepage)}</p>
                    })}
                    {(!info.repository.is_empty()).then(|| view! {
                        <p class="plugin-detail-link">{format!("Repository: {}", info.repository)}</p>
                    })}
                    <div class="plugin-card-actions">
                        <button class="primary" on:click=move |_| {
                            install_cb.run(install_name.clone());
                            plugin_info.set(None);
                        }>"Install"</button>
                        <button on:click=move |_| plugin_info.set(None)>"Close"</button>
                    </div>
                </dialog>
            }
        })}
        <PanelRegion
            panel=panel_plugin
            active_slot=active_slot
            slots=slots
            error=panel_error
        />
        {move || question.get().map(|info| view! {
            <dialog open class="question-dialog">
                <h3>"Question"</h3>
                <p>{info.question.clone()}</p>
                <div class="row">
                    {info.options.iter().map(|option| {
                        let option = option.clone();
                        view! {
                            <button on:click=move |_| answer_question(option.clone())>
                                {option.clone()}
                            </button>
                        }
                    }).collect_view()}
                </div>
                <div class="row">
                    <input
                        placeholder="Answer"
                        prop:value=move || answer.get()
                        on:input=move |event| answer.set(event_target_value(&event))
                    />
                    <button on:click=move |_| answer_question(answer.get_untracked())>
                        "Send"
                    </button>
                </div>
            </dialog>
        })}
        {move || approval.get().map(|info| {
            let context = serde_json::json!({ "id": info.id }).to_string();
            view! {
            <dialog open class="approval-dialog">
                <h3>"Approval required"</h3>
                <p>{format!("{}: {}", info.tool, info.summary)}</p>
                <p>{info.reason}</p>
                <SlotRegion region="approval.detail" context=context />
                <div class="row">
                    <button class="primary" on:click=move |_| resolve(true)>"Allow"</button>
                    <button on:click=move |_| resolve(false)>"Deny"</button>
                </div>
            </dialog>
        }})}
        {move || palette_open.get().then(|| {
            let query = palette_query.get().trim().to_lowercase();
            let mut items: Vec<(String, String, String)> = vec![
                ("new".into(), "New session".into(), "Action".into()),
                ("settings".into(), "Settings".into(), "Action".into()),
                ("plugins".into(), "Plugins".into(), "Action".into()),
                ("theme".into(), "Toggle theme".into(), "Action".into()),
                ("sidebar".into(), "Toggle sidebar".into(), "Action".into()),
                ("export".into(), "Export session as Markdown".into(), "Action".into()),
            ];
            for session in sessions.get() {
                let title = session
                    .title
                    .clone()
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or_else(|| {
                        session.id[..session.id.len().min(8)].to_owned()
                    });
                items.push((format!("session:{}", session.id), title, "Session".into()));
            }
            let filtered: Vec<(String, String, String)> = items
                .into_iter()
                .filter(|(_, label, _)| label.to_lowercase().contains(&query))
                .collect();
            let count = filtered.len();
            let ids: Vec<String> = filtered.iter().map(|(id, _, _)| id.clone()).collect();
            view! {
                <div class="palette-backdrop" on:click=move |_| palette_open.set(false)>
                    <div class="command-palette" on:click=|event| event.stop_propagation()>
                        <input
                            class="palette-input"
                            placeholder="Type a command or session…"
                            autofocus=true
                            prop:value=move || palette_query.get()
                            on:input=move |event| {
                                palette_query.set(event_target_value(&event));
                                palette_index.set(0);
                            }
                            on:keydown=move |event: web_sys::KeyboardEvent| match event.key().as_str() {
                                "Escape" => {
                                    event.prevent_default();
                                    palette_open.set(false);
                                }
                                "ArrowDown" => {
                                    event.prevent_default();
                                    if count > 0 {
                                        palette_index.update(|index| *index = (*index + 1) % count);
                                    }
                                }
                                "ArrowUp" => {
                                    event.prevent_default();
                                    if count > 0 {
                                        palette_index.update(|index| *index = (*index + count - 1) % count);
                                    }
                                }
                                "Enter" => {
                                    event.prevent_default();
                                    if let Some(id) = ids.get(palette_index.get_untracked()) {
                                        run_palette(id.clone());
                                    }
                                }
                                _ => {}
                            }
                        />
                        <div class="palette-list">
                            {if count == 0 {
                                view! { <p class="palette-empty">"No matching commands"</p> }
                                    .into_any()
                            } else {
                                filtered
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, (id, label, kind))| {
                                        let id_click = id.clone();
                                        view! {
                                            <button
                                                class="palette-item"
                                                class:active=move || palette_index.get() == index
                                                on:click=move |_| run_palette(id_click.clone())
                                            >
                                                <span>{label}</span>
                                                <span class="palette-kind">{kind}</span>
                                            </button>
                                        }
                                    })
                                    .collect::<Vec<_>>()
                                    .into_any()
                            }}
                        </div>
                    </div>
                </div>
            }
        })}
    }
}

#[cfg(test)]
mod renderer_tests {
    use super::*;
    use std::collections::BTreeMap;

    fn node_entry(kind: &str, key: &str, priority: i64) -> ClientSlot {
        ClientSlot {
            plugin: "fixture".to_owned(),
            name: "conversation.chat.node".to_owned(),
            id: format!("{kind}:{key}:{priority}"),
            title: String::new(),
            order: 0,
            region: "chat.node".to_owned(),
            kind: kind.to_owned(),
            priority,
            key: key.to_owned(),
            children: Vec::new(),
        }
    }

    fn errors(tokens: &[&str]) -> BTreeMap<String, String> {
        tokens
            .iter()
            .map(|token| ((*token).to_owned(), "boom".to_owned()))
            .collect()
    }

    fn is_plugin(renderer: &ChatNodeRenderer) -> bool {
        matches!(renderer, ChatNodeRenderer::Plugin { .. })
    }

    #[test]
    fn core_kinds_keep_the_builtin_renderer_without_a_registration() {
        let slots: Vec<ClientSlot> = Vec::new();
        assert_eq!(
            chat_node_renderer(&slots, "assistant-step", "1:0", &BTreeMap::new()),
            ChatNodeRenderer::Builtin
        );
        assert_eq!(
            chat_node_renderer(&slots, "user", "1:0", &BTreeMap::new()),
            ChatNodeRenderer::Builtin
        );
    }

    #[test]
    fn a_default_priority_registration_does_not_take_the_builtin() {
        let slots = vec![node_entry("keyed", "assistant-step", 0)];
        assert!(!is_plugin(&chat_node_renderer(
            &slots,
            "assistant-step",
            "1:0",
            &BTreeMap::new()
        )));
    }

    #[test]
    fn a_negative_priority_shadows_a_core_kind() {
        let slots = vec![node_entry("keyed", "assistant-step", -1)];
        let renderer = chat_node_renderer(&slots, "assistant-step", "1:0", &BTreeMap::new());
        assert!(is_plugin(&renderer));
        if let ChatNodeRenderer::Plugin { token } = renderer {
            assert!(token.starts_with("slot:chat.node:"), "{token}");
        }
        let user = vec![node_entry("keyed", "user", -2)];
        assert!(is_plugin(&chat_node_renderer(
            &user,
            "user",
            "1:0",
            &BTreeMap::new()
        )));
    }

    #[test]
    fn a_shadowed_other_key_does_not_replace_this_node() {
        let slots = vec![node_entry("keyed", "reasoning", -1)];
        assert!(!is_plugin(&chat_node_renderer(
            &slots,
            "assistant-step",
            "1:0",
            &BTreeMap::new()
        )));
    }

    #[test]
    fn plugin_specific_kinds_render_their_keyed_registration() {
        let slots = vec![node_entry("keyed", "custom-card", 0)];
        assert!(is_plugin(&chat_node_renderer(
            &slots,
            "custom-card",
            "1:0",
            &BTreeMap::new()
        )));
        assert!(!is_plugin(&chat_node_renderer(
            &slots,
            "another-card",
            "1:0",
            &BTreeMap::new()
        )));
    }

    #[test]
    fn non_keyed_registrations_never_replace_a_node() {
        let slots = vec![node_entry("single", "assistant-step", -1)];
        assert!(!is_plugin(&chat_node_renderer(
            &slots,
            "assistant-step",
            "1:0",
            &BTreeMap::new()
        )));
        let list = vec![node_entry("list", "custom-card", -1)];
        assert!(!is_plugin(&chat_node_renderer(
            &list,
            "custom-card",
            "1:0",
            &BTreeMap::new()
        )));
    }

    #[test]
    fn a_crashed_winner_falls_back_to_the_builtin_view() {
        let slots = vec![node_entry("keyed", "assistant-step", -1)];
        let winner = chat_node_renderer(&slots, "assistant-step", "1:0", &BTreeMap::new());
        let ChatNodeRenderer::Plugin { token } = winner else {
            panic!("expected a plugin renderer");
        };
        assert_eq!(
            chat_node_renderer(&slots, "assistant-step", "1:0", &errors(&[token.as_str()])),
            ChatNodeRenderer::Builtin
        );
    }

    #[test]
    fn an_unrelated_crash_does_not_remove_the_winner() {
        let slots = vec![node_entry("keyed", "assistant-step", -1)];
        assert!(is_plugin(&chat_node_renderer(
            &slots,
            "assistant-step",
            "1:0",
            &errors(&["slot:chat.node:other:1"])
        )));
    }
}

/// Case-insensitive session filter over title, id and model.
fn session_matches(session: &SessionSummary, query: &str) -> bool {
    let title = session
        .title
        .clone()
        .unwrap_or_default()
        .to_lowercase();
    title.contains(query)
        || session.id.to_lowercase().contains(query)
        || session.model.to_lowercase().contains(query)
}

#[cfg(test)]
mod session_feed_tests {
    use super::*;

    fn summary(id: &str, created_at: &str, turns: usize) -> SessionSummary {
        SessionSummary {
            id: id.to_owned(),
            title: None,
            created_at: created_at.to_owned(),
            model: "test-model".to_owned(),
            turns,
        }
    }

    #[test]
    fn a_new_session_is_inserted_newest_first() {
        let mut sessions = vec![summary("ses_a", "2026-11-16T10:00:00Z", 1)];
        merge_session_summary(&mut sessions, summary("ses_b", "2026-11-16T11:00:00Z", 0));
        assert_eq!(
            sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["ses_b", "ses_a"]
        );
        merge_session_summary(&mut sessions, summary("ses_c", "2026-11-16T09:00:00Z", 0));
        assert_eq!(
            sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            vec!["ses_b", "ses_a", "ses_c"]
        );
    }

    #[test]
    fn a_known_session_is_replaced_in_place() {
        let mut sessions = vec![
            summary("ses_b", "2026-11-16T11:00:00Z", 0),
            summary("ses_a", "2026-11-16T10:00:00Z", 1),
        ];
        merge_session_summary(&mut sessions, summary("ses_a", "2026-11-16T10:00:00Z", 3));
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[1].id, "ses_a");
        assert_eq!(sessions[1].turns, 3);
    }

    #[test]
    fn feed_frames_parse_and_other_types_are_ignored() {
        let frame = r#"{"type":"session","session":{"id":"ses_1","created_at":"2026-11-16T10:00:00Z","model":"m","turns":2}}"#;
        let parsed = parse_session_feed(frame).expect("summary");
        assert_eq!(parsed.id, "ses_1");
        assert_eq!(parsed.turns, 2);
        assert!(parse_session_feed(r#"{"type":"resync"}"#).is_none());
        assert!(parse_session_feed("not json").is_none());
    }
}

#[cfg(test)]
mod dock_tests {
    use super::*;

    fn todo_call(items: Value) -> ToolCallView {
        ToolCallView {
            id: "call-1".to_owned(),
            name: "todo".to_owned(),
            input: serde_json::json!({ "items": items }),
            summary: String::new(),
            ok: Some(true),
            result: String::new(),
        }
    }

    fn node_with(calls: Vec<ToolCallView>) -> ChatNode {
        ChatNode {
            calls,
            ..ChatNode::placeholder(0)
        }
    }

    #[test]
    fn the_last_todo_call_wins() {
        let first = node_with(vec![todo_call(serde_json::json!([
            {"content": "old", "status": "pending"}
        ]))]);
        let second = node_with(vec![todo_call(serde_json::json!([
            {"content": "read", "status": "completed"},
            {"content": "write", "status": "in_progress"},
            {"content": "verify", "status": "pending"}
        ]))]);
        let todos = current_todos(&[first, second]);
        assert_eq!(todos.len(), 3);
        assert_eq!(todos[0].content, "read");
        assert_eq!(todos[1].status, "in_progress");
    }

    #[test]
    fn a_malformed_or_missing_todo_input_keeps_the_previous_plan() {
        let call = ToolCallView {
            name: "todo".to_owned(),
            input: Value::Null,
            ..todo_call(serde_json::json!([]))
        };
        let todos = current_todos(&[node_with(vec![call])]);
        assert!(todos.is_empty());

        let other = ChatNode {
            calls: vec![ToolCallView {
                name: "bash".to_owned(),
                ..todo_call(serde_json::json!([]))
            }],
            ..ChatNode::placeholder(1)
        };
        assert!(current_todos(&[other]).is_empty());
    }
}

#[cfg(test)]
mod account_tests {
    use super::*;

    #[test]
    fn an_older_health_reply_still_projects_the_account_fields() {
        let health: HealthResponse = serde_json::from_value(serde_json::json!({
            "version": "0.1.0",
            "permission_mode": "workspace_write"
        }))
        .expect("health");
        assert_eq!(health.version, "0.1.0");
        assert!(health.home.is_empty());
        // Servers that predate the identity handshake keep onboarding on.
        assert!(health.credential_onboarding);
        assert!(!health.desktop);
    }

    #[test]
    fn empty_account_cells_read_as_a_dash() {
        assert_eq!(or_dash(""), "—");
        assert_eq!(or_dash("   "), "—");
        assert_eq!(or_dash("/Users/me/.dshr"), "/Users/me/.dshr");
    }
}

#[cfg(test)]
mod plugin_update_tests {
    use super::*;

    fn update(latest: &str) -> PluginUpdate {
        PluginUpdate {
            latest: latest.to_owned(),
            error: String::new(),
        }
    }

    #[test]
    fn an_unchecked_plugin_stays_quiet() {
        assert_eq!(update_state("1.4.2", None), UpdateState::Unknown);
    }

    #[test]
    fn a_matching_or_older_registry_version_is_current() {
        assert_eq!(update_state("1.4.2", Some(&update("1.4.2"))), UpdateState::Current);
    }

    #[test]
    fn a_newer_registry_version_offers_the_update() {
        assert_eq!(
            update_state("1.4.2", Some(&update("1.5.0"))),
            UpdateState::Available("1.5.0".to_owned())
        );
    }

    #[test]
    fn a_failed_check_is_reported_and_never_offers_an_update() {
        let failed = PluginUpdate {
            latest: String::new(),
            error: "network".to_owned(),
        };
        assert_eq!(update_state("1.4.2", Some(&failed)), UpdateState::Failed);
    }
}

#[cfg(test)]
mod access_tests {
    use super::*;

    #[test]
    fn auto_review_needs_a_workspace_server() {
        assert!(access_available("workspace_write", "auto_review"));
        assert!(access_available("danger_full", "auto_review"));
        assert!(!access_available("read_only", "auto_review"));
        assert!(
            ACCESS_OPTIONS
                .iter()
                .find(|option| option.key == "auto_review")
                .is_some_and(|option| option.experimental)
        );
    }

    #[test]
    fn wide_tracks_the_sidebar_geometry() {
        assert!(host_wide(false, 280));
        assert!(!host_wide(true, 280));
        assert!(!host_wide(false, 150));
        assert!(host_wide(false, 200));
    }

    #[test]
    fn enter_submits_only_when_allowed() {
        // Default: plain Enter sends, Shift+Enter is a newline.
        assert!(sends_on_enter(true, false, false, false, false));
        assert!(!sends_on_enter(true, true, false, false, false));
        // Toggle off: plain Enter is a newline, Ctrl/Cmd+Enter still sends.
        assert!(!sends_on_enter(false, false, false, false, false));
        assert!(sends_on_enter(false, false, true, false, false));
        assert!(sends_on_enter(false, false, false, true, false));
        // IME composition and Shift never submit.
        assert!(!sends_on_enter(true, false, false, false, true));
        assert!(!sends_on_enter(false, true, true, true, false));
    }
}

#[cfg(test)]
mod attachment_tests {
    use super::*;

    #[test]
    fn images_pdfs_and_text_files_are_accepted() {
        assert!(attachment_accepted("image/png", "pixel.png"));
        assert!(attachment_accepted("application/pdf", "brief.pdf"));
        assert!(attachment_accepted("text/plain", "notes.txt"));
        assert!(attachment_accepted("text/markdown", "README.md"));
        // Browsers sometimes report an empty or octet-stream type for code
        // files; the extension decides.
        assert!(attachment_accepted("", "main.rs"));
        assert!(attachment_accepted("application/octet-stream", "notes.md"));
    }

    #[test]
    fn binaries_and_unknown_extensions_are_refused() {
        assert!(!attachment_accepted("application/x-msdownload", "setup.exe"));
        assert!(!attachment_accepted(
            "application/octet-stream",
            "archive.zip"
        ));
        assert!(!attachment_accepted("", "binary"));
    }

    #[test]
    fn only_images_contribute_previews() {
        let image = UiAttachment {
            id: 1,
            name: "pixel.png".to_owned(),
            media_type: "image/png".to_owned(),
            data: String::new(),
            preview: "data:image/png;base64,AAAA".to_owned(),
        };
        let text = UiAttachment {
            id: 2,
            name: "notes.txt".to_owned(),
            media_type: "text/plain".to_owned(),
            data: String::new(),
            preview: String::new(),
        };
        assert_eq!(
            attachment_previews(&[image, text]),
            vec!["data:image/png;base64,AAAA".to_owned()]
        );
    }

    #[test]
    fn chips_label_the_file_kind() {
        assert_eq!(attachment_kind("application/pdf", "a.pdf"), "PDF");
        assert_eq!(attachment_kind("text/plain", "a.txt"), "TXT");
        assert_eq!(attachment_kind("image/jpeg", "a.jpg"), "IMG");
    }
}

#[cfg(test)]
mod session_search_tests {
    use super::*;

    #[test]
    fn search_matches_title_id_and_model() {
        let session = SessionSummary {
            id: "ses_01a2".to_owned(),
            title: Some("Release notes".to_owned()),
            created_at: "2026-12-08T10:00:00Z".to_owned(),
            model: "deepseek-flash".to_owned(),
            turns: 2,
        };
        assert!(session_matches(&session, "release"));
        assert!(session_matches(&session, "ses_01"));
        assert!(session_matches(&session, "flash"));
        assert!(!session_matches(&session, "zzz"));
    }
}

#[cfg(test)]
mod queue_persist_tests {
    use super::*;

    #[test]
    fn a_queued_turn_round_trips_through_the_persisted_shape() {
        let turn = QueuedTurn {
            id: 1,
            text: "follow-up".to_owned(),
            preset: "plan".to_owned(),
            access: "auto_review".to_owned(),
            attachments: vec![
                UiAttachment {
                    id: 1,
                    name: "pixel.png".to_owned(),
                    media_type: "image/png".to_owned(),
                    data: "AAAA".to_owned(),
                    preview: "data:image/png;base64,AAAA".to_owned(),
                },
                UiAttachment {
                    id: 2,
                    name: "notes.txt".to_owned(),
                    media_type: "text/plain".to_owned(),
                    data: "aGk=".to_owned(),
                    preview: String::new(),
                },
            ],
        };
        let value = queued_turn_value(&turn);
        let back = queued_turn_from_value(&value, 7).expect("turn");
        assert_eq!(back.id, 7);
        assert_eq!(back.text, "follow-up");
        assert_eq!(back.preset, "plan");
        assert_eq!(back.access, "auto_review");
        assert_eq!(back.attachments.len(), 2);
        assert_eq!(back.attachments[0].preview, "data:image/png;base64,AAAA");
        assert!(back.attachments[1].preview.is_empty());
    }

    #[test]
    fn empty_and_unknown_fields_fall_back_to_defaults() {
        assert!(queued_turn_from_value(&serde_json::json!({"prompt": "  "}), 1).is_none());
        let back = queued_turn_from_value(
            &serde_json::json!({"prompt": "x", "preset": "nope", "access": "nope"}),
            1,
        )
        .expect("turn");
        assert_eq!(back.preset, "coding");
        assert_eq!(back.access, "workspace_write");
    }
}

#[cfg(test)]
mod store_tests {
    use super::*;

    #[test]
    fn store_keys_are_namespaced_by_plugin() {
        assert_eq!(
            store_storage_key("ui-kit", "panel").as_deref(),
            Some("dshr.store.ui-kit.panel")
        );
        // A scope suffix is part of the runtime's key, not of the namespace.
        assert_eq!(
            store_storage_key("ui-kit", "panel:session-1").as_deref(),
            Some("dshr.store.ui-kit.panel:session-1")
        );
    }

    #[test]
    fn empty_or_oversized_store_names_are_refused() {
        assert!(store_storage_key("", "panel").is_none());
        assert!(store_storage_key("ui-kit", "").is_none());
        let long_key = "k".repeat(STORE_KEY_LIMIT + 1);
        assert!(store_storage_key("ui-kit", &long_key).is_none());
        let long_plugin = "p".repeat(STORE_PLUGIN_LIMIT + 1);
        assert!(store_storage_key(&long_plugin, "panel").is_none());
        // Control characters would let a key forge another line/document.
        assert!(store_storage_key("ui-kit", "pan\nel").is_none());
    }

    #[test]
    fn store_values_above_the_cap_are_refused() {
        let oversized = "x".repeat(STORE_VALUE_LIMIT + 1);
        assert_eq!(
            store_write("ui-kit", "panel", &oversized),
            Err("store value is too large")
        );
    }
}
