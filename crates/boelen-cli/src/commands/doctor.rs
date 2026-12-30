use std::process::Command;

use anyhow::Result;
use boelen_platform::current_platform;

#[derive(Debug)]
struct ToolCheck {
    name: &'static str,
    version: Option<String>,
    required: bool,
}

/// Entry displayed by `boelen doctor --perf` (Migration Heat Map, `F4-06`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeatMapEntry {
    pub symbol: String,
    pub total_ms: u64,
    pub crossings: u64,
}

/// Format the Migration Heat Map ranking the hottest Tier 2 (`@py`) functions.
pub fn format_heat_map(entries: &[HeatMapEntry]) -> String {
    let mut sorted = entries.to_vec();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.total_ms));
    let mut out = String::from("Migration Heat Map (top Tier 2 @py functions):\n");
    for (idx, e) in sorted.iter().take(5).enumerate() {
        out.push_str(&format!(
            "  {}. {:<32} {} ms  ({} crossings)\n",
            idx + 1,
            e.symbol,
            e.total_ms,
            e.crossings
        ));
    }
    out
}

fn probe(bin: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(bin).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let text = if stdout.trim().is_empty() {
        stderr
    } else {
        stdout
    };
    text.lines().next().map(|l| l.trim().to_string())
}

fn probe_first(candidates: &[(&'static str, &[&str])]) -> (&'static str, Option<String>) {
    for &(bin, args) in candidates {
        if let Some(ver) = probe(bin, args) {
            return (bin, Some(ver));
        }
    }
    (candidates[0].0, None)
}

/// Detect Python CORS middleware declarations that conflict with `MiddlewareOwner::Edge`.
pub fn detect_duplicate_cors_in_source(source: &str) -> bool {
    const MARKERS: &[&str] = &["CORSMiddleware", "flask_cors", "corsheaders"];
    MARKERS.iter().any(|m| source.contains(m))
}

/// Scan the current directory's top-level Python files for potential duplicate CORS middleware.
fn warn_if_duplicate_cors() {
    let Ok(entries) = std::fs::read_dir(".") else {
        return;
    };
    let mut hits = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("py")
            && let Ok(content) = std::fs::read_to_string(&path)
            && detect_duplicate_cors_in_source(&content)
        {
            hits.push(path.display().to_string());
        }
    }
    if !hits.is_empty() {
        println!(
            "  [WARN]    Edge CORS parity active (MiddlewareOwner::Edge), but @py files configure CORS: {}",
            hits.join(", ")
        );
        println!(
            "            boelen-http strips duplicate Access-Control-* headers, but removing @py CORS middleware is recommended."
        );
    }
}

pub fn run(perf: bool) -> Result<i32> {
    if perf {
        let sample = [HeatMapEntry {
            symbol: "app.ml.analyze_trend".to_string(),
            total_ms: 0,
            crossings: 0,
        }];
        println!(
            "(no live telemetry file found; showing placeholder — run `boelen dev` to collect real timings)"
        );
        print!("{}", format_heat_map(&sample));
        return Ok(0);
    }

    let platform = current_platform();
    let rustc = probe("rustc", &["--version"]);
    let (py_bin, python) = probe_first(&[("python3", &["--version"]), ("python", &["--version"])]);
    let uv = probe("uv", &["--version"]);
    let (cc_bin, cc_ver) = probe_first(&[
        ("clang", &["--version"]),
        ("gcc", &["--version"]),
        ("zig", &["version"]),
        ("cl", &["/?"]),
    ]);

    let checks = [
        ToolCheck {
            name: "rustc",
            version: rustc,
            required: true,
        },
        ToolCheck {
            name: py_bin,
            version: python,
            required: true,
        },
        ToolCheck {
            name: if cc_ver.is_some() {
                cc_bin
            } else {
                "c11 compiler (clang/gcc/zig/cl)"
            },
            version: cc_ver,
            required: true,
        },
        ToolCheck {
            name: "uv",
            version: uv,
            required: true,
        },
    ];

    println!("Boelen Doctor v{}", env!("CARGO_PKG_VERSION"));
    println!(
        "  OS      : {} ({})",
        platform.os_name(),
        std::env::consts::ARCH
    );
    println!("  Sandbox : {}", platform.sandbox_capability().label());
    println!();
    println!("Toolchain:");

    let mut all_ok = true;
    for check in &checks {
        match &check.version {
            Some(ver) => println!("  [OK]      {:<10} {}", check.name, ver),
            None => {
                let tag = if check.required {
                    "[MISSING]"
                } else {
                    "[WARN]   "
                };
                println!("  {tag} {}", check.name);
                if check.required {
                    all_ok = false;
                }
            }
        }
    }

    // ADR-04 / ADR-07 / ADR-03 hybrid @py runtime readiness diagnostics.
    let worker_mode = boelen_platform::DefaultWorkerLauncher::select_mode_for_os(
        boelen_platform::WorkerLaunchMode::PreFork,
        platform.os_name(),
    );
    let gil_probe = probe(
        py_bin,
        &[
            "-c",
            "import sys; print(f'{sys.version_info.major}.{sys.version_info.minor}:{getattr(sys, \"_is_gil_enabled\", lambda: True)()}')",
        ],
    );
    println!();
    println!("Hybrid @py Runtime:");
    println!(
        "  Worker launch mode : {:?} (PreFork Linux-only; fallback Spawn)",
        worker_mode
    );
    if worker_mode == boelen_platform::WorkerLaunchMode::Spawn {
        println!(
            "  [WARN]    PreFork unavailable on `{}`; using Spawn fallback (ADR-04)",
            platform.os_name()
        );
    }
    if let Some(info) = gil_probe {
        let mut parts = info.split(':');
        let ver = parts.next().unwrap_or("unknown");
        let gil = parts.next().unwrap_or("True");
        println!("  PEP 703 (No-GIL)   : Python {ver}, gil_enabled={gil}");
        if gil == "True" {
            println!(
                "  [INFO]    GIL active; experimental FreeThreadedOptIn will fall back to MultiProcess (ADR-07)"
            );
        }
    }
    println!(
        "  InvalidationBus    : ShmInvalidationBus (single-node default; use Redis/PG adapter for >1 node, ADR-03)"
    );
    warn_if_duplicate_cors();

    println!();
    if all_ok {
        println!("Status: ready");
        Ok(0)
    } else {
        println!("Status: missing required tools (see docs/how-to/dev-setup.md)");
        Ok(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctor_perf() {
        let out = format_heat_map(&[
            HeatMapEntry {
                symbol: "app.ml.slow".to_string(),
                total_ms: 120,
                crossings: 5,
            },
            HeatMapEntry {
                symbol: "app.ml.fast".to_string(),
                total_ms: 10,
                crossings: 1,
            },
        ]);
        assert!(out.contains("1. app.ml.slow"));
        assert!(out.contains("120 ms"));
    }

    #[test]
    fn detects_duplicate_cors_middleware_in_py() {
        assert!(detect_duplicate_cors_in_source(
            "from fastapi.middleware.cors import CORSMiddleware"
        ));
        assert!(detect_duplicate_cors_in_source(
            "from flask_cors import CORS"
        ));
        assert!(!detect_duplicate_cors_in_source(
            "from fastapi import FastAPI"
        ));
    }
}
