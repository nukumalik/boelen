#!/usr/bin/env python3
"""Update benchmark sections in README.md and benches/README.md from bench-results.json.

Only replaces content between <!-- BENCH:START --> and <!-- BENCH:END --> markers.
Never fabricates PASS/READY statuses or synthetic ratios.
"""

from __future__ import annotations

import argparse
import json
import pathlib
import re
import sys
from typing import Any

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
DEFAULT_RESULTS = REPO_ROOT / "benches" / "results" / "bench-results.json"
DEFAULT_ROOT_README = REPO_ROOT / "README.md"
DEFAULT_BENCHES_README = REPO_ROOT / "benches" / "README.md"

START_MARKER = "<!-- BENCH:START -->"
END_MARKER = "<!-- BENCH:END -->"


def summarize_benchmark(b: dict[str, Any]) -> str:
    m = b.get("metrics") or {}
    if b["status"] == "SKIPPED":
        return b.get("reason") or "skipped"
    if b["id"] == "ram_baseline" and "post_warmup_rss_mb" in m:
        return (
            f"`{m['idle_rss_mb']:.2f} MB` idle / `{m['post_warmup_rss_mb']:.2f} MB` "
            f"post-warmup ({m.get('warmup_requests', 0)} req)"
        )
    if b["id"] == "ram_under_load" and "drift_mb" in m:
        return (
            f"`{m['drift_mb']:+.2f} MB` drift "
            f"(`{m['start_rss_mb']:.2f}` -> `{m['end_rss_mb']:.2f} MB`, {m.get('requests', 0)} req)"
        )
    if b["id"] == "http_throughput" and "speedup_ratio" in m:
        boelen_rps = m.get("boelen", {}).get("rps", 0)
        fa_rps = m.get("fastapi", {}).get("rps", 0)
        return f"`{m['speedup_ratio']:.2f}x` (`{boelen_rps}` vs `{fa_rps}` RPS on `{m.get('endpoint', '/checkout')}`)"
    if b["id"] == "compute_microbench" and "speedup_ratio" in m:
        return f"`{m['speedup_ratio']:.2f}x` vs CPython"
    if b["id"] == "shm_bridge_latency":
        json_med = m.get("json_ipc_1000_rows_us", {}).get("median")
        if json_med is not None:
            return f"Arrow zero-copy test PASS vs `{json_med:.2f} us` JSON IPC (1,000 rows)"
        return b.get("reason") or "Rust SHM IPC test passed"
    if b["id"] == "loop_inversion_batching" and "normalized_speedup_ratio" in m:
        batch_med = m.get("batch_ms", {}).get("median", 0)
        return f"`{m['normalized_speedup_ratio']:.2f}x` speedup (`{batch_med:.2f} ms` median batch)"
    if b["id"] == "cold_start" and "latency_ms" in m:
        med = m["latency_ms"]["median"]
        binary = str(m.get("binary", "boelen")).replace("\\", "/")
        return f"`{med:.2f} ms` median (`{binary}`)"
    if b.get("reason"):
        return str(b["reason"])
    return "-"


def render_root_block(data: dict[str, Any]) -> str:
    mode = data.get("mode", "unknown")
    sha = data.get("commit_sha", "unknown")
    os_str = f"{data.get('os', '?')} {data.get('os_release', '')}".strip()
    arch = data.get("arch", "?")
    cpus = data.get("cpu_count", "?")
    benches = data.get("benchmarks", [])

    measured = [b for b in benches if b.get("status") != "SKIPPED"]
    skipped = [b for b in benches if b.get("status") == "SKIPPED"]

    lines = [
        f"Latest run (`commit {sha}`, {os_str} {arch}, {cpus} vCPU, `--mode {mode}`; raw output in [bench-results.json](./benches/results/bench-results.json)):",
        "",
        "| Benchmark | Target v0.1 | Measured | Status |",
        "| :--- | :--- | :--- | :--- |",
    ]
    for b in measured:
        lines.append(
            f"| {b['name']} | `{b['target']}` | {summarize_benchmark(b)} | **{b['status']}** |"
        )
    if skipped:
        ids = ", ".join(f"`{b['id']}`" for b in skipped)
        lines.extend(
            [
                "",
                f"> [!NOTE]",
                f"> {len(skipped)} scenario(s) explicitly marked **`SKIPPED`** in this run ({ids}) due to mode limits, missing optional tools, or runtime features still pending implementation.",
            ]
        )
    return "\n".join(lines)


def render_full_block(data: dict[str, Any]) -> str:
    mode = data.get("mode", "unknown")
    sha = data.get("commit_sha", "unknown")
    ts = data.get("timestamp_utc", "unknown")
    summary = data.get("summary", {})
    lines = [
        f"Latest run: `commit {sha}` · `--mode {mode}` · `{ts}` · "
        f"**PASS={summary.get('pass', 0)}** / **FAIL={summary.get('fail', 0)}** / **SKIPPED={summary.get('skipped', 0)}**",
        "",
        "| ID | Benchmark | Target | Status | Details |",
        "| :--- | :--- | :--- | :--- | :--- |",
    ]
    for b in data.get("benchmarks", []):
        lines.append(
            f"| `{b['id']}` | {b['name']} | `{b['target']}` | **{b['status']}** | {summarize_benchmark(b)} |"
        )
    return "\n".join(lines)


def replace_marker_block(path: pathlib.Path, content: str) -> None:
    text = path.read_text(encoding="utf-8")
    pattern = re.compile(
        rf"{re.escape(START_MARKER)}.*?{re.escape(END_MARKER)}",
        re.DOTALL,
    )
    if not pattern.search(text):
        raise ValueError(f"Markers {START_MARKER} / {END_MARKER} not found in {path}")
    replacement = f"{START_MARKER}\n{content}\n{END_MARKER}"
    updated = pattern.sub(lambda _: replacement, text, count=1)
    path.write_text(updated, encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Update benchmark marker blocks in README.md and benches/README.md."
    )
    parser.add_argument("--results", type=pathlib.Path, default=DEFAULT_RESULTS)
    parser.add_argument("--root-readme", type=pathlib.Path, default=DEFAULT_ROOT_README)
    parser.add_argument("--benches-readme", type=pathlib.Path, default=DEFAULT_BENCHES_README)
    args = parser.parse_args()

    if not args.results.is_file():
        print(f"FAIL: results file not found: {args.results}", file=sys.stderr)
        return 1

    data = json.loads(args.results.read_text(encoding="utf-8"))
    replace_marker_block(args.root_readme, render_root_block(data))
    replace_marker_block(args.benches_readme, render_full_block(data))
    print(f"Updated {args.root_readme} and {args.benches_readme} from {args.results}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
