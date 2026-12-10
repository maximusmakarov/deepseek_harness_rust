//! Config-form documents behind the Cordis `configForms` service.
//!
//! Extracted from the server root (W2): the store, the revision fence and the
//! cross-process writer lock are cohesive, and the HTTP handlers only need
//! `AppState` + service auth.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

use crate::{AppState, authorize_service};

/// C5.6a: the settings store behind `configForms`.
///
/// One JSON document per entry under `<home>/cordis/config-forms/<entry>.json`
/// (the directory plugin host halves already use), served with a numeric
/// revision so a stale form cannot overwrite a newer one.
/// Percent-encode one config-form entry the way `encodeURIComponent` does in
/// the sidecar and the web shell, so every writer addresses the same file.
///
/// Entry ids are plugin ids and may be scoped (`@scope/name`); the old
/// `[A-Za-z0-9._:-]` allowlist rejected them while the sidecar stored them under
/// an encoded name, so the browser relay could never reach the host half's
/// document. Encoding the whole id keeps `/` and `@` inside one safe filename
/// and makes traversal impossible without rejecting legitimate ids.
fn config_form_file_name(name: &str) -> Option<String> {
    if name.is_empty()
        || name.len() > 256
        || name.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return None;
    }
    let mut encoded = String::with_capacity(name.len());
    for byte in name.bytes() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if keep {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    Some(format!("{encoded}.json"))
}

fn config_form_path(state: &AppState, entry: &str) -> Option<std::path::PathBuf> {
    let file = config_form_file_name(entry)?;
    Some(
        state
            .config
            .home
            .join("cordis")
            .join("config-forms")
            .join(file),
    )
}

fn read_config_form_document(path: &std::path::Path) -> (Value, u64) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return (json!({}), 0);
    };
    let Ok(value) = serde_json::from_str::<Value>(&text) else {
        return (json!({}), 0);
    };
    // Host halves write `{value, revision}`; a bare object is a legacy form.
    if value.get("value").is_some() {
        // Older sidecars persisted the revision as a string; accept both so an
        // existing document keeps its fence instead of resetting to zero.
        let revision = value["revision"]
            .as_u64()
            .or_else(|| {
                value["revision"]
                    .as_str()
                    .and_then(|text| text.parse().ok())
            })
            .unwrap_or(0);
        (value["value"].clone(), revision)
    } else {
        (value, 0)
    }
}

fn config_form_snapshot(value: &Value, revision: u64) -> Value {
    json!({
        "status": "ready",
        "value": value,
        "base": {},
        "user": value,
        "revision": revision,
        "writable": true,
    })
}

fn write_config_form_document(
    path: &std::path::Path,
    value: &Value,
    revision: u64,
) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let document = json!({"value": value, "revision": revision});
    let temporary = path.with_extension("json.tmp");
    std::fs::write(
        &temporary,
        serde_json::to_vec_pretty(&document).unwrap_or_default(),
    )?;
    std::fs::rename(temporary, path)
}

pub(crate) async fn read_config_form(
    State(state): State<AppState>,
    Path(entry): Path<String>,
    headers: HeaderMap,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    let path = config_form_path(&state, &entry).ok_or(StatusCode::NOT_FOUND)?;
    let (value, revision) = read_config_form_document(&path);
    Ok(Json(config_form_snapshot(&value, revision)))
}

#[derive(Debug, Deserialize)]
pub(crate) struct ConfigFormMutate {
    #[serde(default)]
    ops: Vec<ConfigFormOp>,
    #[serde(default)]
    expected_revision: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ConfigFormOp {
    op: String,
    path: Value,
    #[serde(default)]
    value: Value,
}

fn config_form_segments(path: &Value) -> Option<Vec<String>> {
    let segments: Vec<String> = match path {
        Value::String(path) => path
            .split('.')
            .filter(|segment| !segment.is_empty())
            .map(str::to_owned)
            .collect(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part.as_str().map(str::to_owned))
            .collect(),
        _ => return None,
    };
    (!segments.is_empty()).then_some(segments)
}

fn apply_config_form_ops(value: &mut Value, ops: &[ConfigFormOp]) -> bool {
    for operation in ops {
        let Some(segments) = config_form_segments(&operation.path) else {
            return false;
        };
        let mut cursor = &mut *value;
        for segment in &segments[..segments.len() - 1] {
            if !cursor.is_object() {
                *cursor = json!({});
            }
            let Some(object) = cursor.as_object_mut() else {
                return false;
            };
            cursor = object.entry(segment.clone()).or_insert_with(|| json!({}));
        }
        let Some(last) = segments.last() else {
            return false;
        };
        match operation.op.as_str() {
            "set" => {
                if !cursor.is_object() {
                    *cursor = json!({});
                }
                let Some(object) = cursor.as_object_mut() else {
                    return false;
                };
                object.insert(last.clone(), operation.value.clone());
            }
            "unset" => {
                if let Some(object) = cursor.as_object_mut() {
                    object.remove(last);
                }
            }
            _ => return false,
        }
    }
    true
}

/// Guard for the cross-process config-form writer lock (`<file>.lock`).
///
/// The sidecar host half and the server relay are two writers of one document;
/// without a shared lock a read-modify-write pair can lose an update even with
/// the revision field. The lock is a `create_new` sentinel: a contender waits,
/// then gives up with `503` rather than overwriting. A crashed writer leaves a
/// stale lock, which is an operator concern — age cannot distinguish a crash
/// from a paused writer, so the file is never removed automatically.
struct ConfigFormLock {
    path: std::path::PathBuf,
}

impl Drop for ConfigFormLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

async fn acquire_config_form_lock(path: &std::path::Path) -> Result<ConfigFormLock, StatusCode> {
    let lock_path = path.with_extension("json.lock");
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    }
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(mut file) => {
                use std::io::Write as _;
                let _ = write!(file, "{}", std::process::id());
                return Ok(ConfigFormLock { path: lock_path });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if Instant::now() >= deadline {
                    return Err(StatusCode::SERVICE_UNAVAILABLE);
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Err(_) => return Err(StatusCode::INTERNAL_SERVER_ERROR),
        }
    }
}

pub(crate) async fn mutate_config_form(
    State(state): State<AppState>,
    Path(entry): Path<String>,
    headers: HeaderMap,
    Json(body): Json<ConfigFormMutate>,
) -> Result<Json<Value>, StatusCode> {
    authorize_service(&state, &headers)?;
    let path = config_form_path(&state, &entry).ok_or(StatusCode::NOT_FOUND)?;
    // Read-modify-write must be serialized against the sidecar's direct write.
    let _lock = acquire_config_form_lock(&path).await?;
    let (mut value, revision) = read_config_form_document(&path);
    if let Some(expected) = body.expected_revision
        && expected != revision
    {
        return Err(StatusCode::CONFLICT);
    }
    if !apply_config_form_ops(&mut value, &body.ops) {
        return Err(StatusCode::BAD_REQUEST);
    }
    let next = revision.saturating_add(1);
    write_config_form_document(&path, &value, next)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(config_form_snapshot(&value, next)))
}
