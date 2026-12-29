use std::process::Command;

use anyhow::Result;
use boelen_platform::current_platform;

#[derive(Debug)]
struct ToolCheck {
    name: &'static str,
    version: Option<String>,
    required: bool,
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

pub fn run(perf: bool) -> Result<i32> {
    if perf {
        println!("boelen doctor --perf (Migration Heat Map) is scheduled for Phase 4.");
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
        ("cl", &[]),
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

    println!();
    if all_ok {
        println!("Status: ready");
        Ok(0)
    } else {
        println!("Status: missing required tools (see docs/dev-setup.md)");
        Ok(1)
    }
}
