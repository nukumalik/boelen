//! HTTP `Surrogate-Key` cache (RFC 9111), `singleflight` coalescing, & `InvalidationBus` (ADR-03).

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use futures_core::stream::BoxStream;
use thiserror::Error;
use tokio::sync::Notify;

pub const MAX_SURROGATE_KEYS_PER_EVENT: usize = 32;
pub const MAX_SURROGATE_KEY_LEN: usize = 64;

/// Hard memory bounds for the HTTP cache (ADR-03).
#[derive(Debug, Clone)]
pub struct CacheMemoryConfig {
    /// Total maximum cache payload bytes before LRU eviction kicks in (default 256 MiB).
    pub max_cache_bytes: usize,
    /// Maximum size of a single cached response; larger responses bypass cache (default 1 MiB).
    pub max_entry_bytes: usize,
}

impl Default for CacheMemoryConfig {
    fn default() -> Self {
        Self {
            max_cache_bytes: 256 * 1024 * 1024,
            max_entry_bytes: 1024 * 1024,
        }
    }
}

/// Cache invalidation event published post-commit (ADR-03).
#[derive(Debug, Clone)]
pub struct InvalidationEvent {
    pub epoch: u64,
    pub keys: Vec<String>,
    pub origin_node: String,
}

#[derive(Debug, Error)]
pub enum InvalidationError {
    #[error("invalidation ring full; global cache epoch bumped")]
    RingFull,
    #[error("invalidation bus error: {0}")]
    Backend(String),
}

/// Backend-agnostic invalidation bus trait (SHM single-node default, Redis/PG ready).
#[async_trait]
pub trait InvalidationBus: Send + Sync {
    async fn publish(&self, event: InvalidationEvent) -> Result<(), InvalidationError>;
    async fn subscribe(&self) -> Result<BoxStream<'static, InvalidationEvent>, InvalidationError>;
}

/// Default single-node invalidation bus backed by a bounded ring + atomic `global_cache_epoch`.
pub struct ShmInvalidationBus {
    queue: Mutex<VecDeque<InvalidationEvent>>,
    capacity: usize,
    global_epoch: AtomicU64,
}

impl ShmInvalidationBus {
    pub fn new(capacity: usize) -> Self {
        Self {
            queue: Mutex::new(VecDeque::with_capacity(capacity.min(1024))),
            capacity: capacity.max(1),
            global_epoch: AtomicU64::new(0),
        }
    }

    /// Atomically bump the global cache epoch (used when the invalidation ring overflows).
    pub fn bump_global_epoch(&self) -> u64 {
        self.global_epoch.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn global_epoch(&self) -> u64 {
        self.global_epoch.load(Ordering::Acquire)
    }

    pub fn drain_pending(&self) -> Vec<InvalidationEvent> {
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        q.drain(..).collect()
    }
}

#[async_trait]
impl InvalidationBus for ShmInvalidationBus {
    async fn publish(&self, mut event: InvalidationEvent) -> Result<(), InvalidationError> {
        event.keys.truncate(MAX_SURROGATE_KEYS_PER_EVENT);
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= self.capacity {
            // Do not silently drop: bump global epoch to invalidate all stale entries.
            self.bump_global_epoch();
            q.clear();
            return Err(InvalidationError::RingFull);
        }
        q.push_back(event);
        Ok(())
    }

    async fn subscribe(&self) -> Result<BoxStream<'static, InvalidationEvent>, InvalidationError> {
        Err(InvalidationError::Backend(
            "ShmInvalidationBus uses polling drain_pending() in single-node mode".to_string(),
        ))
    }
}

/// Cached HTTP response snapshot.
#[derive(Debug, Clone)]
pub struct CachedResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
    pub etag: Option<String>,
    pub surrogate_keys: Vec<String>,
    pub expires_at: Instant,
    pub epoch: u64,
    last_used: Instant,
}

impl CachedResponse {
    pub fn byte_len(&self) -> usize {
        self.body.len()
    }
}

/// Parse space-separated `Surrogate-Key` values capped at 32 keys × 64 chars.
pub fn parse_surrogate_keys(headers: &HeaderMap) -> Vec<String> {
    let Some(raw) = headers.get("surrogate-key").and_then(|v| v.to_str().ok()) else {
        return Vec::new();
    };
    raw.split_whitespace()
        .filter(|k| !k.is_empty() && k.len() <= MAX_SURROGATE_KEY_LEN)
        .take(MAX_SURROGATE_KEYS_PER_EVENT)
        .map(String::from)
        .collect()
}

/// Check if a response is eligible for caching under RFC 9111 + ADR-03 privacy rules.
pub fn is_cacheable(
    method: &str,
    req_headers: &HeaderMap,
    resp_status: StatusCode,
    resp_headers: &HeaderMap,
) -> bool {
    if method != "GET" && method != "HEAD" {
        return false;
    }
    if !matches!(resp_status.as_u16(), 200 | 203 | 204 | 301 | 410) {
        return false;
    }
    if resp_headers.contains_key(header::SET_COOKIE) {
        return false;
    }
    if let Some(vary) = resp_headers.get(header::VARY).and_then(|v| v.to_str().ok())
        && vary.split(',').any(|t| t.trim() == "*")
    {
        return false;
    }

    let cc = resp_headers
        .get(header::CACHE_CONTROL)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    if cc.contains("no-store") || cc.contains("private") {
        return false;
    }

    // Mandatory privacy rule: bypass cache if Authorization or Cookie is present
    // unless the response explicitly opts in with `Cache-Control: public`.
    let has_auth_or_cookie =
        req_headers.contains_key(header::AUTHORIZATION) || req_headers.contains_key(header::COOKIE);
    !has_auth_or_cookie || cc.contains("public")
}

/// Strip internal `Surrogate-Key` header before sending response to public clients.
pub fn strip_surrogate_key_header(headers: &mut HeaderMap) {
    headers.remove("surrogate-key");
}

struct CacheInner {
    entries: HashMap<String, CachedResponse>,
    tag_index: HashMap<String, HashSet<String>>,
    lru_order: VecDeque<String>,
    total_bytes: usize,
    epoch: u64,
}

/// Bounded in-memory RFC 9111 cache with `Surrogate-Key` tagging & `singleflight` coalescing.
#[derive(Clone)]
pub struct SurrogateCache {
    cfg: CacheMemoryConfig,
    inner: Arc<Mutex<CacheInner>>,
    inflight: Arc<Mutex<HashMap<String, Arc<Notify>>>>,
}

impl SurrogateCache {
    pub fn new(cfg: CacheMemoryConfig) -> Self {
        Self {
            cfg,
            inner: Arc::new(Mutex::new(CacheInner {
                entries: HashMap::new(),
                tag_index: HashMap::new(),
                lru_order: VecDeque::new(),
                total_bytes: 0,
                epoch: 0,
            })),
            inflight: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Look up a fresh cached response; handles `If-None-Match` -> `304 Not Modified`.
    pub fn get(&self, key: &str, req_headers: &HeaderMap) -> Option<CachedResponse> {
        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let epoch = inner.epoch;
        let entry = inner.entries.get_mut(key)?;
        if entry.epoch != epoch || now >= entry.expires_at {
            return None;
        }
        entry.last_used = now;
        let mut out = entry.clone();
        strip_surrogate_key_header(&mut out.headers);

        if let (Some(inm), Some(etag)) = (
            req_headers
                .get(header::IF_NONE_MATCH)
                .and_then(|v| v.to_str().ok()),
            out.etag.as_deref(),
        ) && inm.split(',').any(|t| t.trim() == etag || t.trim() == "*")
        {
            out.status = StatusCode::NOT_MODIFIED;
            out.body.clear();
            if let Ok(v) = HeaderValue::from_str(etag) {
                out.headers.insert(header::ETAG, v);
            }
        }
        Some(out)
    }

    /// Insert a cacheable response into the bounded LRU cache.
    pub fn insert(
        &self,
        key: String,
        status: StatusCode,
        mut headers: HeaderMap,
        body: Vec<u8>,
        ttl: Duration,
    ) -> bool {
        if body.len() > self.cfg.max_entry_bytes || body.len() > self.cfg.max_cache_bytes {
            return false;
        }
        let surrogate_keys = parse_surrogate_keys(&headers);
        strip_surrogate_key_header(&mut headers);
        let etag = headers
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(String::from);

        let now = Instant::now();
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());

        // Evict existing entry with same key.
        if let Some(old) = inner.entries.remove(&key) {
            inner.total_bytes = inner.total_bytes.saturating_sub(old.byte_len());
        }

        // Evict oldest entries until memory budget fits.
        while inner.total_bytes + body.len() > self.cfg.max_cache_bytes {
            let Some(evict_key) = inner.lru_order.pop_front() else {
                break;
            };
            if let Some(old) = inner.entries.remove(&evict_key) {
                inner.total_bytes = inner.total_bytes.saturating_sub(old.byte_len());
                for tag in old.surrogate_keys {
                    if let Some(set) = inner.tag_index.get_mut(&tag) {
                        set.remove(&evict_key);
                    }
                }
            }
        }

        for tag in &surrogate_keys {
            inner
                .tag_index
                .entry(tag.clone())
                .or_default()
                .insert(key.clone());
        }

        inner.total_bytes += body.len();
        inner.lru_order.push_back(key.clone());
        let epoch = inner.epoch;
        inner.entries.insert(
            key,
            CachedResponse {
                status,
                headers,
                body,
                etag,
                surrogate_keys,
                expires_at: now + ttl,
                epoch,
                last_used: now,
            },
        );
        true
    }

    /// Invalidate all entries tagged with any of the given `Surrogate-Key` names.
    pub fn invalidate_keys(&self, keys: &[String]) -> usize {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut removed = 0usize;
        for tag in keys {
            if let Some(cache_keys) = inner.tag_index.remove(tag) {
                for ck in cache_keys {
                    if let Some(old) = inner.entries.remove(&ck) {
                        inner.total_bytes = inner.total_bytes.saturating_sub(old.byte_len());
                        removed += 1;
                    }
                }
            }
        }
        removed
    }

    /// Mark all cached entries stale by incrementing the cache epoch.
    pub fn invalidate_all(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.epoch += 1;
        inner.entries.clear();
        inner.tag_index.clear();
        inner.lru_order.clear();
        inner.total_bytes = 0;
    }

    pub fn total_bytes(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .total_bytes
    }

    /// Acquire a `singleflight` leadership slot for `key`.
    /// Returns `Some(guard)` for the single leader, or `None` after waiting on the leader.
    pub async fn singleflight_acquire(
        &self,
        key: &str,
        timeout: Duration,
    ) -> Option<SingleflightGuard> {
        let (is_leader, notify) = {
            let mut map = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = map.get(key) {
                (false, Arc::clone(existing))
            } else {
                let n = Arc::new(Notify::new());
                map.insert(key.to_string(), Arc::clone(&n));
                (true, n)
            }
        };

        if is_leader {
            Some(SingleflightGuard {
                key: key.to_string(),
                inflight: Arc::clone(&self.inflight),
                notify,
            })
        } else {
            let _ = tokio::time::timeout(timeout, notify.notified()).await;
            None
        }
    }
}

/// Drops the `singleflight` leadership entry and wakes all waiting requests.
pub struct SingleflightGuard {
    key: String,
    inflight: Arc<Mutex<HashMap<String, Arc<Notify>>>>,
    notify: Arc<Notify>,
}

impl Drop for SingleflightGuard {
    fn drop(&mut self) {
        let mut map = self.inflight.lock().unwrap_or_else(|e| e.into_inner());
        map.remove(&self.key);
        drop(map);
        self.notify.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_bypass_and_vary_star_and_set_cookie() {
        let mut req_h = HeaderMap::new();
        req_h.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer abc"),
        );
        let mut resp_h = HeaderMap::new();

        // Authorization without Cache-Control: public must bypass cache.
        assert!(!is_cacheable("GET", &req_h, StatusCode::OK, &resp_h));

        // Explicitly public opts back in.
        resp_h.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=60"),
        );
        assert!(is_cacheable("GET", &req_h, StatusCode::OK, &resp_h));

        // Set-Cookie and Vary: * must never be cached.
        resp_h.insert(header::SET_COOKIE, HeaderValue::from_static("sid=1"));
        assert!(!is_cacheable(
            "GET",
            &HeaderMap::new(),
            StatusCode::OK,
            &resp_h
        ));
        resp_h.remove(header::SET_COOKIE);
        resp_h.insert(header::VARY, HeaderValue::from_static("*"));
        assert!(!is_cacheable(
            "GET",
            &HeaderMap::new(),
            StatusCode::OK,
            &resp_h
        ));
    }

    #[test]
    fn surrogate_key_invalidation_and_etag_304_and_header_strip() {
        let cache = SurrogateCache::new(CacheMemoryConfig {
            max_cache_bytes: 1024,
            max_entry_bytes: 512,
        });
        let mut resp_h = HeaderMap::new();
        resp_h.insert(
            "surrogate-key",
            HeaderValue::from_static("order:42 product:7"),
        );
        resp_h.insert(header::ETAG, HeaderValue::from_static("\"v1\""));

        assert!(cache.insert(
            "GET /orders/42".into(),
            StatusCode::OK,
            resp_h,
            b"{\"id\":42}".to_vec(),
            Duration::from_secs(60),
        ));

        let hit = cache.get("GET /orders/42", &HeaderMap::new()).expect("hit");
        assert_eq!(hit.status, StatusCode::OK);
        assert!(hit.headers.get("surrogate-key").is_none());

        let mut inm_h = HeaderMap::new();
        inm_h.insert(header::IF_NONE_MATCH, HeaderValue::from_static("\"v1\""));
        let not_mod = cache.get("GET /orders/42", &inm_h).expect("304 hit");
        assert_eq!(not_mod.status, StatusCode::NOT_MODIFIED);
        assert!(not_mod.body.is_empty());

        assert_eq!(cache.invalidate_keys(&["order:42".to_string()]), 1);
        assert!(cache.get("GET /orders/42", &HeaderMap::new()).is_none());
    }

    #[tokio::test]
    async fn shm_invalidation_bus_bumps_epoch_on_overflow() {
        let bus = ShmInvalidationBus::new(1);
        bus.publish(InvalidationEvent {
            epoch: 0,
            keys: vec!["a".into()],
            origin_node: "node-1".into(),
        })
        .await
        .expect("first publish");

        let err = bus
            .publish(InvalidationEvent {
                epoch: 0,
                keys: vec!["b".into()],
                origin_node: "node-1".into(),
            })
            .await
            .unwrap_err();
        assert!(matches!(err, InvalidationError::RingFull));
        assert_eq!(bus.global_epoch(), 1);
    }

    #[tokio::test]
    async fn singleflight_coalesces_concurrent_misses() {
        let cache = SurrogateCache::new(CacheMemoryConfig::default());
        let g1 = cache
            .singleflight_acquire("k1", Duration::from_secs(1))
            .await;
        assert!(g1.is_some());

        let cache2 = cache.clone();
        let waiter = tokio::spawn(async move {
            cache2
                .singleflight_acquire("k1", Duration::from_secs(1))
                .await
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        drop(g1);
        assert!(waiter.await.unwrap().is_none());
    }
}
