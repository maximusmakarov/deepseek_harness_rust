//! Plugin host-half HTTP and upgrade proxy.
//!
//! A Cordis host half registers plain Node routes on the sidecar's loopback
//! server; dshr exposes only paths present in the live allowlist, keeps the
//! browser origin/loopback boundary and tunnels upgraded sockets unchanged.

use std::time::Duration;

use axum::Json;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::AppState;

fn reserved_plugin_path(path: &str) -> bool {
    const RESERVED: [&str; 8] = [
        "/v1",
        "/dshr",
        "/openapi",
        "/manifest.webmanifest",
        "/style.css",
        "/icon-192.png",
        "/icon-512.png",
        "/",
    ];
    path.is_empty()
        || RESERVED
            .iter()
            .any(|prefix| path == *prefix || path.starts_with(&format!("{prefix}/")))
}

/// Rejects cross-site browser requests to plugin routes. Sandboxed frames send
/// `Origin: null`; same-origin pages send a loopback origin; non-browser clients
/// send no `Origin` at all. Anything else is a foreign page.
fn plugin_route_origin_allowed(headers: &HeaderMap) -> bool {
    let Some(origin) = headers
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
    else {
        return true;
    };
    if origin == "null" {
        return true;
    }
    ["http://127.0.0.1", "http://localhost", "http://[::1]"]
        .iter()
        .any(|prefix| origin == *prefix || origin.starts_with(&format!("{prefix}:")))
}

fn plugin_proxy_error(status: StatusCode, message: &str) -> Response {
    let body = Json(json!({ "ok": false, "error": message })).into_response();
    let mut response = body;
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        header::HeaderValue::from_static("*"),
    );
    response
}

fn with_plugin_cors(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::ACCESS_CONTROL_ALLOW_ORIGIN,
        header::HeaderValue::from_static("*"),
    );
    response
}

/// Tunnels one plugin upgrade (WebSocket or any other protocol) to its sidecar.
///
/// The upgraded socket is opaque to dshr: the sidecar's `registerUpgrade` handler
/// owns negotiation, so the proxy forwards the request head, replays the
/// upstream handshake response, then copies bytes in both directions. Allowlist
/// and loopback rules mirror the HTTP proxy; upgrades are exact-path only, like
/// the reference table.
async fn plugin_upgrade_proxy(state: AppState, mut request: Request) -> Response {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let path = request.uri().path().to_owned();
    let query = request
        .uri()
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    if reserved_plugin_path(&path) {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    }
    // Same browser-origin boundary as the HTTP proxy: without it any website
    // could open a WebSocket to a loopback plugin route (cross-site WebSocket
    // hijacking). Non-browser clients send no Origin and stay allowed.
    if !plugin_route_origin_allowed(request.headers()) {
        return plugin_proxy_error(StatusCode::FORBIDDEN, "cross-origin plugin request");
    }
    if !state.config.bind.ip().is_loopback() && !state.config.allow_plugin_routes_lan {
        return plugin_proxy_error(
            StatusCode::FORBIDDEN,
            "plugin routes are loopback-only; serve on 127.0.0.1 or pass --allow-lan-plugin-routes",
        );
    }
    let Some(manager) = state.config.plugins.as_ref() else {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    };
    let Some(target) = manager.http_upgrade(&path) else {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    };
    let Ok(mut upstream) = tokio::net::TcpStream::connect(("127.0.0.1", target.port)).await else {
        return plugin_proxy_error(StatusCode::BAD_GATEWAY, "sidecar unavailable");
    };

    // Forward the browser's request head; the sidecar token is the proxy's own
    // credential, never one the browser sent.
    let mut head = format!("{} {}{} HTTP/1.1\r\n", request.method(), path, query);
    for (name, value) in request.headers() {
        if name == header::HOST || name.as_str() == "x-dshr-sidecar-token" {
            continue;
        }
        let Ok(value) = value.to_str() else {
            continue;
        };
        head.push_str(name.as_str());
        head.push_str(": ");
        head.push_str(value);
        head.push_str("\r\n");
    }
    head.push_str("x-dshr-sidecar-token: ");
    head.push_str(&target.token);
    head.push_str("\r\n\r\n");
    if upstream.write_all(head.as_bytes()).await.is_err() {
        return plugin_proxy_error(StatusCode::BAD_GATEWAY, "sidecar write failed");
    }

    // Read the upstream handshake response head before upgrading the browser
    // side: the accept headers must reach the browser unchanged.
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(10);
    let head_end = loop {
        if let Some(end) = find_head_end(&buffer) {
            break end;
        }
        if buffer.len() > 16 * 1024 {
            return plugin_proxy_error(StatusCode::BAD_GATEWAY, "sidecar handshake too large");
        }
        match tokio::time::timeout_at(deadline, upstream.read(&mut chunk)).await {
            Ok(Ok(0)) => return plugin_proxy_error(StatusCode::BAD_GATEWAY, "sidecar closed"),
            Ok(Ok(read)) => buffer.extend_from_slice(&chunk[..read]),
            Ok(Err(_)) | Err(_) => {
                return plugin_proxy_error(StatusCode::BAD_GATEWAY, "sidecar handshake failed");
            }
        }
    };
    let Some((status, headers)) = parse_upgrade_head(&buffer[..head_end]) else {
        return plugin_proxy_error(StatusCode::BAD_GATEWAY, "invalid sidecar handshake");
    };
    if status != StatusCode::SWITCHING_PROTOCOLS.as_u16() {
        return plugin_proxy_error(
            StatusCode::BAD_GATEWAY,
            &format!("plugin refused the upgrade with status {status}"),
        );
    }
    let trailing = buffer[head_end..].to_vec();
    let on_upgrade = hyper::upgrade::on(&mut request);
    tokio::spawn(async move {
        let Ok(upgraded) = on_upgrade.await else {
            return;
        };
        let mut upgraded = hyper_util::rt::TokioIo::new(upgraded);
        if !trailing.is_empty() {
            let _ = upgraded.write_all(&trailing).await;
        }
        let _ = tokio::io::copy_bidirectional(&mut upgraded, &mut upstream).await;
    });

    let mut response = Response::new(axum::body::Body::empty());
    *response.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    for (name, value) in headers {
        response.headers_mut().append(name, value);
    }
    if !response.headers().contains_key(header::CONNECTION) {
        response.headers_mut().insert(
            header::CONNECTION,
            header::HeaderValue::from_static("upgrade"),
        );
    }
    if !response.headers().contains_key(header::UPGRADE) {
        response.headers_mut().insert(
            header::UPGRADE,
            header::HeaderValue::from_static("websocket"),
        );
    }
    response
}

fn find_head_end(buffer: &[u8]) -> Option<usize> {
    buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|index| index + 4)
}

fn parse_upgrade_head(
    head: &[u8],
) -> Option<(u16, Vec<(header::HeaderName, header::HeaderValue)>)> {
    let text = std::str::from_utf8(head).ok()?;
    let mut lines = text.split("\r\n");
    let code: u16 = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
    let headers: Vec<(header::HeaderName, header::HeaderValue)> = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            let name = header::HeaderName::from_bytes(name.trim().as_bytes()).ok()?;
            let value = header::HeaderValue::from_str(value.trim()).ok()?;
            Some((name, value))
        })
        .collect();
    Some((code, headers))
}

/// C1: proxy a plugin host-half HTTP route to its sidecar.
///
/// A Cordis host half registers plain Node `(req, res)` routes; the sidecar
/// serves them on loopback with a per-process token. dshr exposes only paths
/// present in the live allowlist (no wildcard), keeps the request/response size
/// bounded and adds permissive CORS because plugin frames have an opaque origin.
pub(crate) async fn plugin_http_proxy(State(state): State<AppState>, request: Request) -> Response {
    // `webServer.registerUpgrade`: a socket protocol owner. dshr tunnels the
    // upgraded connection to the sidecar, which owns negotiation.
    if request
        .headers()
        .get(header::UPGRADE)
        .is_some_and(|value| !value.is_empty())
    {
        return plugin_upgrade_proxy(state, request).await;
    }
    let method = request.method().clone();
    let path = request.uri().path().to_owned();
    if reserved_plugin_path(&path) {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    }
    // Plugin frames are sandboxed without `allow-same-origin`, so they cannot
    // carry the bearer token or a cookie; the boundary is the browser origin:
    // only an opaque origin (`Origin: null`, a sandboxed frame) or a loopback
    // page may drive plugin routes. Another website's page is rejected.
    if !plugin_route_origin_allowed(request.headers()) {
        return plugin_proxy_error(StatusCode::FORBIDDEN, "cross-origin plugin request");
    }
    // A non-loopback bind still needs the explicit opt-in: the cookie is sent by
    // the frame, but the route reaches the plugin's HTTP surface.
    if !state.config.bind.ip().is_loopback() && !state.config.allow_plugin_routes_lan {
        return plugin_proxy_error(
            StatusCode::FORBIDDEN,
            "plugin routes are loopback-only; serve on 127.0.0.1 or pass --allow-lan-plugin-routes",
        );
    }
    let Some(manager) = state.config.plugins.as_ref() else {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    };
    // The reference webServer has one fallback seat; a plugin may claim it for
    // every path dshr does not own (SPA-like routes). Reserved dshr paths never
    // reach the fallback because they are rejected above.
    let Some(target) = manager
        .http_route(&path)
        .or_else(|| manager.http_fallback())
    else {
        return plugin_proxy_error(StatusCode::NOT_FOUND, "not found");
    };
    // Browser CORS preflight for plugin routes that send JSON bodies.
    if method == axum::http::Method::OPTIONS {
        let mut response = StatusCode::NO_CONTENT.into_response();
        let headers = response.headers_mut();
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            header::HeaderValue::from_static("*"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            header::HeaderValue::from_static("GET, POST, PUT, PATCH, DELETE, OPTIONS"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            header::HeaderValue::from_static("content-type, accept"),
        );
        headers.insert(
            header::ACCESS_CONTROL_MAX_AGE,
            header::HeaderValue::from_static("600"),
        );
        return response;
    }
    let query = request
        .uri()
        .query()
        .map(|query| format!("?{query}"))
        .unwrap_or_default();
    let content_type = request.headers().get(header::CONTENT_TYPE).cloned();
    let accept = request.headers().get(header::ACCEPT).cloned();
    let body = match axum::body::to_bytes(request.into_body(), 1024 * 1024).await {
        Ok(body) => body,
        Err(_) => {
            return plugin_proxy_error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "plugin request body too large",
            );
        }
    };
    // Server-sent events must not be cut by the buffered-response timeout.
    let wants_stream = accept
        .as_ref()
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("text/event-stream"));
    let mut builder = reqwest::Client::builder().no_proxy();
    if !wants_stream {
        builder = builder.timeout(Duration::from_secs(15));
    }
    let client = match builder.build() {
        Ok(client) => client,
        Err(_) => return plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin proxy unavailable"),
    };
    let Ok(reqwest_method) = reqwest::Method::from_bytes(method.as_str().as_bytes()) else {
        return plugin_proxy_error(StatusCode::METHOD_NOT_ALLOWED, "method not allowed");
    };
    let url = format!("http://127.0.0.1:{}{path}{query}", target.port);
    let mut outgoing = client
        .request(reqwest_method, &url)
        .header("x-dshr-sidecar-token", &target.token);
    if let Some(value) = content_type {
        outgoing = outgoing.header("content-type", value.as_bytes());
    }
    if let Some(value) = accept {
        outgoing = outgoing.header("accept", value.as_bytes());
    }
    if !body.is_empty() {
        outgoing = outgoing.body(body);
    }
    let response = match outgoing.send().await {
        Ok(response) => response,
        Err(error) => {
            tracing::warn!(plugin = %target.plugin, path = %path, %error, "plugin route proxy failed");
            return plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin route failed");
        }
    };
    let status =
        StatusCode::from_u16(response.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_owned();
    let cache_control = response
        .headers()
        .get(reqwest::header::CACHE_CONTROL)
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned);
    // SSE (or any chunked body) is forwarded incrementally, so a plugin can push
    // events; ordinary responses keep the buffered path and its 8 MiB guard.
    let streamable = wants_stream
        || response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("text/event-stream"))
        || response
            .headers()
            .get(reqwest::header::CONTENT_LENGTH)
            .is_none();
    if streamable {
        let stream =
            futures_util::TryStreamExt::map_err(response.bytes_stream(), std::io::Error::other);
        let mut builder = Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, content_type)
            .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff")
            .header(header::CACHE_CONTROL, "no-store");
        if let Some(cache_control) = cache_control {
            builder = builder.header(header::CACHE_CONTROL, cache_control);
        }
        return builder
            .body(Body::from_stream(stream))
            .map(with_plugin_cors)
            .unwrap_or_else(|_| {
                plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin route failed")
            });
    }
    let bytes = match response.bytes().await {
        Ok(bytes) => bytes,
        Err(_) => return plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin route failed"),
    };
    if bytes.len() > 8 * 1024 * 1024 {
        return plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin response too large");
    }
    let mut builder = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    if let Some(cache_control) = cache_control {
        builder = builder.header(header::CACHE_CONTROL, cache_control);
    }
    builder
        .body(Body::from(bytes))
        .map(with_plugin_cors)
        .unwrap_or_else(|_| plugin_proxy_error(StatusCode::BAD_GATEWAY, "plugin route failed"))
}
