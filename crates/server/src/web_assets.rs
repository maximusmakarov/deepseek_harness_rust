//! Embedded web shell: page, compiled wasm bundle, styles/icons and the
//! static API description.
//!
//! Extracted from the server root (W2). Assets are compiled into the binary, so
//! a fresh clone needs no separate build step to serve the UI.

use axum::extract::State;
use axum::http::header;
use axum::response::{Html, IntoResponse, Response};

use crate::AppState;

/// Defence in depth for the shell page: no external origin, frames only from
/// this server (plugin host pages), and wasm compilation allowed without
/// enabling eval.
///
/// `script-src` needs `'unsafe-inline'` because Trunk's bootstrap (the module
/// script that instantiates the wasm bundle) is inlined into `index.html`; the
/// alternative is a build-time hash of that snippet. Inline styles stay because
/// components set `style=` attributes.
const SHELL_CSP: &str = "default-src 'self'; \
    script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; \
    style-src 'self' 'unsafe-inline'; \
    img-src 'self' data: blob:; \
    font-src 'self' data:; \
    connect-src 'self'; \
    frame-src 'self'; \
    worker-src 'self' blob:; \
    object-src 'none'; \
    base-uri 'none'; \
    frame-ancestors 'none'; \
    form-action 'self'";

fn shell_headers() -> [(header::HeaderName, &'static str); 3] {
    [
        (header::CONTENT_SECURITY_POLICY, SHELL_CSP),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
    ]
}

pub(crate) async fn index(State(state): State<AppState>) -> Response {
    let mut response = Html(include_str!("../../web/dist/index.html")).into_response();
    for (name, value) in shell_headers() {
        response
            .headers_mut()
            .insert(name, axum::http::HeaderValue::from_static(value));
    }
    if state.config.bind.ip().is_loopback()
        && let Ok(cookie) = axum::http::HeaderValue::from_str(&format!(
            "dshr_session={}; Path=/; HttpOnly; SameSite=Strict",
            state.session_cookie
        ))
    {
        response.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    response
}

pub(crate) async fn web_js() -> Response {
    (
        [
            (
                header::CONTENT_TYPE,
                "application/javascript; charset=utf-8",
            ),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        include_bytes!("../../web/dist/dshr-web-ui.js").as_slice(),
    )
        .into_response()
}

pub(crate) async fn web_wasm() -> Response {
    (
        [(header::CONTENT_TYPE, "application/wasm")],
        include_bytes!("../../web/dist/dshr-web-ui_bg.wasm").as_slice(),
    )
        .into_response()
}

pub(crate) async fn openapi() -> Response {
    (
        [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
        include_str!("../ui/openapi.json"),
    )
        .into_response()
}

pub(crate) async fn manifest() -> Response {
    (
        [(
            header::CONTENT_TYPE,
            "application/manifest+json; charset=utf-8",
        )],
        include_str!("../ui/manifest.webmanifest"),
    )
        .into_response()
}

pub(crate) async fn icon_192() -> Response {
    (
        [(header::CONTENT_TYPE, "image/png")],
        include_bytes!("../ui/icon-192.png").as_slice(),
    )
        .into_response()
}

pub(crate) async fn icon_512() -> Response {
    (
        [(header::CONTENT_TYPE, "image/png")],
        include_bytes!("../ui/icon-512.png").as_slice(),
    )
        .into_response()
}

pub(crate) async fn style_css() -> Response {
    css(include_str!("../../web/dist/style.css"))
}

pub(crate) async fn tokens_css() -> Response {
    css(include_str!("../../web/dist/tokens.css"))
}

pub(crate) async fn layout_css() -> Response {
    css(include_str!("../../web/dist/layout.css"))
}

pub(crate) async fn chat_css() -> Response {
    css(include_str!("../../web/dist/chat.css"))
}

pub(crate) async fn composer_css() -> Response {
    css(include_str!("../../web/dist/composer.css"))
}

pub(crate) async fn settings_css() -> Response {
    css(include_str!("../../web/dist/settings.css"))
}

fn css(body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, "text/css; charset=utf-8")], body).into_response()
}
