//! Unified Edge Middleware Pipeline & Strangler-Fig routing (Progressive `@native` Adoption).
//!
//! Ensures single-owner middleware semantics across `@py` and `@native` routes so headers like
//! `Access-Control-Allow-Origin`, `X-Request-Id`, and W3C `traceparent` stay consistent without
//! duplication.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};

/// Single-owner declaration for an edge middleware concern.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MiddlewareOwner {
    /// Owned centrally by `boelen-http` (applies uniformly to `@native` and `@py`).
    /// When `cors == Edge`, `boelen-http` actively strips `Access-Control-*` headers from `@py`
    /// responses before applying the edge CORS policy.
    #[default]
    Edge,
    /// Owned by the Python framework (applies only to `@py` routes; `@native` routes must
    /// declare explicit handlers if needed).
    App,
}

/// Ownership policy across cross-cutting HTTP middleware concerns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgeMiddlewarePolicy {
    pub cors: MiddlewareOwner,
    pub request_id: MiddlewareOwner,
    pub trace_context: MiddlewareOwner,
    pub jwt_auth: MiddlewareOwner,
    pub access_log: MiddlewareOwner,
}

impl Default for EdgeMiddlewarePolicy {
    fn default() -> Self {
        Self {
            cors: MiddlewareOwner::Edge,
            request_id: MiddlewareOwner::Edge,
            trace_context: MiddlewareOwner::Edge,
            jwt_auth: MiddlewareOwner::Edge,
            access_log: MiddlewareOwner::Edge,
        }
    }
}

/// CORS configuration enforced by `boelen-http` when `policy.cors == MiddlewareOwner::Edge`.
#[derive(Debug, Clone)]
pub struct CorsConfig {
    pub allowed_origins: Vec<String>,
    pub allowed_methods: Vec<String>,
    pub allowed_headers: Vec<String>,
    pub expose_headers: Vec<String>,
    pub allow_credentials: bool,
    pub max_age_secs: u64,
}

impl Default for CorsConfig {
    fn default() -> Self {
        Self {
            allowed_origins: Vec::new(),
            allowed_methods: vec![
                "GET".into(),
                "POST".into(),
                "PUT".into(),
                "PATCH".into(),
                "DELETE".into(),
                "OPTIONS".into(),
            ],
            allowed_headers: vec![
                "authorization".into(),
                "content-type".into(),
                "x-request-id".into(),
                "traceparent".into(),
                "tracestate".into(),
            ],
            expose_headers: vec!["x-request-id".into(), "traceparent".into()],
            allow_credentials: false,
            max_age_secs: 600,
        }
    }
}

impl CorsConfig {
    /// Resolve the `Access-Control-Allow-Origin` value for a request origin.
    ///
    /// Never emits `*` when `allow_credentials` is `true` (browser CORS spec).
    pub fn resolve_origin<'a>(&'a self, request_origin: Option<&'a str>) -> Option<&'a str> {
        let origin = request_origin?;
        if self.allowed_origins.iter().any(|o| o == origin) {
            return Some(origin);
        }
        if !self.allow_credentials && self.allowed_origins.iter().any(|o| o == "*") {
            return Some("*");
        }
        None
    }

    /// Apply configured CORS headers to a response header map.
    pub fn apply_to_headers(&self, request_origin: Option<&str>, out: &mut HeaderMap) {
        let Some(allow_origin) = self.resolve_origin(request_origin) else {
            return;
        };
        if let Ok(val) = HeaderValue::from_str(allow_origin) {
            out.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, val);
        }
        if allow_origin != "*" {
            append_vary(out, "Origin");
        }
        if self.allow_credentials {
            out.insert(
                header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
                HeaderValue::from_static("true"),
            );
        }
        if !self.expose_headers.is_empty()
            && let Ok(val) = HeaderValue::from_str(&self.expose_headers.join(", "))
        {
            out.insert(header::ACCESS_CONTROL_EXPOSE_HEADERS, val);
        }
    }

    /// Build a direct preflight `OPTIONS` response handled completely in Rust.
    pub fn preflight_response(&self, request_origin: Option<&str>) -> Response {
        let Some(allow_origin) = self.resolve_origin(request_origin) else {
            return StatusCode::FORBIDDEN.into_response();
        };
        let mut resp = StatusCode::NO_CONTENT.into_response();
        let headers = resp.headers_mut();
        if let Ok(val) = HeaderValue::from_str(allow_origin) {
            headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, val);
        }
        if allow_origin != "*" {
            append_vary(headers, "Origin");
        }
        if !self.allowed_methods.is_empty()
            && let Ok(val) = HeaderValue::from_str(&self.allowed_methods.join(", "))
        {
            headers.insert(header::ACCESS_CONTROL_ALLOW_METHODS, val);
        }
        if !self.allowed_headers.is_empty()
            && let Ok(val) = HeaderValue::from_str(&self.allowed_headers.join(", "))
        {
            headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, val);
        }
        if self.allow_credentials {
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
                HeaderValue::from_static("true"),
            );
        }
        if let Ok(val) = HeaderValue::from_str(&self.max_age_secs.to_string()) {
            headers.insert(header::ACCESS_CONTROL_MAX_AGE, val);
        }
        resp
    }
}

fn append_vary(headers: &mut HeaderMap, token: &str) {
    let existing = headers
        .get(header::VARY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if existing
        .split(',')
        .any(|p| p.trim().eq_ignore_ascii_case(token))
    {
        return;
    }
    let next = if existing.is_empty() {
        token.to_string()
    } else {
        format!("{existing}, {token}")
    };
    if let Ok(val) = HeaderValue::from_str(&next) {
        headers.insert(header::VARY, val);
    }
}

/// Remove all `Access-Control-*` headers from a response (used when `cors == Edge` so `@py`
/// responses never emit duplicate CORS headers alongside the edge pipeline).
pub fn strip_cors_headers(headers: &mut HeaderMap) {
    let to_remove: Vec<HeaderName> = headers
        .keys()
        .filter(|name| name.as_str().starts_with("access-control-"))
        .cloned()
        .collect();
    for key in to_remove {
        headers.remove(key);
    }
}

/// Method + path-segment-aware matcher so `/api/v2/feed` never matches `/api/v2/feedback`,
/// and `GET` can migrate to `@native` while `POST` remains on `@py`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RouteMatcher {
    /// `None` matches all HTTP methods.
    pub method: Option<Method>,
    /// Pattern with optional `{param}` segments, e.g. `/api/v2/feed` or `/api/v2/items/{id}`.
    pub path_pattern: String,
}

impl RouteMatcher {
    pub fn new(method: Option<Method>, path_pattern: impl Into<String>) -> Self {
        Self {
            method,
            path_pattern: path_pattern.into(),
        }
    }

    pub fn matches(&self, method: &Method, path: &str) -> bool {
        if let Some(ref expected_method) = self.method
            && expected_method != method
        {
            return false;
        }
        let pat_path = self.path_pattern.split('?').next().unwrap_or("");
        let req_path = path.split('?').next().unwrap_or("");

        let pat_segs: Vec<&str> = pat_path.split('/').filter(|s| !s.is_empty()).collect();
        let req_segs: Vec<&str> = req_path.split('/').filter(|s| !s.is_empty()).collect();

        if pat_segs.len() != req_segs.len() {
            return false;
        }
        pat_segs
            .iter()
            .zip(req_segs.iter())
            .all(|(p, r)| (p.starts_with('{') && p.ends_with('}') && p.len() > 2) || p == r)
    }
}

/// Target execution tier returned by [`UnifiedRouteTable::resolve`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteTarget {
    Native,
    Py,
    Unmatched,
}

/// Strangler-Fig routing table combining `@native` matchers, `@py` fallback, and edge policy.
#[derive(Debug, Clone)]
pub struct UnifiedRouteTable {
    pub native_routes: Vec<RouteMatcher>,
    pub py_fallback: bool,
    pub middleware: EdgeMiddlewarePolicy,
    pub cors: CorsConfig,
}

impl Default for UnifiedRouteTable {
    fn default() -> Self {
        Self {
            native_routes: Vec::new(),
            py_fallback: true,
            middleware: EdgeMiddlewarePolicy::default(),
            cors: CorsConfig::default(),
        }
    }
}

impl UnifiedRouteTable {
    pub fn resolve(&self, method: &Method, path: &str) -> RouteTarget {
        if self.native_routes.iter().any(|m| m.matches(method, path)) {
            RouteTarget::Native
        } else if self.py_fallback {
            RouteTarget::Py
        } else {
            RouteTarget::Unmatched
        }
    }
}

/// Request-scoped metadata injected uniformly into `@native` and `@py` handlers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeRequestContext {
    pub request_id: String,
    pub traceparent: String,
    pub origin: Option<String>,
    pub target: RouteTarget,
}

static ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

/// Generate a sortable time-ordered hex request id when the client did not supply one.
pub fn generate_request_id() -> String {
    let ts_ms = (now_nanos() / 1_000_000) as u64;
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{ts_ms:012x}-7000-{:04x}-{seq:012x}", (seq ^ ts_ms) as u16)
}

/// Generate a valid W3C `traceparent` (`00-<32hex>-<16hex>-01`).
pub fn generate_traceparent() -> String {
    let ns = now_nanos();
    let seq = ID_SEQ.fetch_add(1, Ordering::Relaxed);
    let hi = (ns as u64) ^ seq.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let lo = ((ns >> 64) as u64) ^ seq.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let span = hi.rotate_left(17) ^ lo;
    format!("00-{hi:016x}{lo:016x}-{span:016x}-01")
}

/// Minimal structural check for an incoming W3C `traceparent` header.
pub fn is_valid_traceparent(raw: &str) -> bool {
    let mut parts = raw.split('-');
    let (Some(ver), Some(trace_id), Some(parent_id), Some(flags), None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        return false;
    };
    ver.len() == 2
        && trace_id.len() == 32
        && parent_id.len() == 16
        && flags.len() == 2
        && trace_id.chars().all(|c| c.is_ascii_hexdigit())
        && parent_id.chars().all(|c| c.is_ascii_hexdigit())
        && flags.chars().all(|c| c.is_ascii_hexdigit())
        && ver.chars().all(|c| c.is_ascii_hexdigit())
}

/// Compute unified edge metadata for an incoming request and normalize headers in place.
pub fn prepare_edge_context(
    table: &UnifiedRouteTable,
    method: &Method,
    path: &str,
    headers: &mut HeaderMap,
) -> EdgeRequestContext {
    let request_id = if table.middleware.request_id == MiddlewareOwner::Edge {
        let existing = headers
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .filter(|s| !s.trim().is_empty())
            .map(String::from);
        let id = existing.unwrap_or_else(generate_request_id);
        if let Ok(val) = HeaderValue::from_str(&id) {
            headers.insert(HeaderName::from_static("x-request-id"), val);
        }
        id
    } else {
        headers
            .get("x-request-id")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };

    let traceparent = if table.middleware.trace_context == MiddlewareOwner::Edge {
        let existing = headers
            .get("traceparent")
            .and_then(|v| v.to_str().ok())
            .filter(|s| is_valid_traceparent(s))
            .map(String::from);
        let tp = existing.unwrap_or_else(generate_traceparent);
        if let Ok(val) = HeaderValue::from_str(&tp) {
            headers.insert(HeaderName::from_static("traceparent"), val);
        }
        tp
    } else {
        headers
            .get("traceparent")
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };

    let origin = headers
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(String::from);

    let target = table.resolve(method, path);
    EdgeRequestContext {
        request_id,
        traceparent,
        origin,
        target,
    }
}

/// Apply edge-owned response headers consistently for both `@native` and `@py`.
///
/// When `table.middleware.cors == MiddlewareOwner::Edge`, any `Access-Control-*` headers
/// emitted by `@py` are actively stripped before writing the single edge CORS policy.
pub fn finalize_edge_response(
    table: &UnifiedRouteTable,
    ctx: &EdgeRequestContext,
    resp: &mut Response,
) {
    let headers = resp.headers_mut();
    if table.middleware.request_id == MiddlewareOwner::Edge
        && !ctx.request_id.is_empty()
        && let Ok(val) = HeaderValue::from_str(&ctx.request_id)
    {
        headers.insert(HeaderName::from_static("x-request-id"), val);
    }
    if table.middleware.trace_context == MiddlewareOwner::Edge
        && !ctx.traceparent.is_empty()
        && let Ok(val) = HeaderValue::from_str(&ctx.traceparent)
    {
        headers.insert(HeaderName::from_static("traceparent"), val);
    }
    if table.middleware.cors == MiddlewareOwner::Edge {
        strip_cors_headers(headers);
        table.cors.apply_to_headers(ctx.origin.as_deref(), headers);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_matcher_is_method_and_segment_aware() {
        let m = RouteMatcher::new(Some(Method::GET), "/api/v2/feed");
        assert!(m.matches(&Method::GET, "/api/v2/feed"));
        assert!(m.matches(&Method::GET, "/api/v2/feed?limit=10"));
        assert!(!m.matches(&Method::GET, "/api/v2/feedback"));
        assert!(!m.matches(&Method::POST, "/api/v2/feed"));

        let p = RouteMatcher::new(None, "/api/v2/items/{id}");
        assert!(p.matches(&Method::GET, "/api/v2/items/42"));
        assert!(p.matches(&Method::DELETE, "/api/v2/items/abc"));
        assert!(!p.matches(&Method::GET, "/api/v2/items/42/extra"));
    }

    #[test]
    fn edge_cors_strips_py_headers_and_handles_preflight() {
        let mut table = UnifiedRouteTable::default();
        table
            .native_routes
            .push(RouteMatcher::new(Some(Method::GET), "/api/v2/items/{id}"));
        table.cors.allowed_origins = vec!["https://app.example.com".into()];
        table.cors.allow_credentials = true;

        // Preflight handled directly in Rust
        let pre = table
            .cors
            .preflight_response(Some("https://app.example.com"));
        assert_eq!(pre.status(), StatusCode::NO_CONTENT);
        assert_eq!(
            pre.headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .unwrap(),
            "https://app.example.com"
        );
        assert_eq!(
            pre.headers()
                .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
                .unwrap(),
            "true"
        );

        // Unauthorized origin rejected
        let denied = table.cors.preflight_response(Some("https://evil.example"));
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);

        // Response from @py with duplicate CORS header gets stripped and replaced
        let mut req_headers = HeaderMap::new();
        req_headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://app.example.com"),
        );
        let ctx = prepare_edge_context(&table, &Method::GET, "/api/v1/old", &mut req_headers);
        assert_eq!(ctx.target, RouteTarget::Py);
        assert!(!ctx.request_id.is_empty());
        assert!(is_valid_traceparent(&ctx.traceparent));

        let mut resp = StatusCode::OK.into_response();
        resp.headers_mut().append(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        );
        finalize_edge_response(&table, &ctx, &mut resp);

        let origins: Vec<_> = resp
            .headers()
            .get_all(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .iter()
            .collect();
        assert_eq!(origins.len(), 1);
        assert_eq!(origins[0], "https://app.example.com");
        assert_eq!(resp.headers().get("x-request-id").unwrap(), &ctx.request_id);
        assert_eq!(resp.headers().get("traceparent").unwrap(), &ctx.traceparent);
    }
}
