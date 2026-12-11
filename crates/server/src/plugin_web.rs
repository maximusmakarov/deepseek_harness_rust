//! Sandboxed client half of a plugin: the host page, its frame config, the
//! shared host-module runtime and the capability-gated asset route.
//!
//! Extracted from the server root (W2). The inline page is network-free; the
//! asset mode trades a short-lived read capability for a real module graph.

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use dshr_cordis::client::{FrameMode, FrameSpec, PageRuntime};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{AppState, authorize, percent_encode};

/// Time-limited read capability over a plugin's package files.
pub(crate) struct AssetGrant {
    pub(crate) plugin: String,
    pub(crate) expires: Instant,
}

#[derive(Debug, Deserialize, Default)]
pub(crate) struct ClientHostQuery {
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    token: Option<String>,
    /// Short-lived frame capability minted for a `nav=1` hand-off.
    #[serde(default)]
    cap: Option<String>,
    /// Set by the shell for real iframe navigations: the server then redirects
    /// the frame to a token-free URL with a capability instead of serving the
    /// page from a URL that carries the bearer token.
    #[serde(default)]
    nav: Option<String>,
    /// Opaque shell frame token echoed in every bridge message.
    #[serde(default)]
    frame: Option<String>,
    /// `registry` (default) or `slot`.
    #[serde(default)]
    mode: Option<String>,
    /// Slot name (DSH slot key) rendered by a slot frame.
    #[serde(default)]
    slot: Option<String>,
    /// Registration id rendered by a slot frame.
    #[serde(default)]
    id: Option<String>,
    /// URL-encoded JSON object handed to the slot render props.
    #[serde(default)]
    context: Option<String>,
    /// URL-encoded JSON object of shell render-site owner props (reference
    /// `renderSlot` owner share), passed through to the frame config.
    #[serde(default, rename = "ownerProps")]
    owner_props: Option<String>,
}

/// Maximum length of the URL-encoded JSON `context` a slot frame accepts.
const FRAME_CONTEXT_MAX_CHARS: usize = 4096;
/// Maximum length of the opaque frame token the shell echoes back.
const FRAME_TOKEN_MAX_CHARS: usize = 120;
/// Maximum length of a slot name or registration id.
const FRAME_NAME_MAX_CHARS: usize = 80;

fn host_query_error(message: impl Into<String>) -> (StatusCode, Json<Value>) {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "error": message.into() })),
    )
}

/// Validates the host-page query and builds the bridge's v1.2 frame config.
///
/// A missing `mode` means `registry` for backwards compatibility; slot frames
/// additionally need the slot name and registration id they render. `frame`,
/// `slot`, `id` and `context` are valid charset-wise whenever they are present
/// — a malformed shell URL should fail loudly instead of silently shrinking to
/// a registry frame. Only slot mode actually forwards the slot fields.
fn frame_spec(query: &ClientHostQuery) -> Result<FrameSpec, (StatusCode, Json<Value>)> {
    let mode = match query.mode.as_deref() {
        None => FrameMode::Registry,
        Some("registry") => FrameMode::Registry,
        Some("slot") => FrameMode::Slot,
        Some(other) => {
            return Err(host_query_error(format!(
                "invalid mode '{other}' (expected 'registry' or 'slot')"
            )));
        }
    };

    let frame = query.frame.as_deref().unwrap_or_default();
    if frame.chars().count() > FRAME_TOKEN_MAX_CHARS
        || !frame
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || "._:-".contains(ch))
    {
        return Err(host_query_error(format!("invalid frame token '{frame}'")));
    }

    let slot = query.slot.as_deref().unwrap_or_default();
    if !slot.is_empty()
        && (slot.chars().count() > FRAME_NAME_MAX_CHARS
            || !slot
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "._-".contains(ch)))
    {
        return Err(host_query_error(format!("invalid slot name '{slot}'")));
    }

    let id = query.id.as_deref().unwrap_or_default();
    if !id.is_empty()
        && (id.chars().count() > FRAME_NAME_MAX_CHARS
            || !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "._:-".contains(ch)))
    {
        return Err(host_query_error(format!("invalid registration id '{id}'")));
    }

    let context = query.context.as_deref().unwrap_or_default();
    let owner_props = query.owner_props.as_deref().unwrap_or_default();
    if !owner_props.is_empty() {
        if owner_props.chars().count() > FRAME_CONTEXT_MAX_CHARS {
            return Err(host_query_error(format!(
                "ownerProps is larger than {FRAME_CONTEXT_MAX_CHARS} characters"
            )));
        }
        if !matches!(
            serde_json::from_str::<Value>(owner_props),
            Ok(Value::Object(_))
        ) {
            return Err(host_query_error("ownerProps must be a JSON object"));
        }
    }
    if !context.is_empty() {
        if context.chars().count() > FRAME_CONTEXT_MAX_CHARS {
            return Err(host_query_error(format!(
                "context is larger than {FRAME_CONTEXT_MAX_CHARS} characters"
            )));
        }
        if !matches!(serde_json::from_str::<Value>(context), Ok(Value::Object(_))) {
            return Err(host_query_error("context must be a JSON object"));
        }
    }

    if mode == FrameMode::Slot {
        if slot.is_empty() {
            return Err(host_query_error("slot is required in slot mode"));
        }
        if id.is_empty() {
            return Err(host_query_error("id is required in slot mode"));
        }
    }

    let (slot, id, context) = if mode == FrameMode::Slot {
        (slot.to_owned(), id.to_owned(), context.to_owned())
    } else {
        (String::new(), String::new(), String::new())
    };
    Ok(FrameSpec {
        frame: frame.to_owned(),
        mode,
        slot,
        id,
        context,
        owner_props: owner_props.to_owned(),
        theme: match query.theme.as_deref() {
            Some("light") => "light".to_owned(),
            _ => "dark".to_owned(),
        },
    })
}

/// Publishes the internal bridge endpoint to Cordis sidecars (C1.1): the URL of
/// this server plus the per-run internal token. Sidecars read it lazily, so a
/// stale file from a previous run is overwritten on every start.
pub(crate) fn write_host_bridge(
    home: &std::path::Path,
    address: &SocketAddr,
    internal_token: &str,
) {
    let directory = home.join("cordis");
    if let Err(error) = std::fs::create_dir_all(&directory) {
        eprintln!("dshr: cordis bridge directory: {error}");
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(error) =
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
        {
            eprintln!("dshr: cordis bridge directory permissions: {error}");
        }
    }
    let payload = json!({
        "url": format!("http://{address}"),
        "token": internal_token,
    });
    let path = directory.join("host.json");
    let contents = serde_json::to_string(&payload).unwrap_or_default();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    match options.open(&path) {
        Ok(mut file) => {
            use std::io::Write;
            if let Err(error) = file.write_all(contents.as_bytes()) {
                eprintln!("dshr: cordis bridge write: {error}");
            }
        }
        Err(error) => eprintln!("dshr: cordis bridge open: {error}"),
    }
}

pub(crate) async fn shared_runtime(Path(file): Path<String>) -> Result<Response, StatusCode> {
    let expected = format!("react-{}.js", dshr_cordis::client::HOST_RUNTIME_VERSION);
    if file != expected {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok((
        [
            (
                header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            ),
            (header::CACHE_CONTROL, "public, max-age=31536000, immutable"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::HeaderName::from_static("cross-origin-resource-policy"),
                "cross-origin",
            ),
        ],
        shared_runtime_body(),
    )
        .into_response())
}

/// The concatenated host runtime (React UMD + ReactDOM UMD + our module-table
/// glue). Built once; the route serves the same bytes forever per version.
pub(crate) fn shared_runtime_body() -> &'static [u8] {
    static BODY: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    BODY.get_or_init(|| {
        let mut body = Vec::with_capacity(160 * 1024);
        body.extend_from_slice(include_bytes!(
            "../assets/runtime/react-18.3.1.production.min.js"
        ));
        body.push(b'\n');
        body.extend_from_slice(include_bytes!(
            "../assets/runtime/react-dom-18.3.1.production.min.js"
        ));
        body.push(b'\n');
        body.extend_from_slice(include_bytes!("../assets/runtime/bootstrap.js"));
        body.push(b'\n');
        // Partial, independently implemented design-system shim (C-lite).
        body.extend_from_slice(include_bytes!("../assets/runtime/primitives.js"));
        body.push(b'\n');
        body.extend_from_slice(include_bytes!("../assets/runtime/markdown.js"));
        body
    })
}

/// Short-lived capability for one host frame navigation. The bearer token stays
/// out of the frame's final URL, so the plugin cannot read it from
/// `location.search` and replay it against `/v1/*`.
const HOST_CAP_TTL: Duration = Duration::from_secs(120);

#[derive(Debug, Clone)]
pub(crate) struct HostGrant {
    plugin: String,
    expires: Instant,
}

pub(crate) fn grant_host(state: &AppState, plugin: &str) -> String {
    let capability = uuid::Uuid::new_v4().simple().to_string();
    let mut grants = state
        .host_caps
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let now = Instant::now();
    grants.retain(|_, grant| grant.expires > now);
    grants.insert(
        capability.clone(),
        HostGrant {
            plugin: plugin.to_owned(),
            expires: now + HOST_CAP_TTL,
        },
    );
    capability
}

pub(crate) fn host_capability_granted(state: &AppState, plugin: &str, capability: &str) -> bool {
    if capability.len() != 32 || !capability.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return false;
    }
    let mut grants = state
        .host_caps
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let now = Instant::now();
    grants.retain(|_, grant| grant.expires > now);
    grants
        .get(capability)
        .is_some_and(|grant| grant.plugin == plugin)
}

/// Serves the sandboxed host page that runs one client half.
///
/// Single-file bundles are inlined base64 into a network-free page. Bundles
/// with relative imports get a short-lived read capability and load their
/// module graph from the asset route instead. The query also carries the frame
/// config: a registry frame by default, or a slot frame bound to one
/// registration and its occurrence context.
pub(crate) async fn plugin_client_host(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    Query(query): Query<ClientHostQuery>,
    uri: axum::http::Uri,
) -> Result<Response, (StatusCode, Json<Value>)> {
    if let Some(cap) = query.cap.as_deref() {
        if !host_capability_granted(&state, &name, cap) {
            return Err((
                StatusCode::UNAUTHORIZED,
                Json(json!({ "error": "unauthorized" })),
            ));
        }
    } else {
        authorize(&state, &headers, query.token.as_deref())
            .map_err(|status| (status, Json(json!({ "error": "unauthorized" }))))?;
        // Real iframe navigations get a token-free URL: mint a short capability
        // and redirect, so the bearer token never appears in `location.search`
        // of the sandboxed frame.
        if query.nav.as_deref() == Some("1") {
            let capability = grant_host(&state, &name);
            let raw = uri.query().unwrap_or_default();
            let rest: Vec<&str> = raw
                .split('&')
                .filter(|part| {
                    !part.is_empty() && !part.starts_with("token=") && !part.starts_with("nav=")
                })
                .collect();
            let mut location = format!("{}?cap={capability}", uri.path());
            if !rest.is_empty() {
                location.push('&');
                location.push_str(&rest.join("&"));
            }
            return Ok(axum::response::Redirect::temporary(&location).into_response());
        }
    }
    let spec = frame_spec(&query)?;
    let manager = state.config.plugins.as_ref().ok_or_else(|| {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no plugin supervisor is attached to this server" })),
        )
    })?;
    let half = manager.client_half(&name).map_err(|_| {
        (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("plugin '{name}' has no client half") })),
        )
    })?;
    // Optional plugin-provided runtime script (`dsh.client.runtime`): raw JS that
    // runs before the bundle and may publish `window.__DSHR_MODULES__`. The host
    // page injects it as a classic script, so a `</script>` in it would escape the
    // element and execute outside the sandboxed frame contract.
    // One versioned artifact per page: a half that declares
    // `dsh.client.host_modules` gets the shared module table instead of shipping
    // its own copy. The URL is same-origin, so the frame CSP below opens exactly
    // the server origin for scripts and nothing else.
    let shared_runtime = if half.host_modules.is_empty() {
        None
    } else {
        Some(dshr_cordis::client::host_runtime_url())
    };
    let runtime = match half.runtime_path.as_ref() {
        Some(path) => {
            let metadata = tokio::fs::metadata(path).await.map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "failed to read the plugin runtime" })),
                )
            })?;
            if metadata.len() as usize > ASSET_MAX_BYTES {
                return Err((
                    StatusCode::PAYLOAD_TOO_LARGE,
                    Json(json!({ "error": "the plugin runtime is larger than 8 MiB" })),
                ));
            }
            let bytes = tokio::fs::read(path).await.map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "failed to read the plugin runtime" })),
                )
            })?;
            if contains_script_close(&bytes) {
                return Err((
                    StatusCode::BAD_REQUEST,
                    Json(json!({
                        "error": "the plugin runtime contains an unescaped </script>"
                    })),
                ));
            }
            Some(bytes)
        }
        None => None,
    };
    let (page, csp) = match half.bundle {
        dshr_cordis::client::BundleMode::Inline => {
            let bundle = tokio::fs::read(&half.path).await.map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": "failed to read the plugin bundle" })),
                )
            })?;
            (
                dshr_cordis::client::host_page(
                    &half,
                    &bundle,
                    &spec,
                    PageRuntime {
                        shared: shared_runtime.as_deref(),
                        plugin: runtime.as_deref(),
                    },
                ),
                client_host_csp(
                    &request_origin(&headers),
                    shared_runtime.is_some(),
                    !half.host_modules.is_empty(),
                    state.config.allow_unsafe_eval,
                ),
            )
        }
        dshr_cordis::client::BundleMode::Assets => {
            let capability = grant_assets(&state, &half.name);
            let base = format!(
                "/v1/plugins/{}/asset/{capability}",
                percent_encode(&half.name)
            );
            let origin = request_origin(&headers);
            (
                dshr_cordis::client::host_page_assets(
                    &half,
                    &base,
                    &spec,
                    PageRuntime {
                        shared: shared_runtime.as_deref(),
                        plugin: runtime.as_deref(),
                    },
                ),
                asset_host_csp(&origin, state.config.allow_unsafe_eval),
            )
        }
    };
    Ok((
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
            (header::CONTENT_SECURITY_POLICY, csp.as_str()),
            (
                header::HeaderName::from_static("x-frame-options"),
                "SAMEORIGIN",
            ),
        ],
        page,
    )
        .into_response())
}

/// The inline host page runs with an opaque origin and must stay network-free:
/// the bundle arrives base64-inlined and executes from a blob URL.
const CLIENT_HOST_CSP: &str = "default-src 'none'; script-src 'unsafe-inline' blob:; style-src 'unsafe-inline'; img-src data: blob:; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'";

/// CSP for an inline host page that opts into the shared host module table. The
/// only new permission is loading classic scripts from this server origin (the
/// versioned `/v1/runtime/react-<ver>.js` artifact); connect/img/style stay as
/// locked down as the network-free page, so no token or plugin data can leave.
fn client_host_csp(
    origin: &str,
    shared_runtime: bool,
    allow_connect: bool,
    allow_unsafe_eval: bool,
) -> String {
    if !shared_runtime && !allow_connect && !allow_unsafe_eval {
        return CLIENT_HOST_CSP.to_owned();
    }
    let mut script = String::from("'unsafe-inline' blob:");
    if shared_runtime {
        script.push(' ');
        script.push_str(origin);
    }
    if allow_unsafe_eval {
        // Opt-in only (`--allow-unsafe-eval`): eval-based legacy bundles. The
        // shell never gets this; only the sandboxed plugin frame.
        script.push_str(" 'unsafe-eval'");
    }
    // Real plugins fetch their own host-half routes (`ctx.inject(['webServer'])`).
    // Opening connect-src to the server origin is the C1 trade-off: no external
    // network, but the frame may reach same-origin plugin routes (like DSH does).
    let connect = if allow_connect { origin } else { "'none'" };
    format!(
        "default-src 'none'; script-src {script}; style-src 'unsafe-inline'; \
         img-src data: blob:; connect-src {connect}; base-uri 'none'; form-action 'none'; frame-ancestors 'self'"
    )
}

/// Case-insensitive search for a closing script tag in plugin-provided JS. The
/// runtime is injected as a raw classic script, so it must not be able to close
/// the element and escape into the rest of the host page.
fn contains_script_close(bytes: &[u8]) -> bool {
    const NEEDLE: &[u8] = b"</script";
    bytes.windows(NEEDLE.len()).any(|window| {
        window
            .iter()
            .zip(NEEDLE)
            .all(|(left, right)| left.eq_ignore_ascii_case(right))
    })
}

/// Capability TTL: long enough to open a panel, short enough to be useless if
/// it leaks into a log.
const ASSET_TTL: Duration = Duration::from_secs(3600);
const ASSET_MAX_BYTES: usize = 8 * 1024 * 1024;

pub(crate) fn grant_assets(state: &AppState, plugin: &str) -> String {
    let capability = uuid::Uuid::new_v4().simple().to_string();
    let mut grants = state
        .assets
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let now = Instant::now();
    grants.retain(|_, grant| grant.expires > now);
    grants.insert(
        capability.clone(),
        AssetGrant {
            plugin: plugin.to_owned(),
            expires: now + ASSET_TTL,
        },
    );
    capability
}

/// `http://<host>` of the request, used for the asset-mode CSP so the frame can
/// load its module graph from this server only.
pub(crate) fn request_origin(headers: &HeaderMap) -> String {
    let scheme = match headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
    {
        Some("https") => "https",
        _ => "http",
    };
    // The Host header is attacker-controlled and ends up inside the CSP, so a
    // strict charset is enforced; anything else falls back to loopback.
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    let valid = !host.is_empty()
        && host.len() <= 253
        && host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | ':' | '[' | ']'));
    if valid {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://127.0.0.1")
    }
}

pub(crate) fn asset_host_csp(origin: &str, allow_unsafe_eval: bool) -> String {
    let eval = if allow_unsafe_eval {
        " 'unsafe-eval'"
    } else {
        ""
    };
    format!(
        "default-src 'none'; script-src 'unsafe-inline' {origin}{eval}; style-src 'unsafe-inline' {origin}; \
         img-src {origin} data: blob:; font-src {origin}; connect-src {origin}; \
         media-src {origin}; base-uri 'none'; form-action 'none'; frame-ancestors 'self'"
    )
}

pub(crate) fn capability_granted(state: &AppState, plugin: &str, capability: &str) -> bool {
    if capability.len() != 32 || !capability.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return false;
    }
    let mut grants = state
        .assets
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let now = Instant::now();
    grants.retain(|_, grant| grant.expires > now);
    grants
        .get(capability)
        .is_some_and(|grant| grant.plugin == plugin)
}

fn asset_content_type(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
    {
        "js" | "mjs" | "cjs" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" | "map" => "application/json; charset=utf-8",
        "wasm" => "application/wasm",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// Serves one file of a plugin package under a capability derived from the host
/// page request. The iframe is sandboxed, so this is the only way for a
/// multi-file bundle to resolve `./chunk.js` without exposing the shell token.
pub(crate) async fn plugin_client_asset(
    State(state): State<AppState>,
    Path((name, capability, path)): Path<(String, String, String)>,
) -> Result<Response, StatusCode> {
    if !capability_granted(&state, &name, &capability) {
        return Err(StatusCode::FORBIDDEN);
    }
    let manager = state.config.plugins.as_ref().ok_or(StatusCode::NOT_FOUND)?;
    let half = manager
        .client_half(&name)
        .map_err(|_| StatusCode::NOT_FOUND)?;
    let file =
        dshr_cordis::client::resolve_asset(&half, &path).map_err(|_| StatusCode::NOT_FOUND)?;
    let metadata = tokio::fs::metadata(&file)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;
    if metadata.len() as usize > ASSET_MAX_BYTES {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let bytes = tokio::fs::read(&file)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok((
        [
            (header::CONTENT_TYPE, asset_content_type(&file)),
            (header::CACHE_CONTROL, "no-store"),
            (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (
                header::HeaderName::from_static("cross-origin-resource-policy"),
                "cross-origin",
            ),
        ],
        bytes,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use super::*;

    #[cfg(unix)]
    #[test]
    fn host_bridge_is_written_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("tempdir");
        let address: SocketAddr = "127.0.0.1:4317".parse().expect("addr");
        write_host_bridge(dir.path(), &address, "internal");
        let path = dir.path().join("cordis").join("host.json");
        let mode = std::fs::metadata(&path)
            .expect("metadata")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600, "{mode:o}");
        let directory = dir.path().join("cordis");
        let dir_mode = std::fs::metadata(&directory)
            .expect("dir metadata")
            .permissions()
            .mode();
        assert_eq!(dir_mode & 0o777, 0o700, "{dir_mode:o}");
    }
}
