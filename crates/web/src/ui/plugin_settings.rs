//! Generated settings pages for plugin namespaces (C5.6c).
//!
//! The sidecar owns the schema; this module resolves the schemastery JSON
//! (`{uid, refs}` graph, or a plain JSON schema a test plugin returns) into a
//! small field tree and renders it inside the Settings dialog. Saving sends one
//! shallow user-layer patch with the revision the page rendered, so a surface
//! that wrote meanwhile wins instead of being overwritten.
//!
//! Secrets are already stripped by the sidecar: a write-only field starts empty,
//! keeps its stored value when left empty, and only enters the patch when the
//! user types a new one.

use std::collections::BTreeMap;

use gloo_net::http::Request;
use leptos::prelude::*;
use serde::Deserialize;
use serde_json::{Map, Value};
use wasm_bindgen_futures::spawn_local;

use crate::ui::net::{get_json, with_auth};

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct SettingsNamespace {
    #[serde(default)]
    pub(crate) plugin: String,
    #[serde(default)]
    pub(crate) ns: String,
    #[serde(default, rename = "autoGenerate")]
    pub(crate) auto_generate: bool,
    #[serde(default)]
    pub(crate) schema: Value,
    #[serde(default)]
    pub(crate) value: Value,
    #[serde(default)]
    pub(crate) secrets: Vec<SecretPosition>,
    #[serde(default)]
    pub(crate) revision: u64,
    #[serde(default)]
    pub(crate) applies: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub(crate) struct SecretPosition {
    #[serde(default)]
    pub(crate) path: Vec<String>,
    #[serde(default)]
    pub(crate) set: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct NamespacesResponse {
    #[serde(default)]
    namespaces: Vec<NamespacesEntry>,
}

/// Server shape: the sidecar descriptor plus the plugin that owns it.
#[derive(Clone, Debug, Deserialize)]
struct NamespacesEntry {
    #[serde(default)]
    plugin: String,
    #[serde(default)]
    namespace: SettingsNamespace,
}

/// Server shape -> page shape: the plugin name travels next to the sidecar
/// descriptor, so the card can show its owner without a second lookup.
fn flatten_entries(response: NamespacesResponse) -> Vec<SettingsNamespace> {
    response
        .namespaces
        .into_iter()
        .map(|entry| {
            let mut namespace = entry.namespace;
            namespace.plugin = entry.plugin;
            namespace
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum FieldKind {
    Text,
    Number,
    Boolean,
    Choice(Vec<ChoiceOption>),
    /// Nested objects, arrays and unknown node types: edited as JSON text. The
    /// sidecar re-validates through the plugin's schema on save.
    Json,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ChoiceOption {
    pub(crate) label: String,
    pub(crate) value: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Field {
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) kind: FieldKind,
    pub(crate) secret: bool,
    pub(crate) secret_set: bool,
    pub(crate) disabled: bool,
}

/// Expands the `{uid, refs}` graph into an ordinary tree, so the field walker
/// never has to carry a reference table. Recursive/lazy schemas stop at a
/// bounded depth and fall back to `any` (rendered as JSON), which keeps a
/// hostile or self-referential schema from hanging the page.
fn expand(value: &Value, refs: Option<&Map<String, Value>>, depth: usize) -> Value {
    if depth > 8 {
        return serde_json::json!({"type": "any"});
    }
    let node = if let Some(id) = value.as_u64() {
        match refs.and_then(|refs| refs.get(&id.to_string())) {
            Some(target) => target,
            None => return serde_json::json!({"type": "any"}),
        }
    } else {
        value
    };
    let Some(object) = node.as_object() else {
        return serde_json::json!({"type": "any"});
    };
    let mut expanded = object.clone();
    for key in ["dict", "properties"] {
        if let Some(map) = object.get(key).and_then(Value::as_object) {
            let children: Map<String, Value> = map
                .iter()
                .map(|(name, child)| (name.clone(), expand(child, refs, depth + 1)))
                .collect();
            expanded.insert(key.to_owned(), Value::Object(children));
        }
    }
    if let Some(list) = object.get("list").and_then(Value::as_array) {
        let items: Vec<Value> = list
            .iter()
            .map(|child| expand(child, refs, depth + 1))
            .collect();
        expanded.insert("list".to_owned(), Value::Array(items));
    }
    if let Some(inner) = object.get("inner") {
        let inner = expand(inner, refs, depth + 1);
        expanded.insert("inner".to_owned(), inner);
    }
    Value::Object(expanded)
}

/// Root node of a descriptor schema: either the `refs` entry named by `uid`,
/// or the value itself when the plugin returned a plain JSON schema.
fn schema_root(schema: &Value) -> Value {
    let uid = schema.get("uid").and_then(Value::as_u64);
    let refs = schema.get("refs").and_then(Value::as_object);
    match (uid, refs) {
        (Some(uid), Some(refs)) => match refs.get(&uid.to_string()) {
            Some(root) => expand(root, Some(refs), 0),
            None => serde_json::json!({"type": "any"}),
        },
        _ => expand(schema, None, 0),
    }
}

fn choice_option(value: &Value) -> ChoiceOption {
    ChoiceOption {
        label: value
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| value.to_string()),
        value: value.clone(),
    }
}

fn field_kind(node: &Value) -> FieldKind {
    match node.get("type").and_then(Value::as_str) {
        Some("string") => FieldKind::Text,
        Some("number" | "natural" | "percent") => FieldKind::Number,
        Some("boolean") => FieldKind::Boolean,
        Some("const") => FieldKind::Choice(vec![choice_option(
            node.get("value").unwrap_or(&Value::Null),
        )]),
        Some("union") => {
            let options: Vec<ChoiceOption> = node
                .get("list")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter(|child| child.get("type").and_then(Value::as_str) == Some("const"))
                        .map(|child| choice_option(child.get("value").unwrap_or(&Value::Null)))
                        .collect()
                })
                .unwrap_or_default();
            if options.is_empty() {
                FieldKind::Json
            } else {
                FieldKind::Choice(options)
            }
        }
        _ => FieldKind::Json,
    }
}

fn meta<'a>(node: &'a Value, key: &str) -> Option<&'a Value> {
    node.get("meta").and_then(|meta| meta.get(key))
}

fn meta_text(node: &Value, key: &str) -> String {
    meta(node, key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// Top-level fields of a namespace schema, in the order the plugin declared
/// them. Hidden nodes are left out; their values still survive because a save
/// only sends changed fields.
pub(crate) fn parse_fields(namespace: &SettingsNamespace) -> Vec<Field> {
    let root = schema_root(&namespace.schema);
    let Some(dict) = root
        .get("dict")
        .or_else(|| root.get("properties"))
        .and_then(Value::as_object)
    else {
        return Vec::new();
    };
    dict.iter()
        .filter(|(_, node)| meta(node, "hidden").and_then(Value::as_bool) != Some(true))
        .map(|(name, node)| {
            let secret = meta(node, "role").and_then(Value::as_str) == Some("secret");
            let secret_set = secret
                && namespace
                    .secrets
                    .iter()
                    .any(|position| position.path.as_slice() == [name.as_str()] && position.set);
            Field {
                name: name.clone(),
                description: meta_text(node, "description"),
                kind: field_kind(node),
                secret,
                secret_set,
                disabled: meta(node, "disabled").and_then(Value::as_bool) == Some(true),
            }
        })
        .collect()
}

fn number_text(value: &Value) -> String {
    match value.as_f64() {
        Some(number) if number.fract() == 0.0 => format!("{}", number as i64),
        Some(number) => number.to_string(),
        None => String::new(),
    }
}

/// Draft value of one field: the form's own string representation. Choices are
/// stored as their JSON literal (quotes included), so the `<select>` option
/// values and `build_patch` agree without a second mapping table.
fn draft_of(kind: &FieldKind, value: &Value) -> String {
    match kind {
        FieldKind::Text => value.as_str().unwrap_or_default().to_owned(),
        FieldKind::Number => number_text(value),
        FieldKind::Boolean => value.as_bool().unwrap_or(false).to_string(),
        FieldKind::Choice(options) => options
            .iter()
            .find(|option| &option.value == value)
            .map(|option| option.value.to_string())
            .or_else(|| options.first().map(|option| option.value.to_string()))
            .unwrap_or_default(),
        FieldKind::Json => {
            if value.is_null() {
                String::new()
            } else {
                serde_json::to_string_pretty(value).unwrap_or_default()
            }
        }
    }
}

pub(crate) fn initial_drafts(namespace: &SettingsNamespace) -> BTreeMap<String, String> {
    parse_fields(namespace)
        .into_iter()
        .map(|field| {
            let value = namespace
                .value
                .get(field.name.as_str())
                .cloned()
                .unwrap_or(Value::Null);
            (field.name.clone(), draft_of(&field.kind, &value))
        })
        .collect()
}

/// One shallow patch of the fields the user actually changed. Untouched fields
/// are omitted, which is what keeps secret and hidden values (and nested JSON
/// groups holding them) from being wiped by a save.
pub(crate) fn build_patch(
    namespace: &SettingsNamespace,
    initial: &BTreeMap<String, String>,
    drafts: &BTreeMap<String, String>,
) -> Result<Value, String> {
    let mut patch = Map::new();
    for field in parse_fields(namespace) {
        let before = initial.get(&field.name).cloned().unwrap_or_default();
        let after = drafts.get(&field.name).cloned().unwrap_or_default();
        if before == after {
            continue;
        }
        let value = match &field.kind {
            FieldKind::Text => Value::String(after),
            FieldKind::Number => {
                let number: f64 = after
                    .trim()
                    .parse()
                    .map_err(|_| format!("'{}' is not a number", field.name))?;
                serde_json::json!(number)
            }
            FieldKind::Boolean => Value::Bool(after == "true"),
            FieldKind::Choice(_) | FieldKind::Json => serde_json::from_str(&after)
                .map_err(|error| format!("'{}' is not valid JSON: {error}", field.name))?,
        };
        patch.insert(field.name.clone(), value);
    }
    Ok(Value::Object(patch))
}

#[derive(Debug)]
enum SaveFailure {
    Conflict(u64),
    Message(String),
}

async fn save_settings(
    namespace: &SettingsNamespace,
    token: &str,
    patch: &Value,
) -> Result<SettingsNamespace, SaveFailure> {
    let body = serde_json::json!({
        "plugin": namespace.plugin,
        "ns": namespace.ns,
        "patch": patch,
        "revision": namespace.revision,
    });
    let request = with_auth(Request::post("/v1/plugin-settings"), token)
        .header("Content-Type", "application/json")
        .json(&body)
        .map_err(|error| SaveFailure::Message(error.to_string()))?;
    let response = request
        .send()
        .await
        .map_err(|error| SaveFailure::Message(error.to_string()))?;
    if response.status() == 409 {
        let value: Value = response.json().await.unwrap_or(Value::Null);
        return Err(SaveFailure::Conflict(
            value.get("revision").and_then(Value::as_u64).unwrap_or(0),
        ));
    }
    if !response.ok() {
        let text = response.text().await.unwrap_or_default();
        return Err(SaveFailure::Message(format!(
            "HTTP {}: {text}",
            response.status()
        )));
    }
    let value: Value = response
        .json()
        .await
        .map_err(|error| SaveFailure::Message(error.to_string()))?;
    serde_json::from_value(value.get("namespace").cloned().unwrap_or(Value::Null))
        .map_err(|error| SaveFailure::Message(error.to_string()))
}

/// Stable, HTML-id-safe token for one namespace: package names may carry
/// slashes and `@`, which are legal in an id attribute but noisy in a selector.
fn id_token(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '-'
            }
        })
        .collect()
}

fn update_draft(drafts: RwSignal<BTreeMap<String, String>>, name: String, value: String) {
    drafts.update(|map| {
        map.insert(name, value);
    });
}

fn field_view(
    field: Field,
    drafts: RwSignal<BTreeMap<String, String>>,
    prefix: String,
) -> AnyView {
    let id = format!("{prefix}-{}", field.name);
    // The machine name is the label in both spellings: a translated
    // description alone would hide which config key the field writes.
    let label = field.name.clone();
    let hint = (!field.description.is_empty()).then(|| field.description.clone());
    let hint = hint.map(|text| view! { <p class="tool">{text}</p> });
    let name = field.name.clone();
    let draft = move || drafts.get().get(&name).cloned().unwrap_or_default();

    if field.kind == FieldKind::Boolean {
        let name_change = field.name.clone();
        return view! {
            <div class="plugin-settings-field" data-field=field.name.clone()>
                <label class="plugin-settings-check">
                    <input
                        type="checkbox"
                        id=id
                        disabled=field.disabled
                        prop:checked=move || draft() == "true"
                        on:change=move |event| {
                            let checked = event_target_checked(&event);
                            update_draft(drafts, name_change.clone(), checked.to_string());
                        }
                    />
                    <span>{label}</span>
                </label>
                {hint}
            </div>
        }
        .into_any();
    }

    let control: AnyView = match field.kind.clone() {
        FieldKind::Text => {
            let name = field.name.clone();
            let placeholder = if field.secret_set {
                "saved secret — leave empty to keep".to_owned()
            } else {
                String::new()
            };
            view! {
                <input
                    type=if field.secret { "password" } else { "text" }
                    id=id.clone()
                    placeholder=placeholder
                    disabled=field.disabled
                    prop:value=draft
                    on:input=move |event| {
                        update_draft(drafts, name.clone(), event_target_value(&event));
                    }
                />
            }
            .into_any()
        }
        FieldKind::Number => {
            let name = field.name.clone();
            view! {
                <input
                    type="number"
                    id=id.clone()
                    disabled=field.disabled
                    prop:value=draft
                    on:input=move |event| {
                        update_draft(drafts, name.clone(), event_target_value(&event));
                    }
                />
            }
            .into_any()
        }
        FieldKind::Choice(options) => {
            let name = field.name.clone();
            view! {
                <select
                    id=id.clone()
                    disabled=field.disabled
                    prop:value=draft
                    on:change=move |event| {
                        update_draft(drafts, name.clone(), event_target_value(&event));
                    }
                >
                    {options
                        .iter()
                        .map(|option| {
                            let value = option.value.to_string();
                            let label = option.label.clone();
                            view! { <option value=value>{label}</option> }
                        })
                        .collect_view()}
                </select>
            }
            .into_any()
        }
        FieldKind::Boolean | FieldKind::Json => {
            let name = field.name.clone();
            view! {
                <textarea
                    id=id.clone()
                    class="plugin-settings-json"
                    rows="5"
                    disabled=field.disabled
                    prop:value=draft
                    on:input=move |event| {
                        update_draft(drafts, name.clone(), event_target_value(&event));
                    }
                ></textarea>
            }
            .into_any()
        }
    };

    view! {
        <div class="plugin-settings-field" data-field=field.name.clone()>
            <label for=id.clone()>{label}</label>
            {control}
            {hint}
        </div>
    }
    .into_any()
}

#[component]
fn NamespaceCard(namespace: SettingsNamespace, token: RwSignal<String>) -> impl IntoView {
    let ns_name = namespace.ns.clone();
    let ns_title = ns_name.clone();
    let plugin = namespace.plugin.clone();
    let applies = namespace.applies.clone();
    // A secret below the top level is not rendered as its own input: it lives
    // inside the JSON text of its group, so editing that group replaces it.
    let nested_secret = namespace
        .secrets
        .iter()
        .any(|position| position.path.len() > 1);
    let id_prefix = format!("plugin-setting-{}-{}", id_token(&plugin), id_token(&ns_name));
    let first_drafts = initial_drafts(&namespace);
    let initial = RwSignal::new(first_drafts.clone());
    let drafts = RwSignal::new(first_drafts);
    let current = RwSignal::new(namespace);
    let status = RwSignal::new(String::new());
    let fields = Memo::new(move |_| parse_fields(&current.get()));

    let on_save = move |_| {
        let namespace = current.get_untracked();
        let patch = match build_patch(
            &namespace,
            &initial.get_untracked(),
            &drafts.get_untracked(),
        ) {
            Ok(patch) => patch,
            Err(message) => {
                status.set(message);
                return;
            }
        };
        if patch.as_object().map(Map::is_empty).unwrap_or(true) {
            status.set("Nothing to save".to_owned());
            return;
        }
        let token = token.get_untracked();
        status.set("Saving…".to_owned());
        spawn_local(async move {
            match save_settings(&namespace, &token, &patch).await {
                Ok(updated) => {
                    let next = initial_drafts(&updated);
                    initial.set(next.clone());
                    drafts.set(next);
                    current.set(updated);
                    status.set("Saved".to_owned());
                }
                Err(SaveFailure::Conflict(revision)) => {
                    status.set(format!("Moved to revision {revision}; refresh and retry"));
                }
                Err(SaveFailure::Message(message)) => status.set(message),
            }
        });
    };

    view! {
        <section class="plugin-settings-card" data-namespace=ns_name.clone()>
            <header class="plugin-settings-head">
                <div>
                    <h5>{ns_title}</h5>
                    <p class="tool">{format!("{plugin} · {applies}")}</p>
                </div>
            </header>
            {nested_secret.then(|| view! {
                <p class="tool">"A secret field is nested inside a JSON group; editing that group replaces it."</p>
            })}
            <div class="plugin-settings-fields">
                <For
                    each=move || fields.get()
                    key=|field| field.name.clone()
                    children=move |field| field_view(field, drafts, id_prefix.clone())
                />
            </div>
            <div class="row">
                <button class="primary" on:click=on_save>"Save"</button>
                <span class="tool" data-testid="plugin-settings-status">{move || status.get()}</span>
            </div>
        </section>
    }
}

/// Generated pages for every namespace whose `autoGenerate` is on (a plugin
/// that brings its own page opts out with `configure({auto:false})`).
#[component]
pub(crate) fn PluginSettings(token: RwSignal<String>) -> impl IntoView {
    let namespaces = RwSignal::new(Vec::<SettingsNamespace>::new());
    let error = RwSignal::new(String::new());
    let loaded = RwSignal::new(false);

    let load = move || {
        let token = token.get_untracked();
        spawn_local(async move {
            match get_json::<NamespacesResponse>("/v1/plugin-settings", &token).await {
                Ok(response) => {
                    namespaces.set(flatten_entries(response));
                    error.set(String::new());
                }
                Err(message) => error.set(message),
            }
            loaded.set(true);
        });
    };

    Effect::new(move |_| {
        if loaded.get_untracked() {
            return;
        }
        load();
    });

    view! {
        <div class="plugin-settings" data-testid="plugin-settings">
            <div class="row">
                <button data-testid="plugin-settings-refresh" on:click=move |_| load()>"Refresh"</button>
            </div>
            <Show when=move || !error.get().is_empty()>
                <p class="tool plugin-settings-error">{move || error.get()}</p>
            </Show>
            <Show when=move || {
                loaded.get()
                    && error.get().is_empty()
                    && !namespaces.get().iter().any(|namespace| namespace.auto_generate)
            }>
                <p class="tool">"No plugin exposes a generated settings page."</p>
            </Show>
            <For
                each=move || {
                    namespaces
                        .get()
                        .into_iter()
                        .filter(|namespace| namespace.auto_generate)
                        .collect::<Vec<_>>()
                }
                key=|namespace| format!("{}:{}:{}", namespace.plugin, namespace.ns, namespace.revision)
                children=move |namespace| view! { <NamespaceCard namespace=namespace token=token /> }
            />
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn namespace(schema: Value, value: Value) -> SettingsNamespace {
        SettingsNamespace {
            plugin: "demo".into(),
            ns: "demo".into(),
            auto_generate: true,
            schema,
            value,
            secrets: Vec::new(),
            revision: 3,
            applies: "live".into(),
        }
    }

    fn schemastery(value: Value) -> Value {
        json!({
            "uid": 3,
            "refs": {
                "1": {"type": "object", "dict": {"level": 2, "retries": 4, "mode": 6}},
                "2": {"type": "string", "meta": {"description": "Log level"}},
                "4": {"type": "number", "meta": {"max": 5}},
                "6": {"type": "union", "list": [
                    {"type": "const", "value": "auto"},
                    {"type": "const", "value": "manual"},
                ]},
                "3": {"type": "object", "dict": {"level": 2, "retries": 4, "mode": 6},
                      "meta": {"default": {}}},
            },
            "value": value,
        })
    }

    #[test]
    fn resolves_the_schemastery_reference_graph() {
        let schema = schemastery(json!({}));
        let fields = parse_fields(&namespace(schema, json!({"level": "info"})));
        assert_eq!(
            fields
                .iter()
                .map(|field| field.name.as_str())
                .collect::<Vec<_>>(),
            ["level", "mode", "retries"]
        );
        assert_eq!(fields[0].kind, FieldKind::Text);
        assert_eq!(fields[0].description, "Log level");
        assert_eq!(fields[2].kind, FieldKind::Number);
        assert!(matches!(fields[1].kind, FieldKind::Choice(_)));
    }

    #[test]
    fn plain_json_schema_still_parses() {
        let schema = json!({
            "type": "object",
            "properties": {"enabled": {"type": "boolean"}},
        });
        let fields = parse_fields(&namespace(schema, json!({"enabled": true})));
        assert_eq!(fields[0].kind, FieldKind::Boolean);
    }

    #[test]
    fn saved_secrets_are_write_only() {
        let schema = json!({
            "type": "object",
            "properties": {"api_key": {"type": "string", "meta": {"role": "secret"}}},
        });
        let mut namespace = namespace(schema, json!({}));
        namespace.secrets = vec![SecretPosition {
            path: vec!["api_key".into()],
            set: true,
        }];
        let fields = parse_fields(&namespace);
        assert!(fields[0].secret);
        assert!(fields[0].secret_set);
        // Nothing is typed: the stored secret stays out of the patch.
        let initial = initial_drafts(&namespace);
        assert_eq!(initial["api_key"], "");
        let patch = build_patch(&namespace, &initial, &initial).expect("patch");
        assert!(patch.as_object().expect("object").is_empty());
    }

    #[test]
    fn build_patch_only_sends_changed_fields() {
        let schema = schemastery(json!({}));
        let namespace = namespace(
            schema,
            json!({"level": "info", "retries": 2, "mode": "auto"}),
        );
        let initial = initial_drafts(&namespace);
        let mut drafts = initial.clone();
        drafts.insert("level".into(), "debug".into());
        drafts.insert("retries".into(), "4".into());
        drafts.insert("mode".into(), "\"manual\"".into());
        let patch = build_patch(&namespace, &initial, &drafts).expect("patch");
        assert_eq!(patch["level"], json!("debug"));
        assert_eq!(patch["retries"], json!(4.0));
        assert_eq!(patch["mode"], json!("manual"));
        assert_eq!(patch.as_object().expect("object").len(), 3);

        let untouched = build_patch(&namespace, &initial, &initial).expect("patch");
        assert!(untouched.as_object().expect("object").is_empty());
    }

    #[test]
    fn malformed_numbers_and_json_are_rejected_before_saving() {
        let schema = schemastery(json!({}));
        let flat = namespace(
            schema,
            json!({"level": "info", "retries": 2, "mode": "auto"}),
        );
        let initial = initial_drafts(&flat);
        let mut drafts = initial.clone();
        drafts.insert("retries".into(), "many".into());
        assert!(build_patch(&flat, &initial, &drafts).is_err());

        let schema = json!({
            "type": "object",
            "properties": {"options": {"type": "object"}},
        });
        let nested = namespace(schema, json!({"options": {}}));
        let initial = initial_drafts(&nested);
        let mut drafts = initial.clone();
        drafts.insert("options".into(), "{oops".into());
        assert!(build_patch(&nested, &initial, &drafts).is_err());
    }

    #[test]
    fn server_wrapper_carries_the_plugin_name() {
        let response: NamespacesResponse = serde_json::from_value(json!({
            "namespaces": [{
                "plugin": "dsh-demo",
                "namespace": {"ns": "settings-demo", "revision": 2, "value": {"level": "info"}},
            }],
        }))
        .expect("response");
        let namespaces = flatten_entries(response);
        assert_eq!(namespaces.len(), 1);
        assert_eq!(namespaces[0].plugin, "dsh-demo");
        assert_eq!(namespaces[0].ns, "settings-demo");
        assert_eq!(namespaces[0].revision, 2);
    }
}
