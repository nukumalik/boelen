//! Lightweight CPU vs non-CPU (`IO + wait`) profiling for `boelen advise` (ADR-06).
//!
//! Uses `non_cpu_time_us = wall_time_us.saturating_sub(py_cpu_time_us)` to avoid
//! invasive monkey-patching of Python DB/HTTP drivers.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Minimum sample count required before a route receives a recommendation.
pub const MIN_SAMPLES_FOR_ADVICE: usize = 100;

/// Fixed-layout telemetry sample emitted per sampled request (ADR-06).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteTimingSample {
    pub route_id: u32,
    pub wall_time_us: u64,
    pub py_cpu_time_us: u64,
    pub non_cpu_time_us: u64,
    pub resp_bytes: u64,
    pub status_code: u16,
    /// `1` if asyncio concurrency > 1 while the request executed (CPU time is approximate).
    pub approximate_cpu: u8,
    #[serde(default, skip)]
    pub _pad: [u8; 5],
}

impl RouteTimingSample {
    /// Construct a sample computing `non_cpu_time_us` with saturating subtraction.
    pub fn new(
        route_id: u32,
        wall_time_us: u64,
        py_cpu_time_us: u64,
        resp_bytes: u64,
        status_code: u16,
        approximate_cpu: bool,
    ) -> Self {
        Self {
            route_id,
            wall_time_us,
            py_cpu_time_us,
            non_cpu_time_us: wall_time_us.saturating_sub(py_cpu_time_us),
            resp_bytes,
            status_code,
            approximate_cpu: u8::from(approximate_cpu),
            _pad: [0; 5],
        }
    }
}

/// Optional JSON dump format consumed by `boelen advise`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TelemetryDump {
    #[serde(default)]
    pub route_names: BTreeMap<u32, String>,
    #[serde(default)]
    pub samples: Vec<RouteTimingSample>,
}

/// Classification produced by `boelen advise` (ADR-06).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RouteClass {
    CpuBound,
    IoOrWaitBound,
    Mixed,
}

/// Per-route profiling summary and actionable recommendation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RouteAdvice {
    pub route_id: u32,
    pub route_name: String,
    pub sample_count: usize,
    pub p95_wall_time_us: u64,
    pub p95_py_cpu_time_us: u64,
    pub p95_non_cpu_time_us: u64,
    pub cpu_ratio: f64,
    pub approximate_cpu: bool,
    pub classification: RouteClass,
    pub recommendation: String,
}

/// Probabilistic sampling configuration (default 5%; 100% when `--record`).
#[derive(Debug, Clone, Copy)]
pub struct SamplingConfig {
    /// Sampling percentage in `0.0..=100.0`.
    pub percent: f64,
    pub record_all: bool,
}

impl Default for SamplingConfig {
    fn default() -> Self {
        Self {
            percent: 5.0,
            record_all: false,
        }
    }
}

impl SamplingConfig {
    pub fn should_sample(&self, request_id: u64) -> bool {
        if self.record_all || self.percent >= 100.0 {
            return true;
        }
        if self.percent <= 0.0 {
            return false;
        }
        let threshold = (self.percent / 100.0 * 10_000.0).round() as u64;
        (request_id.wrapping_mul(11400714819323198485u64) >> 48) % 10_000 < threshold
    }
}

fn percentile_95(values: &mut [u64]) -> u64 {
    if values.is_empty() {
        return 0;
    }
    values.sort_unstable();
    let idx = ((values.len() as f64) * 0.95).ceil() as usize;
    values[idx.saturating_sub(1).min(values.len() - 1)]
}

/// Aggregate timing samples per route, skipping routes with fewer than [`MIN_SAMPLES_FOR_ADVICE`].
pub fn analyze_samples(
    samples: &[RouteTimingSample],
    route_names: &BTreeMap<u32, String>,
) -> Vec<RouteAdvice> {
    let mut grouped: BTreeMap<u32, Vec<&RouteTimingSample>> = BTreeMap::new();
    for s in samples {
        grouped.entry(s.route_id).or_default().push(s);
    }

    let mut out = Vec::new();
    for (route_id, items) in grouped {
        if items.len() < MIN_SAMPLES_FOR_ADVICE {
            continue;
        }
        let mut wall: Vec<u64> = items.iter().map(|s| s.wall_time_us).collect();
        let mut cpu: Vec<u64> = items.iter().map(|s| s.py_cpu_time_us).collect();
        let mut non_cpu: Vec<u64> = items
            .iter()
            .map(|s| s.wall_time_us.saturating_sub(s.py_cpu_time_us))
            .collect();
        let approx = items.iter().any(|s| s.approximate_cpu != 0);

        let p95_wall = percentile_95(&mut wall);
        let p95_cpu = percentile_95(&mut cpu);
        let p95_non_cpu = percentile_95(&mut non_cpu);
        let cpu_ratio = p95_cpu as f64 / (p95_wall.max(1) as f64);

        let (classification, recommendation) = if cpu_ratio >= 0.60 {
            (
                RouteClass::CpuBound,
                "Candidate for migration to @native (CPU-bound hot path).".to_string(),
            )
        } else if cpu_ratio < 0.30 {
            (
                RouteClass::IoOrWaitBound,
                "Do NOT migrate to @native; optimize DB/network queries or enable Surrogate-Key HTTP cache (ADR-03).".to_string(),
            )
        } else {
            (
                RouteClass::Mixed,
                "Evaluate JSON serialization or large payload validation before migrating to @native.".to_string(),
            )
        };

        let route_name = route_names
            .get(&route_id)
            .cloned()
            .unwrap_or_else(|| format!("route:{route_id}"));

        out.push(RouteAdvice {
            route_id,
            route_name,
            sample_count: items.len(),
            p95_wall_time_us: p95_wall,
            p95_py_cpu_time_us: p95_cpu,
            p95_non_cpu_time_us: p95_non_cpu,
            cpu_ratio,
            approximate_cpu: approx,
            classification,
            recommendation,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_cpu_io_and_mixed_and_ignores_sparse_routes() {
        let mut samples = Vec::new();
        for _ in 0..120 {
            samples.push(RouteTimingSample::new(1, 20_000, 16_000, 512, 200, false));
            samples.push(RouteTimingSample::new(2, 20_000, 2_000, 512, 200, true));
            samples.push(RouteTimingSample::new(3, 20_000, 9_000, 512, 200, false));
        }
        // Sparse route (< 100 samples) must be ignored.
        for _ in 0..10 {
            samples.push(RouteTimingSample::new(4, 20_000, 19_000, 128, 200, false));
        }

        let mut names = BTreeMap::new();
        names.insert(1, "POST /compute".into());
        names.insert(2, "GET /orders".into());
        names.insert(3, "POST /checkout".into());

        let advice = analyze_samples(&samples, &names);
        assert_eq!(advice.len(), 3);
        assert_eq!(advice[0].classification, RouteClass::CpuBound);
        assert!(!advice[0].approximate_cpu);
        assert_eq!(advice[1].classification, RouteClass::IoOrWaitBound);
        assert!(advice[1].approximate_cpu);
        assert_eq!(advice[2].classification, RouteClass::Mixed);
    }
}
