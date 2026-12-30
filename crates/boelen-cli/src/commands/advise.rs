//! `boelen advise` — CPU vs non-CPU (`IO + wait`) profiling report (ADR-06).

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use boelen_pybridge::{
    CandidateSourceInfo, MigrationDecision, MigrationStatus, RouteAdvice, TelemetryDump,
    analyze_samples, run_advise_pipeline,
};
use std::collections::BTreeMap;

/// Format a human-readable table of ADR-06 route recommendations.
pub fn format_advice(advice: &[RouteAdvice]) -> String {
    if advice.is_empty() {
        return "No routes met the minimum sample threshold (>= 100 requests).\n".to_string();
    }
    let mut out = String::from("Boelen Advise — CPU vs Non-CPU (I/O + wait) Profile:\n");
    for item in advice {
        let approx_note = if item.approximate_cpu {
            " [approx CPU: asyncio concurrency > 1]"
        } else {
            ""
        };
        out.push_str(&format!(
            "  - {:<24} {:?}  samples={}  p95_wall={}us  p95_cpu={}us  p95_non_cpu={}us  cpu_ratio={:.2}{}\n      -> {}\n",
            item.route_name,
            item.classification,
            item.sample_count,
            item.p95_wall_time_us,
            item.p95_py_cpu_time_us,
            item.p95_non_cpu_time_us,
            item.cpu_ratio,
            approx_note,
            item.recommendation
        ));
    }
    out
}

/// Format Profile-First, AST-Second migration status lines.
pub fn format_migration_decisions(decisions: &[MigrationDecision]) -> String {
    if decisions.is_empty() {
        return String::new();
    }
    let mut out = String::from("\nProfile-First, AST-Second Decisions:\n");
    for d in decisions {
        let label = match d.status {
            MigrationStatus::ReadyRouteNative => "READY_ROUTE_NATIVE",
            MigrationStatus::ReadyInProcessNative => "READY_IN_PROCESS_NATIVE",
            MigrationStatus::BlockedWithReason => "BLOCKED_WITH_REASON",
        };
        out.push_str(&format!(
            "  - {:<24} {}  ({})\n",
            d.route_name, label, d.reason
        ));
        for w in &d.warnings {
            out.push_str(&format!("      [WARN] {w}\n"));
        }
    }
    out
}

pub fn run(input: &str, json_out: bool, record: bool) -> Result<()> {
    if record {
        println!(
            "Recording mode enabled (100% sampling). Collect samples into `{input}` and re-run `boelen advise --input {input}`."
        );
    }
    let path = Path::new(input);
    if !path.exists() {
        println!(
            "No telemetry dump found at `{input}`.\nRun your service with sampling enabled (default 1%-5%, or 100% with --record) to produce RouteTimingSample JSON."
        );
        return Ok(());
    }
    let raw = fs::read_to_string(path)
        .with_context(|| format!("failed to read telemetry dump at `{input}`"))?;
    let dump: TelemetryDump = serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse telemetry dump JSON at `{input}`"))?;
    let advice = analyze_samples(&dump.samples, &dump.route_names);
    let empty_sources: BTreeMap<u32, CandidateSourceInfo> = BTreeMap::new();
    let decisions = run_advise_pipeline(&advice, &empty_sources);
    if json_out {
        println!("{}", serde_json::to_string_pretty(&advice)?);
    } else {
        print!("{}", format_advice(&advice));
        print!("{}", format_migration_decisions(&decisions));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_pybridge::RouteClass;

    #[test]
    fn formats_approximate_cpu_note() {
        let out = format_advice(&[RouteAdvice {
            route_id: 1,
            route_name: "GET /orders".into(),
            sample_count: 200,
            p95_wall_time_us: 20_000,
            p95_py_cpu_time_us: 2_000,
            p95_non_cpu_time_us: 18_000,
            cpu_ratio: 0.10,
            approximate_cpu: true,
            classification: RouteClass::IoOrWaitBound,
            recommendation: "Use cache".into(),
        }]);
        assert!(out.contains("GET /orders"));
        assert!(out.contains("[approx CPU: asyncio concurrency > 1]"));
    }
}
