//! Profile-First, AST-Second migration pipeline for `boelen advise`.
//!
//! 1. Filter to `CPU_BOUND` routes from ADR-06 `RouteAdvice` (`cpu_ratio >= 0.60`, samples >= 100).
//! 2. Inspect observed runtime argument types to catch `None`, `bool`, or `Decimal` surprises.
//! 3. Check AST/source eligibility for forbidden dynamic constructs or I/O calls.
//! 4. Emit concrete recommendation: `READY_ROUTE_NATIVE`, `READY_IN_PROCESS_NATIVE`, or
//!    `BLOCKED_WITH_REASON`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::advise::{RouteAdvice, RouteClass};

/// Observed runtime type distribution for a single candidate argument.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeTypeObservation {
    /// Count of samples per Python runtime type name (e.g. `"int": 97, "Decimal": 3`).
    pub type_counts: BTreeMap<String, u64>,
    /// True if parameter accepts contiguous Buffer Protocol types (`array('d')`, `memoryview`, `bytes`).
    #[serde(default)]
    pub uses_buffer_protocol: bool,
}

impl RuntimeTypeObservation {
    pub fn total_samples(&self) -> u64 {
        self.type_counts.values().sum()
    }

    pub fn unexpected_type_reason(&self, arg_name: &str, declared_int: bool) -> Option<String> {
        let total = self.total_samples().max(1);
        for (ty, count) in &self.type_counts {
            if *count == 0 {
                continue;
            }
            let pct = ((*count as f64) * 100.0 / (total as f64)).round() as u64;
            if declared_int && matches!(ty.as_str(), "NoneType" | "None" | "bool" | "Decimal") {
                return Some(format!(
                    "arg '{arg_name}' received {ty} in {pct}% of samples"
                ));
            }
        }
        None
    }
}

/// Source-level eligibility snapshot for a hot function or route handler.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateSourceInfo {
    pub is_route_handler: bool,
    pub source: String,
    #[serde(default)]
    pub declared_int_args: Vec<String>,
    #[serde(default)]
    pub runtime_types: BTreeMap<String, RuntimeTypeObservation>,
    /// Optional average `list[T]` length observed at runtime (warns on small lists).
    #[serde(default)]
    pub avg_list_len: Option<usize>,
}

/// Final classification emitted by the Profile-First, AST-Second pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MigrationStatus {
    ReadyRouteNative,
    ReadyInProcessNative,
    BlockedWithReason,
}

/// Actionable per-candidate result from the Profile-First, AST-Second pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MigrationDecision {
    pub route_id: u32,
    pub route_name: String,
    pub status: MigrationStatus,
    pub reason: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}

const DISALLOWED_PATTERNS: &[(&str, &str)] = &[
    ("eval(", "calls dynamic eval()"),
    ("exec(", "calls dynamic exec()"),
    ("setattr(", "uses dynamic setattr()"),
    ("global ", "mutates global state"),
    ("sqlite3", "performs database I/O"),
    ("psycopg", "performs database I/O"),
    ("requests.", "performs network I/O"),
    ("urllib.", "performs network I/O"),
    ("httpx.", "performs network I/O"),
    ("open(", "performs filesystem I/O"),
];

/// Evaluate a single candidate from ADR-06 profiling output.
pub fn evaluate_candidate(
    advice: &RouteAdvice,
    source_info: Option<&CandidateSourceInfo>,
) -> MigrationDecision {
    if advice.classification != RouteClass::CpuBound {
        return MigrationDecision {
            route_id: advice.route_id,
            route_name: advice.route_name.clone(),
            status: MigrationStatus::BlockedWithReason,
            reason: format!(
                "route is {:?} (cpu_ratio={:.2} < 0.60); profile-first filter skipped AST migration",
                advice.classification, advice.cpu_ratio
            ),
            warnings: Vec::new(),
        };
    }

    let Some(info) = source_info else {
        return MigrationDecision {
            route_id: advice.route_id,
            route_name: advice.route_name.clone(),
            status: MigrationStatus::ReadyRouteNative,
            reason:
                "CPU_BOUND route meets ADR-06 threshold; attach source metadata for AST/type checks"
                    .into(),
            warnings: Vec::new(),
        };
    };

    // Stage 2: Runtime type sampling check.
    for arg_name in &info.declared_int_args {
        if let Some(obs) = info.runtime_types.get(arg_name)
            && let Some(reason) = obs.unexpected_type_reason(arg_name, true)
        {
            return MigrationDecision {
                route_id: advice.route_id,
                route_name: advice.route_name.clone(),
                status: MigrationStatus::BlockedWithReason,
                reason,
                warnings: Vec::new(),
            };
        }
    }

    // Stage 3: AST / source eligibility scan.
    for &(needle, reason) in DISALLOWED_PATTERNS {
        if info.source.contains(needle) {
            return MigrationDecision {
                route_id: advice.route_id,
                route_name: advice.route_name.clone(),
                status: MigrationStatus::BlockedWithReason,
                reason: reason.to_string(),
                warnings: Vec::new(),
            };
        }
    }

    let mut warnings = Vec::new();
    if let Some(len) = info.avg_list_len
        && len < 64
    {
        warnings.push(format!(
            "small list[T] avg_len={len}; copy-with-validation overhead may outweigh C11 gain (prefer array('d') or memoryview)"
        ));
    }

    // Stage 4: Concrete recommendation.
    let (status, reason) = if info.is_route_handler {
        (
            MigrationStatus::ReadyRouteNative,
            "CPU_BOUND and free of dynamic/IO hazards; suitable for Strangler-Fig @native route"
                .into(),
        )
    } else {
        (
            MigrationStatus::ReadyInProcessNative,
            "CPU_BOUND and free of dynamic/IO hazards; suitable for @native(in_process=True)"
                .into(),
        )
    };

    MigrationDecision {
        route_id: advice.route_id,
        route_name: advice.route_name.clone(),
        status,
        reason,
        warnings,
    }
}

/// Run the Profile-First, AST-Second pipeline across all ADR-06 `RouteAdvice` entries.
pub fn run_advise_pipeline(
    advice: &[RouteAdvice],
    sources: &BTreeMap<u32, CandidateSourceInfo>,
) -> Vec<MigrationDecision> {
    advice
        .iter()
        .map(|item| evaluate_candidate(item, sources.get(&item.route_id)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_advice(route_id: u32, class: RouteClass, ratio: f64) -> RouteAdvice {
        RouteAdvice {
            route_id,
            route_name: format!("route:{route_id}"),
            sample_count: 200,
            p95_wall_time_us: 10_000,
            p95_py_cpu_time_us: (10_000.0 * ratio) as u64,
            p95_non_cpu_time_us: (10_000.0 * (1.0 - ratio)) as u64,
            cpu_ratio: ratio,
            approximate_cpu: false,
            classification: class,
            recommendation: String::new(),
        }
    }

    #[test]
    fn blocks_non_cpu_decimal_runtime_and_io_and_promotes_clean_hot_paths() {
        let mut decimal_obs = RuntimeTypeObservation::default();
        decimal_obs.type_counts.insert("int".into(), 97);
        decimal_obs.type_counts.insert("Decimal".into(), 3);

        let mut rt = BTreeMap::new();
        rt.insert("discount".into(), decimal_obs);

        let advice = vec![
            sample_advice(1, RouteClass::IoOrWaitBound, 0.15),
            sample_advice(2, RouteClass::CpuBound, 0.85),
            sample_advice(3, RouteClass::CpuBound, 0.90),
            sample_advice(4, RouteClass::CpuBound, 0.92),
        ];

        let mut sources = BTreeMap::new();
        sources.insert(
            2,
            CandidateSourceInfo {
                is_route_handler: false,
                source: "def apply(discount): return discount * 2".into(),
                declared_int_args: vec!["discount".into()],
                runtime_types: rt,
                avg_list_len: None,
            },
        );
        sources.insert(
            3,
            CandidateSourceInfo {
                is_route_handler: false,
                source: "def load(): return requests.get('https://x')".into(),
                declared_int_args: vec![],
                runtime_types: BTreeMap::new(),
                avg_list_len: None,
            },
        );
        sources.insert(
            4,
            CandidateSourceInfo {
                is_route_handler: false,
                source: "def score(xs): return sum(xs)".into(),
                declared_int_args: vec![],
                runtime_types: BTreeMap::new(),
                avg_list_len: Some(12),
            },
        );

        let decisions = run_advise_pipeline(&advice, &sources);
        assert_eq!(decisions[0].status, MigrationStatus::BlockedWithReason);
        assert_eq!(decisions[1].status, MigrationStatus::BlockedWithReason);
        assert!(decisions[1].reason.contains("Decimal"));
        assert_eq!(decisions[2].status, MigrationStatus::BlockedWithReason);
        assert!(decisions[2].reason.contains("network I/O"));
        assert_eq!(decisions[3].status, MigrationStatus::ReadyInProcessNative);
        assert_eq!(decisions[3].warnings.len(), 1);
    }
}
