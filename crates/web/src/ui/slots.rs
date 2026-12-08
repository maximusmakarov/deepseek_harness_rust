//! Slot and frame plumbing for the shell.
//!
//! Client-half registrations, frame tokens, the iframe seats (`SlotFrame`,
//! `NestedSeat`, `ChainHost`) and the region mounters. Moved out of the shell
//! state module; classes, tokens and slot names are unchanged.

use std::collections::BTreeMap;

use leptos::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;

use crate::ui::chat::ChatNode;
use crate::ui::net::get_json;
use crate::{ClientHalfInfo, ClientsResponse, LivePlugin, PluginStatusResponse};

/// One slot registered by a plugin's client half.
///
/// A registration is rendered by its own iframe placed in the shell region the
/// slot name maps to (`region` comes from the bridge's DSH slot vocabulary
/// table). That is what lets a slot appear in the sidebar, a settings dialog or
/// under a message instead of as a tab inside one plugin panel.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ClientSlot {
    pub(crate) plugin: String,
    pub(crate) name: String,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) order: i64,
    pub(crate) region: String,
    /// Reference slot kind (`single`/`list`/`keyed`/`chain`/`hoc`).
    pub(crate) kind: String,
    /// Shadowing priority (lower renders) and the keyed registration key.
    pub(crate) priority: i64,
    pub(crate) key: String,
    /// Child slot keys the entry declared; they mount through the parent anchor.
    pub(crate) children: Vec<String>,
}

/// One nested-slot anchor reported by a parent frame (`renderSlot` child).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SlotAnchor {
    pub(crate) id: String,
    pub(crate) host: String,
    pub(crate) slot: String,
    pub(crate) owner_props: String,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

/// Reference chain slot election state: candidates in render order, the index of
/// the frame currently mounted (the owner-renderer mounts ONE at a time), and
/// whether that frame won the election. `generation` re-elects when the owner
/// share changes (session switch, node data).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ChainInstance {
    pub(crate) candidates: Vec<ClientSlot>,
    pub(crate) occurrence: String,
    pub(crate) token: String,
    pub(crate) index: usize,
    pub(crate) winner: bool,
    pub(crate) generation: String,
}

/// Shell state shared by slot-frame components through the Leptos context.
#[derive(Clone, Copy)]
pub(crate) struct UiState {
    pub(crate) slots: RwSignal<Vec<ClientSlot>>,
    pub(crate) token: RwSignal<String>,
    pub(crate) theme: RwSignal<String>,
    pub(crate) versions: RwSignal<BTreeMap<String, u32>>,
    /// Nested-slot anchors, keyed by the parent frame token.
    pub(crate) anchors: RwSignal<BTreeMap<String, Vec<SlotAnchor>>>,
    /// Chain election state, keyed by `<slot>|<occurrence>`.
    pub(crate) chains: RwSignal<BTreeMap<String, ChainInstance>>,
    /// Frame token -> error message for renderers whose frame crashed. A failed
    /// keyed-cell winner yields to the shell's built-in renderer (C5.2).
    pub(crate) renderer_errors: RwSignal<BTreeMap<String, String>>,
    /// Nested child frames: frame token -> (parent frame token, anchor id), so a
    /// child's measured height can be reserved in the parent's layout.
    pub(crate) nested: RwSignal<BTreeMap<String, (String, String)>>,
    /// Chat-view nodes (the conversation the shell projects for chat slots).
    pub(crate) nodes: RwSignal<Vec<ChatNode>>,
    /// Sidebar status line; the message copy action reports success there.
    pub(crate) status: RwSignal<String>,
}

/// Child slot keys declared by some registration: those mount through their
/// parent entry's anchor, never flatly in the shell region.
pub(crate) fn child_slot_keys(slots: &[ClientSlot]) -> std::collections::BTreeSet<String> {
    slots
        .iter()
        .flat_map(|slot| slot.children.iter().cloned())
        .collect()
}

/// Candidate order for a chain slot: lowest priority first, then explicit order,
/// then plugin/registration id (stable across registry messages).
pub(crate) fn chain_candidates(slots: &[ClientSlot], name: &str) -> Vec<ClientSlot> {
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

pub(crate) fn encode(value: &str) -> String {
    js_sys::encode_uri_component(value)
        .as_string()
        .unwrap_or_default()
}

/// FNV-1a over a registration identity: frame tokens stay ASCII and short while
/// plugin names (`@scope/pkg`) and arbitrary slot ids never leak into the DOM id
/// or the `frame` query parameter.
pub(crate) fn token_hash(input: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    format!("{hash:016x}")
}

pub(crate) fn sanitize_id(text: &str) -> String {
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
pub(crate) fn frame_dom_id(token: &str) -> String {
    format!("frame-{}", sanitize_id(token))
}

pub(crate) fn registry_token(plugin: &str) -> String {
    format!("registry:{}", token_hash(plugin))
}

/// Token of one rendered slot occurrence:
/// `slot:<region>:<registration hash>:<occurrence>`.
pub(crate) fn slot_token(slot: &ClientSlot, occurrence: &str) -> String {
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

pub(crate) fn frame_for_token(token: &str) -> Option<web_sys::HtmlIFrameElement> {
    web_sys::window()?
        .document()?
        .get_element_by_id(&frame_dom_id(token))?
        .dyn_into::<web_sys::HtmlIFrameElement>()
        .ok()
}

pub(crate) fn post_message(target: &web_sys::Window, kind: &str, fields: &[(&str, &str)]) {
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
pub(crate) fn post_to_token(token: &str, kind: &str, fields: &[(&str, &str)]) {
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
pub(crate) fn post_action_result(source: Option<js_sys::Object>, id: &str, ok: bool, error: &str) {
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
pub(crate) fn post_config_snapshot(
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
pub(crate) const STORE_VALUE_LIMIT: usize = 64 * 1024;
/// Length limits of the two namespaced key parts.
pub(crate) const STORE_PLUGIN_LIMIT: usize = 128;
pub(crate) const STORE_KEY_LIMIT: usize = 256;

/// C5.6b-style page-storage key for one slot store (C3.2), or `None` when the
/// names cannot be stored safely.
pub(crate) fn store_storage_key(plugin: &str, key: &str) -> Option<String> {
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

pub(crate) fn store_read(plugin: &str, key: &str) -> Option<String> {
    let name = store_storage_key(plugin, key)?;
    web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(&name).ok().flatten())
}

pub(crate) fn store_write(plugin: &str, key: &str, value: &str) -> Result<(), &'static str> {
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

pub(crate) fn store_remove(plugin: &str, key: &str) {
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
pub(crate) fn post_store_result(source: Option<js_sys::Object>, id: &str, value: Option<&str>, error: &str) {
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
pub(crate) fn push_theme_all(theme: &str) {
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
pub(crate) fn host_wide(collapsed: bool, width: i32) -> bool {
    !collapsed && width >= 200
}

pub(crate) fn push_host_state_all(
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
pub(crate) fn apply_frame_height(token: &str, height: f64) {
    let Some(frame) = frame_for_token(token) else {
        return;
    };
    let height = height.clamp(24.0, 640.0);
    let element: &web_sys::HtmlElement = frame.as_ref();
    let _ = element
        .style()
        .set_property("height", &format!("{height}px"));
}

pub(crate) fn field_of(value: &wasm_bindgen::JsValue, key: &str) -> String {
    js_sys::Reflect::get(value, &key.into())
        .ok()
        .and_then(|value| value.as_string())
        .unwrap_or_default()
}

pub(crate) fn number_of(value: &wasm_bindgen::JsValue, key: &str) -> f64 {
    js_sys::Reflect::get(value, &key.into())
        .ok()
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0)
}

/// One `anchor` bridge message (a child slot placeholder inside a parent frame).
pub(crate) fn read_anchor(data: &wasm_bindgen::JsValue) -> Option<SlotAnchor> {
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
pub(crate) fn read_strings(value: &wasm_bindgen::JsValue, key: &str) -> Vec<String> {
    let Ok(list) = js_sys::Reflect::get(value, &key.into()) else {
        return Vec::new();
    };
    let Ok(list) = list.dyn_into::<js_sys::Array>() else {
        return Vec::new();
    };
    list.iter().filter_map(|item| item.as_string()).collect()
}

/// Slots announced by a `slots` bridge message, ordered like the bridge does.
pub(crate) fn read_slots(data: &wasm_bindgen::JsValue, plugin: &str) -> Vec<ClientSlot> {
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
pub(crate) fn registry_order(clients: &[ClientHalfInfo]) -> Vec<String> {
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
pub(crate) fn SlotFrame(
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
pub(crate) fn NestedSeat(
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
pub(crate) fn ChainHost(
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
pub(crate) fn SlotRegion(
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
pub(crate) fn RegistryFrames(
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
pub(crate) fn PanelRegion(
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
pub(crate) fn apply_clients(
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
pub(crate) fn refresh_plugin_views(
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

