//! Stateless edge checks & JWT claims injection (ADR-02).
//!
//! Includes:
//! - Anti-spoofing header stripping (`x-boelen-*`, `x-forwarded-user`, `x-auth-claims`, `x-surrogate-control`)
//! - Streaming payload limit (`RequestBodyLimitLayer` handling `Transfer-Encoding: chunked`) -> `413`
//! - `trusted_proxies` right-to-left `X-Forwarded-For` client IP resolution
//! - Bounded per-IP rate limiter (sharded map with max entries + TTL eviction) -> `429` + `Retry-After`
//! - Strict JWT verification (algorithm allowlist, reject `alg: none`, `exp`/`nbf`/`iss`/`aud`, `Passthrough` mode)

use std::collections::HashMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use boelen_pybridge::{EdgeExtensionPayload, EdgeJwtExtension, JwtEdgeStatus};
use ipnet::IpNet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde_json::Value;

/// Default maximum request body size (10 MiB).
pub const DEFAULT_MAX_BODY_BYTES: usize = 10 * 1024 * 1024;
/// Default maximum tracked client IPs in the bounded rate limiter.
pub const DEFAULT_RATE_LIMIT_MAX_ENTRIES: usize = 100_000;
/// Default clock skew leeway for JWT `exp`/`nbf` validation (seconds).
pub const DEFAULT_JWT_LEEWAY_SECS: u64 = 30;
/// Number of shards in the bounded rate limiter map.
const RATE_LIMIT_SHARDS: usize = 16;

/// Header names explicitly stripped from external client requests before routing.
pub const STRIPPED_CLIENT_HEADERS: &[&str] =
    &["x-forwarded-user", "x-auth-claims", "x-surrogate-control"];

/// Remove spoofable client-supplied headers (`x-boelen-*` and explicit auth/cache headers).
pub fn strip_spoofed_headers(headers: &mut HeaderMap) {
    let to_remove: Vec<_> = headers
        .keys()
        .filter(|name| {
            let s = name.as_str();
            s.starts_with("x-boelen-") || STRIPPED_CLIENT_HEADERS.contains(&s)
        })
        .cloned()
        .collect();
    for key in to_remove {
        headers.remove(key);
    }
}

/// Resolve the real client IP safely using `trusted_proxies` (ADR-02).
///
/// Reads `X-Forwarded-For` from **right to left**, picking the first IP that is
/// **not** in `trusted_proxies`, *only* when `peer_ip` itself is inside `trusted_proxies`.
pub fn resolve_client_ip(
    peer_ip: IpAddr,
    headers: &HeaderMap,
    trusted_proxies: &[IpNet],
) -> IpAddr {
    let peer_trusted = trusted_proxies.iter().any(|net| net.contains(&peer_ip));
    if !peer_trusted {
        return peer_ip;
    }
    let Some(raw) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) else {
        return peer_ip;
    };
    for part in raw.rsplit(',') {
        let candidate = part.trim();
        if let Ok(ip) = candidate.parse::<IpAddr>()
            && !trusted_proxies.iter().any(|net| net.contains(&ip))
        {
            return ip;
        }
    }
    peer_ip
}

/// Convert an `IpAddr` to canonical IPv4-mapped IPv6 bytes for `EdgeRequestMeta`.
pub fn ip_to_v6_bytes(ip: IpAddr) -> [u8; 16] {
    match ip {
        IpAddr::V4(v4) => v4.to_ipv6_mapped().octets(),
        IpAddr::V6(v6) => v6.octets(),
    }
}

/// Convert canonical IPv6 bytes back to an `IpAddr`.
pub fn v6_bytes_to_ip(bytes: [u8; 16]) -> IpAddr {
    let v6 = Ipv6Addr::from(bytes);
    match v6.to_ipv4_mapped() {
        Some(v4) => IpAddr::V4(v4),
        None => IpAddr::V6(v6),
    }
}

/// Fixed-window entry inside a bounded shard.
#[derive(Debug, Clone, Copy)]
struct BucketEntry {
    window_sec: u64,
    count: u64,
    last_seen: Instant,
}

/// Sharded bounded per-IP rate limiter with TTL eviction (anti-OOM DDoS, ADR-02).
#[derive(Clone)]
pub struct BoundedRateLimiter {
    shards: Arc<Vec<Mutex<HashMap<IpAddr, BucketEntry>>>>,
    limit_per_sec: u64,
    max_entries: usize,
    ttl: Duration,
}

impl BoundedRateLimiter {
    pub fn new(limit_per_sec: u64, max_entries: usize, ttl: Duration) -> Self {
        let shards = (0..RATE_LIMIT_SHARDS)
            .map(|_| Mutex::new(HashMap::new()))
            .collect();
        Self {
            shards: Arc::new(shards),
            limit_per_sec,
            max_entries: max_entries.max(RATE_LIMIT_SHARDS),
            ttl,
        }
    }

    fn shard_index(&self, ip: IpAddr) -> usize {
        let octets = ip_to_v6_bytes(ip);
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for b in octets {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        (h as usize) % self.shards.len()
    }

    /// Return `Ok(())` if allowed, or `Err(retry_after_secs)` if rate-limited.
    pub fn check(&self, ip: IpAddr) -> Result<(), u64> {
        if self.limit_per_sec == 0 {
            return Err(1);
        }
        let now = Instant::now();
        let now_sec = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let shard_cap = (self.max_entries / self.shards.len()).max(1);
        let mut map = self.shards[self.shard_index(ip)]
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        if let Some(entry) = map.get_mut(&ip) {
            entry.last_seen = now;
            if entry.window_sec != now_sec {
                entry.window_sec = now_sec;
                entry.count = 1;
                return Ok(());
            }
            if entry.count >= self.limit_per_sec {
                return Err(1);
            }
            entry.count += 1;
            return Ok(());
        }

        // Bounded eviction when shard reaches capacity.
        if map.len() >= shard_cap {
            let ttl = self.ttl;
            map.retain(|_, v| now.duration_since(v.last_seen) < ttl);
            if map.len() >= shard_cap
                && let Some(oldest_key) =
                    map.iter().min_by_key(|(_, v)| v.last_seen).map(|(k, _)| *k)
            {
                map.remove(&oldest_key);
            }
        }

        map.insert(
            ip,
            BucketEntry {
                window_sec: now_sec,
                count: 1,
                last_seen: now,
            },
        );
        Ok(())
    }

    /// Current total number of tracked IP entries across all shards.
    pub fn len(&self) -> usize {
        self.shards
            .iter()
            .map(|s| s.lock().unwrap_or_else(|e| e.into_inner()).len())
            .sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// JWT enforcement policy per route (ADR-02).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JwtEnforcementMode {
    /// Reject invalid/expired tokens at the edge with `401 Unauthorized`.
    Strict,
    /// Forward `Invalid`/`Expired` status to `@py` via `boelen.edge` for custom error formatting.
    Passthrough,
}

/// Strict JWT edge verifier configuration (ADR-02).
#[derive(Clone)]
pub struct JwtVerifierConfig {
    pub allowed_algorithms: Vec<Algorithm>,
    pub decoding_key: DecodingKey,
    pub issuer: Option<String>,
    pub audience: Option<String>,
    pub leeway_secs: u64,
    pub mode: JwtEnforcementMode,
}

impl JwtVerifierConfig {
    pub fn hs256(secret: &[u8]) -> Self {
        Self {
            allowed_algorithms: vec![Algorithm::HS256],
            decoding_key: DecodingKey::from_secret(secret),
            issuer: None,
            audience: None,
            leeway_secs: DEFAULT_JWT_LEEWAY_SECS,
            mode: JwtEnforcementMode::Strict,
        }
    }

    /// Verify a bearer token strictly against the configured algorithm allowlist.
    pub fn verify_token(&self, token: &str) -> (JwtEdgeStatus, EdgeJwtExtension) {
        let Ok(header) = decode_header(token) else {
            return (
                JwtEdgeStatus::Invalid,
                EdgeJwtExtension {
                    status: JwtEdgeStatus::Invalid.as_str().to_string(),
                    ..Default::default()
                },
            );
        };

        // Explicitly reject algorithms outside the configured allowlist (including `none`).
        if !self.allowed_algorithms.contains(&header.alg) {
            return (
                JwtEdgeStatus::Invalid,
                EdgeJwtExtension {
                    status: JwtEdgeStatus::Invalid.as_str().to_string(),
                    ..Default::default()
                },
            );
        }

        let mut validation = Validation::new(header.alg);
        validation.algorithms = self.allowed_algorithms.clone();
        validation.leeway = self.leeway_secs;
        validation.validate_exp = true;
        validation.validate_nbf = true;
        if let Some(ref iss) = self.issuer {
            validation.set_issuer(&[iss]);
        }
        if let Some(ref aud) = self.audience {
            validation.set_audience(&[aud]);
        } else {
            validation.validate_aud = false;
        }

        match decode::<Value>(token, &self.decoding_key, &validation) {
            Ok(data) => {
                let claims = data.claims;
                let iss = claims.get("iss").and_then(|v| v.as_str()).map(String::from);
                let sub = claims.get("sub").and_then(|v| v.as_str()).map(String::from);
                let exp = claims.get("exp").and_then(|v| v.as_i64());
                let claims_json = serde_json::to_string(&claims).ok();
                (
                    JwtEdgeStatus::Valid,
                    EdgeJwtExtension {
                        status: JwtEdgeStatus::Valid.as_str().to_string(),
                        iss,
                        sub,
                        exp,
                        claims_json,
                    },
                )
            }
            Err(err) => {
                let status = if *err.kind() == jsonwebtoken::errors::ErrorKind::ExpiredSignature {
                    JwtEdgeStatus::Expired
                } else {
                    JwtEdgeStatus::Invalid
                };
                (
                    status,
                    EdgeJwtExtension {
                        status: status.as_str().to_string(),
                        ..Default::default()
                    },
                )
            }
        }
    }
}

/// Shared state for the stateless edge middleware stack (ADR-02).
#[derive(Clone)]
pub struct EdgeGuardState {
    pub max_body_bytes: usize,
    pub trusted_proxies: Vec<IpNet>,
    pub rate_limiter: BoundedRateLimiter,
    pub jwt: Option<Arc<JwtVerifierConfig>>,
    next_request_id: Arc<AtomicU64>,
}

impl EdgeGuardState {
    pub fn new(
        max_body_bytes: usize,
        trusted_proxies: Vec<IpNet>,
        rate_limiter: BoundedRateLimiter,
        jwt: Option<JwtVerifierConfig>,
    ) -> Self {
        Self {
            max_body_bytes,
            trusted_proxies,
            rate_limiter,
            jwt: jwt.map(Arc::new),
            next_request_id: Arc::new(AtomicU64::new(1)),
        }
    }

    fn next_id(&self) -> u64 {
        self.next_request_id.fetch_add(1, Ordering::Relaxed)
    }
}

/// Extract a Bearer token from the `Authorization` header.
fn extract_bearer_token(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let (scheme, token) = raw.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty() {
        Some(token.trim())
    } else {
        None
    }
}

/// Drain a streaming body up to `max_bytes`, rejecting chunked/oversized payloads with `413`.
pub async fn collect_body_bounded(body: Body, max_bytes: usize) -> Result<Bytes, Response> {
    match axum::body::to_bytes(body, max_bytes).await {
        Ok(bytes) => Ok(bytes),
        Err(_) => Err((StatusCode::PAYLOAD_TOO_LARGE, "payload too large").into_response()),
    }
}

/// Outermost ADR-02 middleware: strip headers, resolve IP, rate-limit, enforce streaming body
/// limit, verify JWT, and inject [`EdgeExtensionPayload`] into request extensions.
pub async fn edge_guard_middleware(
    State(state): State<EdgeGuardState>,
    mut req: Request,
    next: Next,
) -> Response {
    // 1. Strip spoofable client headers before anything else.
    strip_spoofed_headers(req.headers_mut());

    // 2. Resolve real client IP safely against trusted_proxies.
    let peer_ip = req
        .extensions()
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|ci| ci.0.ip())
        .unwrap_or_else(|| IpAddr::from([127, 0, 0, 1]));
    let client_ip = resolve_client_ip(peer_ip, req.headers(), &state.trusted_proxies);

    // 3. Bounded rate limiter (anti-OOM DDoS).
    if let Err(retry_after) = state.rate_limiter.check(client_ip) {
        let mut resp = (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded").into_response();
        resp.headers_mut().insert(
            header::RETRY_AFTER,
            HeaderValue::from_str(&retry_after.to_string()).unwrap(),
        );
        return resp;
    }

    // 4. Optional strict JWT verification (before buffering body).
    let (jwt_status, jwt_ext) = match (&state.jwt, extract_bearer_token(req.headers())) {
        (Some(cfg), Some(token)) => {
            let (status, ext) = cfg.verify_token(token);
            if matches!(status, JwtEdgeStatus::Invalid | JwtEdgeStatus::Expired)
                && cfg.mode == JwtEnforcementMode::Strict
            {
                return (StatusCode::UNAUTHORIZED, "invalid or expired token").into_response();
            }
            (status, ext)
        }
        _ => (
            JwtEdgeStatus::NoToken,
            EdgeJwtExtension {
                status: JwtEdgeStatus::NoToken.as_str().to_string(),
                ..Default::default()
            },
        ),
    };

    // 5. Streaming body limit (handles both Content-Length and Transfer-Encoding: chunked).
    let (parts, body) = req.into_parts();
    let bytes = match collect_body_bounded(body, state.max_body_bytes).await {
        Ok(b) => b,
        Err(resp) => return resp,
    };

    let mut req = Request::from_parts(parts, Body::from(bytes));
    let ext = EdgeExtensionPayload {
        request_id: state.next_id(),
        verified_by_edge: jwt_status == JwtEdgeStatus::Valid,
        client_ip: client_ip.to_string(),
        jwt: jwt_ext,
    };
    req.extensions_mut().insert(ext);

    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::routing::post;
    use axum::{Extension, Router};
    use jsonwebtoken::{EncodingKey, Header, encode};
    use serde_json::json;

    #[test]
    fn strips_spoofed_headers_case_insensitively() {
        let mut h = HeaderMap::new();
        h.insert("x-boelen-verified", HeaderValue::from_static("true"));
        h.insert("x-boelen-claims", HeaderValue::from_static("{}"));
        h.insert("x-forwarded-user", HeaderValue::from_static("admin"));
        h.insert("x-auth-claims", HeaderValue::from_static("root"));
        h.insert("x-surrogate-control", HeaderValue::from_static("max-age=0"));
        h.insert("x-app-trace", HeaderValue::from_static("keep-me"));

        strip_spoofed_headers(&mut h);
        assert!(h.get("x-boelen-verified").is_none());
        assert!(h.get("x-boelen-claims").is_none());
        assert!(h.get("x-forwarded-user").is_none());
        assert!(h.get("x-auth-claims").is_none());
        assert!(h.get("x-surrogate-control").is_none());
        assert_eq!(h.get("x-app-trace").unwrap(), "keep-me");
    }

    #[test]
    fn trusted_proxies_resolves_xff_right_to_left() {
        let trusted: Vec<IpNet> = vec!["10.0.0.0/8".parse().unwrap()];
        let mut h = HeaderMap::new();
        h.insert(
            "x-forwarded-for",
            HeaderValue::from_static("1.2.3.4, 198.51.100.7, 10.0.0.5"),
        );

        // Untrusted peer: ignore X-Forwarded-For completely.
        let untrusted_peer: IpAddr = "203.0.113.9".parse().unwrap();
        assert_eq!(
            resolve_client_ip(untrusted_peer, &h, &trusted),
            untrusted_peer
        );

        // Trusted peer: pick first non-trusted IP from right to left.
        let trusted_peer: IpAddr = "10.0.0.1".parse().unwrap();
        assert_eq!(
            resolve_client_ip(trusted_peer, &h, &trusted),
            "198.51.100.7".parse::<IpAddr>().unwrap()
        );
    }

    #[test]
    fn bounded_rate_limiter_caps_memory_under_ip_spoofing() {
        let limiter = BoundedRateLimiter::new(10, 64, Duration::from_secs(60));
        for i in 0..2_000u32 {
            let ip = IpAddr::V4(std::net::Ipv4Addr::from(i));
            let _ = limiter.check(ip);
        }
        assert!(
            limiter.len() <= 64,
            "limiter grew unbounded: {}",
            limiter.len()
        );
    }

    #[test]
    fn jwt_verifier_enforces_allowlist_and_expiry() {
        let secret = b"super-secret-boelen-key";
        let cfg = JwtVerifierConfig::hs256(secret);

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let valid_claims = json!({
            "sub": "user-1",
            "iss": "https://boelen.dev",
            "exp": now + 300,
        });
        let valid_tok = encode(
            &Header::new(Algorithm::HS256),
            &valid_claims,
            &EncodingKey::from_secret(secret),
        )
        .unwrap();
        let (status, ext) = cfg.verify_token(&valid_tok);
        assert_eq!(status, JwtEdgeStatus::Valid);
        assert_eq!(ext.sub.as_deref(), Some("user-1"));

        let expired_claims = json!({ "sub": "user-1", "exp": now - 300 });
        let expired_tok = encode(
            &Header::new(Algorithm::HS256),
            &expired_claims,
            &EncodingKey::from_secret(secret),
        )
        .unwrap();
        let (status, _) = cfg.verify_token(&expired_tok);
        assert_eq!(status, JwtEdgeStatus::Expired);

        // Unsigned alg:none token must be rejected.
        let none_tok = "eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJzdWIiOiJhZG1pbiJ9.";
        let (status, _) = cfg.verify_token(none_tok);
        assert_eq!(status, JwtEdgeStatus::Invalid);
    }

    #[tokio::test]
    async fn edge_middleware_rejects_oversized_body_with_413() {
        let state = EdgeGuardState::new(
            8,
            vec![],
            BoundedRateLimiter::new(100, 128, Duration::from_secs(60)),
            None,
        );
        let app = Router::new()
            .route(
                "/upload",
                post(
                    |Extension(ext): Extension<EdgeExtensionPayload>| async move { ext.client_ip },
                ),
            )
            .layer(axum::middleware::from_fn_with_state(
                state,
                edge_guard_middleware,
            ));

        let req = axum::http::Request::builder()
            .method("POST")
            .uri("/upload")
            .body(Body::from("0123456789abcdef"))
            .unwrap();
        let resp = tower_call(app, req).await;
        assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    }

    async fn tower_call(app: Router, req: axum::http::Request<Body>) -> Response {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let (parts, body) = req.into_parts();
        let bytes = axum::body::to_bytes(body, 1024).await.unwrap();
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let raw = format!(
            "{} {} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            parts.method,
            parts.uri,
            bytes.len()
        );
        stream.write_all(raw.as_bytes()).await.unwrap();
        stream.write_all(&bytes).await.unwrap();
        let mut resp_buf = Vec::new();
        stream.read_to_end(&mut resp_buf).await.unwrap();
        server.abort();
        let resp_str = String::from_utf8_lossy(&resp_buf);
        let code: u16 = resp_str
            .split_whitespace()
            .nth(1)
            .unwrap_or("500")
            .parse()
            .unwrap_or(500);
        Response::builder()
            .status(code)
            .body(Body::empty())
            .unwrap()
    }
}
