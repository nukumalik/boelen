//! Lightweight timeout & atomic fixed-window rate-limit middleware (`F2-04`).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

/// Middleware configuration for an `http-surface` router.
#[derive(Debug, Clone)]
pub struct MiddlewareConfig {
    pub request_timeout: Duration,
    pub max_requests_per_sec: u64,
}

impl Default for MiddlewareConfig {
    fn default() -> Self {
        Self {
            request_timeout: Duration::from_secs(30),
            max_requests_per_sec: 10_000,
        }
    }
}

/// Lock-free fixed-window (1-second) atomic rate limiter.
///
/// Uses a single CAS winner per window rollover so concurrent threads cannot
/// repeatedly reset the counter and bypass `limit`.
#[derive(Debug, Clone)]
pub struct RateLimiter {
    window_sec: Arc<AtomicU64>,
    count: Arc<AtomicU64>,
    limit: u64,
}

impl RateLimiter {
    pub fn new(limit_per_sec: u64) -> Self {
        Self {
            window_sec: Arc::new(AtomicU64::new(0)),
            count: Arc::new(AtomicU64::new(0)),
            limit: limit_per_sec,
        }
    }

    pub fn allow(&self) -> bool {
        if self.limit == 0 {
            return false;
        }
        let now_sec = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        loop {
            let prev = self.window_sec.load(Ordering::Acquire);
            if prev != now_sec {
                if self
                    .window_sec
                    .compare_exchange(prev, now_sec, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
                    self.count.store(1, Ordering::Release);
                    return true;
                }
                // Another thread won the rollover; retry against the new window.
                continue;
            }
            let prev_count = self.count.fetch_add(1, Ordering::AcqRel);
            return prev_count < self.limit;
        }
    }
}

/// Axum middleware enforcing timeout and rate limiting.
pub async fn timeout_and_rate_limit(
    State((timeout_dur, limiter)): State<(Duration, RateLimiter)>,
    req: Request,
    next: Next,
) -> Response {
    if !limiter.allow() {
        return (StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded").into_response();
    }
    match tokio::time::timeout(timeout_dur, next.run(req)).await {
        Ok(resp) => resp,
        Err(_) => (StatusCode::GATEWAY_TIMEOUT, "request timeout").into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::thread;

    #[test]
    fn rate_limiter_concurrent_rollover_enforces_limit() {
        let limiter = RateLimiter::new(5);
        let allowed = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..16 {
            let l = limiter.clone();
            let a = allowed.clone();
            handles.push(thread::spawn(move || {
                if l.allow() {
                    a.fetch_add(1, Ordering::Relaxed);
                }
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let count = allowed.load(Ordering::Relaxed);
        assert!(
            count <= 5,
            "expected <= 5 allowed in one window, got {count}"
        );
        assert!(count >= 1);
    }
}
