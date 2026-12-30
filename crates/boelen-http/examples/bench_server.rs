//! Thin benchmark server wrapper around `boelen-http` public building blocks.
//!
//! Avoids benchmark-to-code drift by wiring the exact `boelen-http` library components:
//! - `edge_guard_middleware` + `BoundedRateLimiter` + `JwtVerifierConfig` (ADR-02)
//! - `SurrogateCache` + `SingleflightGuard` + `ShmInvalidationBus` (ADR-03)
//! - `AsgiBridge` talking to real `runtime/py_worker/asgi_host.py` workers (no mocked `@py`)
//! - `calc_total` / JSON routes matching `boelen-http::router` (`@native`)
//!
//! Usage:
//!   cargo run --release -p boelen-http --example bench_server -- \
//!     --mode s1 --host 0.0.0.0 --port 8000 --py-workers 2

use std::collections::BTreeMap;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router, middleware};
use boelen_http::{
    AsgiBridge, BoundedRateLimiter, BridgeMode, CacheMemoryConfig, EdgeGuardState, HttpRequestSpec,
    InvalidationBus, InvalidationEvent, JwtVerifierConfig, ShmInvalidationBus, SurrogateCache,
    calc_total, edge_guard_middleware,
};
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BenchMode {
    /// S1: 100% `@py` ("Hello JSON", no cache) via real `asgi_host.py` workers.
    S1,
    /// S2: Mixed `@native` + `@py` Strangler-Fig routes.
    S2,
    /// S3: Edge Defense (`edge_guard_middleware` JWT + bounded rate limit + streaming 413).
    S3,
    /// S4: Read-heavy API + `Surrogate-Key` cache + `singleflight` + post-commit invalidation.
    S4,
}

impl BenchMode {
    fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "s1" => Some(Self::S1),
            "s2" => Some(Self::S2),
            "s3" => Some(Self::S3),
            "s4" => Some(Self::S4),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::S1 => "s1",
            Self::S2 => "s2",
            Self::S3 => "s3",
            Self::S4 => "s4",
        }
    }
}

#[derive(Debug, Clone)]
struct CliConfig {
    mode: BenchMode,
    host: String,
    port: u16,
    python_bin: String,
    asgi_script: PathBuf,
    asgi_app: String,
    py_workers: usize,
    jwt_secret: String,
    rate_limit_rps: u64,
    rate_limit_max_entries: usize,
    max_body_bytes: usize,
}

fn default_asgi_script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .join("runtime")
        .join("py_worker")
        .join("asgi_host.py")
}

fn default_python_bin() -> String {
    for bin in ["python3", "python"] {
        if std::process::Command::new(bin)
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
        {
            return bin.to_string();
        }
    }
    "python3".to_string()
}

fn parse_args() -> CliConfig {
    let mut cfg = CliConfig {
        mode: BenchMode::S1,
        host: "127.0.0.1".to_string(),
        port: 8000,
        python_bin: default_python_bin(),
        asgi_script: default_asgi_script(),
        asgi_app: "builtin:demo".to_string(),
        py_workers: 2,
        jwt_secret: "boelen-bench-secret-do-not-use-in-prod".to_string(),
        rate_limit_rps: 5_000,
        rate_limit_max_entries: 100_000,
        max_body_bytes: 64 * 1024, // 64 KiB for S3 chunked 413 test
    };

    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        let key = args[i].as_str();
        let next = args.get(i + 1).map(String::as_str);
        match (key, next) {
            ("--mode", Some(v)) => {
                cfg.mode = BenchMode::parse(v).unwrap_or_else(|| {
                    panic!("invalid --mode '{v}' (expected s1|s2|s3|s4)");
                });
                i += 2;
            }
            ("--host", Some(v)) => {
                cfg.host = v.to_string();
                i += 2;
            }
            ("--port", Some(v)) => {
                cfg.port = v.parse().expect("invalid --port");
                i += 2;
            }
            ("--python", Some(v)) => {
                cfg.python_bin = v.to_string();
                i += 2;
            }
            ("--asgi-script", Some(v)) => {
                cfg.asgi_script = PathBuf::from(v);
                i += 2;
            }
            ("--app", Some(v)) => {
                cfg.asgi_app = v.to_string();
                i += 2;
            }
            ("--py-workers", Some(v)) => {
                cfg.py_workers = v.parse::<usize>().expect("invalid --py-workers").max(1);
                i += 2;
            }
            ("--jwt-secret", Some(v)) => {
                cfg.jwt_secret = v.to_string();
                i += 2;
            }
            ("--rate-limit", Some(v)) => {
                cfg.rate_limit_rps = v.parse().expect("invalid --rate-limit");
                i += 2;
            }
            ("--rate-limit-max-entries", Some(v)) => {
                cfg.rate_limit_max_entries = v.parse().expect("invalid --rate-limit-max-entries");
                i += 2;
            }
            ("--max-body-bytes", Some(v)) => {
                cfg.max_body_bytes = v.parse().expect("invalid --max-body-bytes");
                i += 2;
            }
            _ => {
                i += 1;
            }
        }
    }
    cfg
}

/// Round-robin pool of real `AsgiBridge` subprocess workers (`runtime/py_worker/asgi_host.py`).
#[derive(Clone)]
struct PyWorkerPool {
    workers: Arc<Vec<Arc<Mutex<AsgiBridge>>>>,
    rr: Arc<AtomicU64>,
    hits: Arc<AtomicU64>,
}

impl PyWorkerPool {
    fn spawn(cfg: &CliConfig) -> Result<Self, String> {
        let mut workers = Vec::with_capacity(cfg.py_workers);
        for idx in 0..cfg.py_workers {
            let bridge = AsgiBridge::spawn(
                &cfg.python_bin,
                &cfg.asgi_script,
                BridgeMode::Asgi,
                &cfg.asgi_app,
            )
            .map_err(|e| {
                format!(
                    "failed to spawn worker {idx} ({} {} --app {}): {e}",
                    cfg.python_bin,
                    cfg.asgi_script.display(),
                    cfg.asgi_app
                )
            })?;
            workers.push(Arc::new(Mutex::new(bridge)));
        }
        Ok(Self {
            workers: Arc::new(workers),
            rr: Arc::new(AtomicU64::new(0)),
            hits: Arc::new(AtomicU64::new(0)),
        })
    }

    async fn dispatch(&self, req: HttpRequestSpec) -> Response {
        self.hits.fetch_add(1, Ordering::Relaxed);
        let idx = (self.rr.fetch_add(1, Ordering::Relaxed) as usize) % self.workers.len();
        let worker = Arc::clone(&self.workers[idx]);
        match AsgiBridge::handle_async(worker, req, Duration::from_secs(10)).await {
            Ok(resp) => {
                let status = StatusCode::from_u16(resp.status).unwrap_or(StatusCode::BAD_GATEWAY);
                let mut builder = Response::builder().status(status);
                for (k, v) in resp.headers {
                    if let (Ok(hk), Ok(hv)) =
                        (header::HeaderName::try_from(k), HeaderValue::from_str(&v))
                    {
                        builder = builder.header(hk, hv);
                    }
                }
                builder
                    .body(axum::body::Body::from(resp.body))
                    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
            }
            Err(err) => {
                (StatusCode::BAD_GATEWAY, format!("py worker error: {err}")).into_response()
            }
        }
    }

    fn hits(&self) -> u64 {
        self.hits.load(Ordering::Relaxed)
    }

    fn reset_hits(&self) {
        self.hits.store(0, Ordering::Relaxed);
    }
}

#[derive(Clone)]
struct BenchState {
    mode: BenchMode,
    pool: PyWorkerPool,
    cache: SurrogateCache,
    bus: Arc<ShmInvalidationBus>,
    rate_limiter: Option<BoundedRateLimiter>,
    item_version: Arc<AtomicU64>,
    cache_hits: Arc<AtomicU64>,
    cache_misses: Arc<AtomicU64>,
    origin_hits: Arc<AtomicU64>,
    invalidations: Arc<AtomicU64>,
}

#[derive(Deserialize)]
struct NativeQuery {
    price: Option<f64>,
    qty: Option<i64>,
    discount_pct: Option<f64>,
}

#[derive(Serialize)]
struct MetricsSnapshot {
    mode: &'static str,
    py_worker_hits: u64,
    py_worker_count: usize,
    rate_limiter_entries: usize,
    cache_hits: u64,
    cache_misses: u64,
    origin_hits: u64,
    invalidations: u64,
    cache_bytes: usize,
    global_cache_epoch: u64,
    item_version: u64,
}

async fn health() -> &'static str {
    "ok"
}

async fn metrics_handler(State(state): State<BenchState>) -> Json<MetricsSnapshot> {
    Json(MetricsSnapshot {
        mode: state.mode.as_str(),
        py_worker_hits: state.pool.hits(),
        py_worker_count: state.pool.workers.len(),
        rate_limiter_entries: state.rate_limiter.as_ref().map(|r| r.len()).unwrap_or(0),
        cache_hits: state.cache_hits.load(Ordering::Relaxed),
        cache_misses: state.cache_misses.load(Ordering::Relaxed),
        origin_hits: state.origin_hits.load(Ordering::Relaxed),
        invalidations: state.invalidations.load(Ordering::Relaxed),
        cache_bytes: state.cache.total_bytes(),
        global_cache_epoch: state.bus.global_epoch(),
        item_version: state.item_version.load(Ordering::Acquire),
    })
}

async fn reset_metrics_handler(State(state): State<BenchState>) -> Json<serde_json::Value> {
    state.pool.reset_hits();
    state.cache_hits.store(0, Ordering::Relaxed);
    state.cache_misses.store(0, Ordering::Relaxed);
    state.origin_hits.store(0, Ordering::Relaxed);
    state.invalidations.store(0, Ordering::Relaxed);
    Json(serde_json::json!({ "reset": true }))
}

async fn py_hello_handler(State(state): State<BenchState>) -> Response {
    state
        .pool
        .dispatch(HttpRequestSpec {
            method: "GET".to_string(),
            path: "/py/hello".to_string(),
            query: String::new(),
            headers: BTreeMap::new(),
            body: String::new(),
        })
        .await
}

async fn native_hello_handler() -> Json<serde_json::Value> {
    Json(serde_json::json!({
        "tier": "native",
        "message": "hello",
    }))
}

async fn native_calc_handler(Query(q): Query<NativeQuery>) -> Json<serde_json::Value> {
    let price = q.price.unwrap_or(100.0);
    let qty = q.qty.unwrap_or(2);
    let discount_pct = q.discount_pct.unwrap_or(10.0);
    let total = calc_total(price, qty, discount_pct);
    Json(serde_json::json!({
        "tier": "native",
        "total": total,
    }))
}

async fn edge_protected_handler(State(state): State<BenchState>, headers: HeaderMap) -> Response {
    let mut forwarded = BTreeMap::new();
    for (k, v) in headers.iter() {
        if let Ok(vs) = v.to_str() {
            forwarded.insert(k.as_str().to_string(), vs.to_string());
        }
    }
    state
        .pool
        .dispatch(HttpRequestSpec {
            method: "GET".to_string(),
            path: "/api/protected".to_string(),
            query: String::new(),
            headers: forwarded,
            body: String::new(),
        })
        .await
}

async fn edge_upload_handler(State(state): State<BenchState>) -> Response {
    state
        .pool
        .dispatch(HttpRequestSpec {
            method: "POST".to_string(),
            path: "/api/upload".to_string(),
            query: String::new(),
            headers: BTreeMap::new(),
            body: String::new(),
        })
        .await
}

/// S4 read endpoint backed by `SurrogateCache` + `singleflight` coalescing.
async fn cache_get_item_handler(
    State(state): State<BenchState>,
    Path(id): Path<u64>,
    req_headers: HeaderMap,
) -> Response {
    let cache_key = format!("GET:/api/items/{id}");
    if let Some(cached) = state.cache.get(&cache_key, &req_headers) {
        state.cache_hits.fetch_add(1, Ordering::Relaxed);
        let mut resp = (cached.status, cached.body).into_response();
        *resp.headers_mut() = cached.headers;
        resp.headers_mut()
            .insert("x-boelen-cache", HeaderValue::from_static("HIT"));
        return resp;
    }

    state.cache_misses.fetch_add(1, Ordering::Relaxed);
    let _guard = state
        .cache
        .singleflight_acquire(&cache_key, Duration::from_secs(5))
        .await;

    // Re-check cache after waiting on a singleflight leader.
    if let Some(cached) = state.cache.get(&cache_key, &req_headers) {
        let mut resp = (cached.status, cached.body).into_response();
        *resp.headers_mut() = cached.headers;
        resp.headers_mut()
            .insert("x-boelen-cache", HeaderValue::from_static("COALESCED"));
        return resp;
    }

    // Origin miss: read monotonic version and simulate a short DB fetch.
    state.origin_hits.fetch_add(1, Ordering::Relaxed);
    let version = state.item_version.load(Ordering::Acquire);
    let payload = serde_json::json!({
        "id": id,
        "version": version,
        "tier": "boelen-cache-origin",
    });
    let body = serde_json::to_vec(&payload).unwrap_or_default();

    let mut headers = HeaderMap::new();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    headers.insert(
        "surrogate-key",
        HeaderValue::from_str(&format!("item:{id} catalog"))
            .unwrap_or_else(|_| HeaderValue::from_static("catalog")),
    );
    headers.insert(
        header::ETAG,
        HeaderValue::from_str(&format!("\"v{version}\""))
            .unwrap_or_else(|_| HeaderValue::from_static("\"v0\"")),
    );

    state.cache.insert(
        cache_key,
        StatusCode::OK,
        headers.clone(),
        body.clone(),
        Duration::from_secs(30),
    );

    let mut resp = (StatusCode::OK, body).into_response();
    resp.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    resp.headers_mut()
        .insert("x-boelen-cache", HeaderValue::from_static("MISS"));
    resp
}

/// S4 write endpoint: commits a monotonic version bump, then invalidates `Surrogate-Key`
/// synchronously via `ShmInvalidationBus` + `SurrogateCache` to guarantee `stale_read == 0`.
async fn cache_update_item_handler(
    State(state): State<BenchState>,
    Path(id): Path<u64>,
) -> Json<serde_json::Value> {
    let new_version = state.item_version.fetch_add(1, Ordering::AcqRel) + 1;
    let keys = vec![format!("item:{id}"), "catalog".to_string()];

    // Publish post-commit invalidation event to ShmInvalidationBus.
    let _ = state
        .bus
        .publish(InvalidationEvent {
            epoch: new_version,
            keys: keys.clone(),
            origin_node: "single-node-bench".to_string(),
        })
        .await;

    // Drain immediately so read-your-writes sees the invalidated state immediately.
    let events = state.bus.drain_pending();
    for ev in events {
        state.cache.invalidate_keys(&ev.keys);
    }
    state.invalidations.fetch_add(1, Ordering::Relaxed);

    Json(serde_json::json!({
        "id": id,
        "version": new_version,
        "invalidated_keys": keys,
    }))
}

fn build_app(cfg: &CliConfig, state: BenchState) -> Router {
    let base = Router::new()
        .route("/health", get(health))
        .route("/_bench/metrics", get(metrics_handler))
        .route("/_bench/reset", post(reset_metrics_handler));

    match cfg.mode {
        BenchMode::S1 => base
            .route("/", get(py_hello_handler))
            .route("/hello", get(py_hello_handler))
            .route("/py/hello", get(py_hello_handler))
            .with_state(state),
        BenchMode::S2 => base
            .route("/native/hello", get(native_hello_handler))
            .route("/native/calc", get(native_calc_handler))
            .route("/py/hello", get(py_hello_handler))
            .with_state(state),
        BenchMode::S3 => {
            let limiter = state.rate_limiter.clone().expect("rate_limiter set for s3");
            let jwt = JwtVerifierConfig::hs256(cfg.jwt_secret.as_bytes());
            let trusted_proxies = vec!["127.0.0.1/32".parse().unwrap()];
            let edge_state =
                EdgeGuardState::new(cfg.max_body_bytes, trusted_proxies, limiter, Some(jwt));
            let protected = Router::new()
                .route("/api/protected", get(edge_protected_handler))
                .route("/api/upload", post(edge_upload_handler))
                .with_state(state.clone())
                .layer(middleware::from_fn_with_state(
                    edge_state,
                    edge_guard_middleware,
                ));
            base.with_state(state).merge(protected)
        }
        BenchMode::S4 => base
            .route("/api/items/{id}", get(cache_get_item_handler))
            .route("/api/items/{id}", put(cache_update_item_handler))
            .route("/api/items/{id}", post(cache_update_item_handler))
            .with_state(state),
    }
}

#[tokio::main]
async fn main() {
    let cfg = parse_args();
    let pool = PyWorkerPool::spawn(&cfg).expect("failed to start Python ASGI worker pool");
    let rate_limiter = if cfg.mode == BenchMode::S3 {
        Some(BoundedRateLimiter::new(
            cfg.rate_limit_rps,
            cfg.rate_limit_max_entries,
            Duration::from_secs(60),
        ))
    } else {
        None
    };

    let state = BenchState {
        mode: cfg.mode,
        pool,
        cache: SurrogateCache::new(CacheMemoryConfig::default()),
        bus: Arc::new(ShmInvalidationBus::new(4096)),
        rate_limiter,
        item_version: Arc::new(AtomicU64::new(1)),
        cache_hits: Arc::new(AtomicU64::new(0)),
        cache_misses: Arc::new(AtomicU64::new(0)),
        origin_hits: Arc::new(AtomicU64::new(0)),
        invalidations: Arc::new(AtomicU64::new(0)),
    };

    let ip: IpAddr = cfg.host.parse().expect("invalid --host IP");
    let addr = SocketAddr::from((ip, cfg.port));
    let app = build_app(&cfg, state);

    eprintln!(
        "[boelen bench_server] mode={} addr={} py_workers={} app={} bridge=AsgiBridge(stdio-json-lines) script={}",
        cfg.mode.as_str(),
        addr,
        cfg.py_workers,
        cfg.asgi_app,
        cfg.asgi_script.display(),
    );

    let listener = TcpListener::bind(addr).await.expect("bind failed");
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .expect("server error");
}
