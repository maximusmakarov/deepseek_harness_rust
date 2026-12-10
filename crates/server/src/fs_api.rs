//! Read-only filesystem endpoints for the shell (`openFile`, project tree).
//!
//! Extracted from the server root (W2): both are workspace/loopback-confined
//! and need only `AppState` + auth.

use std::collections::HashMap;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use serde_json::{Value, json};

use crate::{AppState, authorize};

/// Immediate subdirectories of `path`, for the project-folder tree. Local
/// only: exposing the filesystem over a LAN bind would leak the host layout.
pub(crate) async fn list_dirs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    if !state.config.bind.ip().is_loopback() {
        return Err(StatusCode::FORBIDDEN);
    }
    let requested = query.get("path").map(String::as_str).unwrap_or("/");
    let folder = if requested == "~" {
        std::env::var_os("HOME")
            .map(std::path::PathBuf::from)
            .ok_or(StatusCode::BAD_REQUEST)?
    } else {
        std::path::PathBuf::from(requested)
    };
    if !folder.is_absolute() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let folder = tokio::fs::canonicalize(&folder)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if !folder.is_dir() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let mut entries = Vec::new();
    let mut reader = tokio::fs::read_dir(&folder)
        .await
        .map_err(|_| StatusCode::FORBIDDEN)?;
    while let Some(entry) = reader
        .next_entry()
        .await
        .map_err(|_| StatusCode::FORBIDDEN)?
    {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        entries.push(json!({
            "name": entry.file_name().to_string_lossy(),
            "path": path.display().to_string(),
        }));
    }
    entries.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .cmp(&b["name"].as_str().unwrap_or_default().to_ascii_lowercase())
    });
    entries.truncate(500);
    Ok(Json(json!({
        "path": folder.display().to_string(),
        "entries": entries,
    })))
}

/// One workspace file for the shell's file inspector (`openFile` owner callback).
///
/// Read-only, workspace-confined (after canonicalization), capped at 64 KiB so a
/// plugin cannot use `openFile` to pull an unbounded payload into the UI.
pub(crate) async fn workspace_file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<Value>, StatusCode> {
    authorize(&state, &headers, None)?;
    let requested = query
        .get("path")
        .map(String::as_str)
        .map(str::trim)
        .unwrap_or_default();
    if requested.is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let candidate = std::path::Path::new(requested);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        state.config.workspace.join(candidate)
    };
    let root = tokio::fs::canonicalize(&state.config.workspace)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let path = tokio::fs::canonicalize(&joined)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if !path.starts_with(&root) {
        return Err(StatusCode::FORBIDDEN);
    }
    let metadata = tokio::fs::metadata(&path)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if !metadata.is_file() {
        return Err(StatusCode::BAD_REQUEST);
    }
    let limit = 64 * 1024usize;
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let truncated = bytes.len() > limit;
    let content = String::from_utf8_lossy(&bytes[..bytes.len().min(limit)]).to_string();
    let relative = path.strip_prefix(&root).unwrap_or(&path);
    Ok(Json(json!({
        "path": relative.to_string_lossy(),
        "content": content,
        "truncated": truncated,
    })))
}
