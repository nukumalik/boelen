//! Bounded, opt-in async parity sampling for staging (`default = 0.0`, PII-redacted).
//!
//! Never runs synchronous double-execution on production request paths. Instead, sampled
//! inputs are cloned into a bounded queue (dropping silently when full) and diff records store
//! only a SHA-256 hash of the input plus a structural summary.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Configuration for opt-in background parity sampling.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParitySamplerConfig {
    /// Probability in `0.0..=1.0`. Default is `0.0` (disabled in production).
    pub sample_rate: f64,
    /// Maximum buffered samples before new items are dropped without blocking.
    pub queue_capacity: usize,
}

impl Default for ParitySamplerConfig {
    fn default() -> Self {
        Self {
            sample_rate: 0.0,
            queue_capacity: 256,
        }
    }
}

/// PII-redacted parity mismatch record. Raw request/response payloads are never stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParityMismatchRecord {
    pub route: String,
    pub input_sha256: String,
    pub py_output_sha256: String,
    pub native_output_sha256: String,
    pub summary: String,
}

/// Compute a lowercase hex SHA-256 digest for PII-safe logging.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

#[derive(Debug, Clone)]
pub struct ParitySampleItem {
    pub route: String,
    pub input_bytes: Vec<u8>,
    pub py_output_bytes: Vec<u8>,
    pub native_output_bytes: Vec<u8>,
}

/// Lock-guarded bounded fire-and-forget queue for async staging parity checks.
#[derive(Clone)]
pub struct ParitySampler {
    config: ParitySamplerConfig,
    queue: Arc<Mutex<VecDeque<ParitySampleItem>>>,
    mismatches: Arc<Mutex<Vec<ParityMismatchRecord>>>,
    dropped: Arc<Mutex<u64>>,
}

impl ParitySampler {
    pub fn new(config: ParitySamplerConfig) -> Self {
        Self {
            config,
            queue: Arc::new(Mutex::new(VecDeque::new())),
            mismatches: Arc::new(Mutex::new(Vec::new())),
            dropped: Arc::new(Mutex::new(0)),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.config.sample_rate > 0.0
    }

    /// Deterministic hash-based sampling decision for a request id.
    pub fn should_sample(&self, request_id: u64) -> bool {
        if self.config.sample_rate <= 0.0 {
            return false;
        }
        if self.config.sample_rate >= 1.0 {
            return true;
        }
        let threshold = (self.config.sample_rate * 10_000.0).round() as u64;
        (request_id.wrapping_mul(11400714819323198485u64) >> 48) % 10_000 < threshold
    }

    /// Enqueue a sample without blocking. Drops the item if the queue is full.
    pub fn try_enqueue(&self, item: ParitySampleItem) -> bool {
        if !self.is_enabled() {
            return false;
        }
        let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        if q.len() >= self.config.queue_capacity {
            let mut d = self.dropped.lock().unwrap_or_else(|e| e.into_inner());
            *d += 1;
            return false;
        }
        q.push_back(item);
        true
    }

    /// Drain queued samples off the critical path and record PII-redacted diffs.
    pub fn process_pending(&self) -> usize {
        let items: Vec<ParitySampleItem> = {
            let mut q = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            q.drain(..).collect()
        };
        let count = items.len();
        let mut found = Vec::new();
        for item in items {
            if item.py_output_bytes != item.native_output_bytes {
                found.push(ParityMismatchRecord {
                    route: item.route,
                    input_sha256: sha256_hex(&item.input_bytes),
                    py_output_sha256: sha256_hex(&item.py_output_bytes),
                    native_output_sha256: sha256_hex(&item.native_output_bytes),
                    summary: format!(
                        "output byte mismatch (py={}B, native={}B)",
                        item.py_output_bytes.len(),
                        item.native_output_bytes.len()
                    ),
                });
            }
        }
        if !found.is_empty() {
            let mut m = self.mismatches.lock().unwrap_or_else(|e| e.into_inner());
            m.extend(found);
        }
        count
    }

    pub fn mismatches(&self) -> Vec<ParityMismatchRecord> {
        self.mismatches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn dropped_count(&self) -> u64 {
        *self.dropped.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_by_default_and_redacts_pii_on_mismatch() {
        let off = ParitySampler::new(ParitySamplerConfig::default());
        assert!(!off.is_enabled());
        assert!(!off.should_sample(1));
        assert!(!off.try_enqueue(ParitySampleItem {
            route: "/users".into(),
            input_bytes: b"email=alice@example.com".to_vec(),
            py_output_bytes: b"a".to_vec(),
            native_output_bytes: b"b".to_vec(),
        }));

        let sampler = ParitySampler::new(ParitySamplerConfig {
            sample_rate: 1.0,
            queue_capacity: 1,
        });
        assert!(sampler.try_enqueue(ParitySampleItem {
            route: "/users".into(),
            input_bytes: b"email=alice@example.com".to_vec(),
            py_output_bytes: b"secret-py".to_vec(),
            native_output_bytes: b"secret-native".to_vec(),
        }));
        // Second item dropped cleanly when queue is full.
        assert!(!sampler.try_enqueue(ParitySampleItem {
            route: "/users".into(),
            input_bytes: b"ignored".to_vec(),
            py_output_bytes: b"x".to_vec(),
            native_output_bytes: b"y".to_vec(),
        }));
        assert_eq!(sampler.dropped_count(), 1);
        assert_eq!(sampler.process_pending(), 1);

        let diffs = sampler.mismatches();
        assert_eq!(diffs.len(), 1);
        assert!(!diffs[0].summary.contains("alice@example.com"));
        assert!(!diffs[0].input_sha256.contains("alice"));
        assert_eq!(diffs[0].input_sha256.len(), 64);
    }
}
