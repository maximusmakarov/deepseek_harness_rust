//! Authentication, internal-token access and per-token rate limiting.
//!
//! Extracted from the server root (W2); the HTTP modules import the re-exported
//! `authorize`/`authorize_service`.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::AppState;

pub(crate) struct RateLimit {
    limit: u32,
    buckets: std::sync::Mutex<HashMap<u64, Bucket>>,
}

struct Bucket {
    window: Instant,
    count: u32,
}

impl RateLimit {
    pub(crate) fn new(limit: u32) -> Self {
        Self {
            limit,
            buckets: std::sync::Mutex::new(HashMap::new()),
        }
    }

    fn allow(&self, key: &str) -> bool {
        if self.limit == 0 {
            return true;
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        key.hash(&mut hasher);
        let key = hasher.finish();
        let now = Instant::now();
        let mut buckets = self
            .buckets
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        // Memory bound for the bucket map: drop expired windows first and, if
        // a burst of unique tokens still fills it, reset the map (rate limits
        // are a DoS guard, not an accounting ledger).
        const MAX_BUCKETS: usize = 4096;
        if buckets.len() > MAX_BUCKETS {
            let stale = Duration::from_secs(60);
            buckets.retain(|_, bucket| now.duration_since(bucket.window) < stale);
            if buckets.len() > MAX_BUCKETS {
                buckets.clear();
            }
        }
        let bucket = buckets.entry(key).or_insert(Bucket {
            window: now,
            count: 0,
        });
        if now.duration_since(bucket.window) >= Duration::from_secs(60) {
            bucket.window = now;
            bucket.count = 0;
        }
        if bucket.count >= self.limit {
            return false;
        }
        bucket.count += 1;
        true
    }
}

pub(crate) async fn rate_limit(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    if !path.starts_with("/v1/") || path == "/v1/health" || state.config.rate_limit_per_min == 0 {
        return next.run(request).await;
    }
    let headers = request.headers();
    let key = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .or_else(|| session_cookie(headers))
        .unwrap_or("anonymous");
    if state.rate_limit.allow(key) {
        next.run(request).await
    } else {
        (
            StatusCode::TOO_MANY_REQUESTS,
            [(header::RETRY_AFTER, "60")],
            Json(json!({"error": "rate limit exceeded"})),
        )
            .into_response()
    }
}

pub(crate) fn authorize_service(state: &AppState, headers: &HeaderMap) -> Result<(), StatusCode> {
    if state.config.internal_token.is_some() && internal_token_matches(state, headers).is_ok() {
        return Ok(());
    }
    authorize(state, headers, None)
}

pub(crate) fn internal_token_matches(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(), StatusCode> {
    let Some(expected) = state.config.internal_token.as_deref() else {
        return Err(StatusCode::NOT_FOUND);
    };
    let presented = headers
        .get("x-dshr-internal-token")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if presented.is_empty() || !constant_time_eq(presented.as_bytes(), expected.as_bytes()) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    Ok(())
}

fn session_cookie(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|cookies| {
            cookies.split(';').find_map(|cookie| {
                let (name, value) = cookie.trim().split_once('=')?;
                (name == "dshr_session").then_some(value)
            })
        })
}

pub(crate) fn authorize(
    state: &AppState,
    headers: &HeaderMap,
    query_token: Option<&str>,
) -> Result<(), StatusCode> {
    let header_token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let cookie_token = session_cookie(headers);
    let token_ok = [header_token, query_token]
        .into_iter()
        .flatten()
        .any(|presented| constant_time_eq(presented.as_bytes(), state.config.token.as_bytes()));
    let cookie_ok = cookie_token.is_some_and(|presented| {
        constant_time_eq(presented.as_bytes(), state.session_cookie.as_bytes())
    });
    if token_ok || cookie_ok {
        Ok(())
    } else {
        Err(StatusCode::UNAUTHORIZED)
    }
}

/// Compares two secrets without an early exit on the first differing byte.
/// Length is compared first (and leaks only the length, which is fixed for a
/// given server token).
fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right) {
        diff |= a ^ b;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_comparison_matches_equality() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secreT"));
        assert!(!constant_time_eq(b"secret", b"secret "));
        assert!(!constant_time_eq(b"", b"x"));
        assert!(constant_time_eq(b"", b""));
    }

    #[test]
    fn rate_limit_evicts_stale_buckets() {
        let limit = RateLimit::new(1);
        // Fill well past the eviction threshold with one-shot keys.
        for index in 0..5000 {
            assert!(limit.allow(&format!("token-{index}")));
        }
        let buckets = limit.buckets.lock().expect("buckets");
        assert!(
            buckets.len() <= 4097,
            "the map is not bounded: {}",
            buckets.len()
        );
    }
}
