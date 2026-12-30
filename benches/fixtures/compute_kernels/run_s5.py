#!/usr/bin/env python3
"""Scenario 5 runner: Pure In-Process Compute (Buffer Protocol & GIL Release).

Measures:
1. Single-threaded compute microbenchmark (ns/call) for BOTH:
   - `array('d')` (zero-copy Buffer Protocol)
   - `list[float]` (copy-with-validation O(N))
2. Concurrent async `/ping` tail latency alongside heavy compute threads
   to verify `release_gil=True` keeps `/ping` p99 flat.

Never fabricates numbers: missing toolchains (mypyc, Cython, PyO3/maturin, C11)
are reported explicitly as `SKIPPED` with their reason.
"""

from __future__ import annotations

import argparse
import array
import ctypes
import datetime as dt
import importlib
import json
import math
import os
import pathlib
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from typing import Any, Callable

HERE = pathlib.Path(__file__).resolve().parent
REPO_ROOT = HERE.parents[2]
sys.path.insert(0, str(REPO_ROOT / "runtime" / "py_worker"))
sys.path.insert(0, str(HERE))

from boelen.native import extract_double_buffer  # type: ignore[import-not-found]
from kernel_pure import dot_product as pure_dot


def find_c11_compiler() -> str | None:
    for name in ("clang", "gcc", "zig"):
        p = shutil.which(name)
        if p:
            return p
    return None


def get_commit_sha() -> str:
    try:
        res = subprocess.run(
            ["git", "rev-parse", "--short", "HEAD"],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        if res.returncode == 0:
            return res.stdout.strip()
    except OSError:
        pass
    return "unknown"


def percentile(sorted_vals: list[float], p: float) -> float:
    if not sorted_vals:
        return 0.0
    if len(sorted_vals) == 1:
        return sorted_vals[0]
    k = (len(sorted_vals) - 1) * (p / 100.0)
    lo = math.floor(k)
    hi = math.ceil(k)
    if lo == hi:
        return sorted_vals[int(k)]
    return sorted_vals[lo] * (1.0 - (k - lo)) + sorted_vals[hi] * (k - lo)


def compile_boelen_native(out_dir: pathlib.Path) -> tuple[ctypes.CDLL | None, str, str]:
    compiler = find_c11_compiler()
    if not compiler:
        return None, "", "no C11 compiler found on PATH (clang/gcc/zig)"

    src = HERE / "kernel_boelen_native.c"
    ext = ".dll" if os.name == "nt" else ".so"
    lib_path = out_dir / f"libboelen_s5{ext}"

    stem = pathlib.Path(compiler).stem.lower()
    if stem == "zig":
        cmd = [compiler, "cc", "-O3", "-shared", str(src), "-o", str(lib_path)]
    elif os.name == "nt":
        cmd = [compiler, "-O3", "-shared", str(src), "-o", str(lib_path)]
    else:
        cmd = [compiler, "-O3", "-shared", "-fPIC", str(src), "-o", str(lib_path)]

    proc = subprocess.run(cmd, capture_output=True, text=True, check=False)
    if proc.returncode != 0:
        return None, compiler, f"compile failed: {proc.stderr.strip()}"

    lib = ctypes.CDLL(str(lib_path))
    lib.boelen_dot_f64.argtypes = [
        ctypes.POINTER(ctypes.c_double),
        ctypes.POINTER(ctypes.c_double),
        ctypes.c_int64,
    ]
    lib.boelen_dot_f64.restype = ctypes.c_double
    return lib, compiler, ""


def make_boelen_native_fn(lib: ctypes.CDLL) -> Callable[[Any, Any], float]:
    c_fn = lib.boelen_dot_f64

    def boelen_dot(xs: Any, ys: Any) -> float:
        px, nx, _ = extract_double_buffer(xs)
        py, ny, _ = extract_double_buffer(ys)
        return float(c_fn(px, py, min(nx, ny)))

    return boelen_dot


def try_import_module(name: str) -> tuple[Any | None, str]:
    try:
        return importlib.import_module(name), ""
    except ImportError:
        return None, f"module '{name}' not built/installed"


def bench_single_threaded(
    fn: Callable[[Any, Any], float],
    xs: Any,
    ys: Any,
    warmup: int,
    iters: int,
    runs: int,
) -> dict[str, Any]:
    # Warm-up
    expected = 0.0
    for _ in range(warmup):
        expected = fn(xs, ys)

    run_medians_ns: list[float] = []
    for _ in range(runs):
        t0 = time.perf_counter_ns()
        for _ in range(iters):
            fn(xs, ys)
        elapsed_ns = time.perf_counter_ns() - t0
        run_medians_ns.append(elapsed_ns / iters)

    run_medians_ns.sort()
    return {
        "ns_per_call_median": round(statistics.median(run_medians_ns), 2),
        "ns_per_call_min": round(run_medians_ns[0], 2),
        "ns_per_call_max": round(run_medians_ns[-1], 2),
        "checksum": round(expected, 6),
        "iters_per_run": iters,
        "runs": runs,
    }


def bench_concurrent_gil_ping(
    fn: Callable[[Any, Any], float],
    xs: Any,
    ys: Any,
    duration_s: float = 1.0,
    compute_threads: int = 2,
) -> dict[str, Any]:
    """Run heavy compute in background threads and measure main-thread event-loop/ping jitter."""
    stop = threading.Event()
    compute_ops = [0] * compute_threads

    def worker(idx: int) -> None:
        count = 0
        while not stop.is_set():
            fn(xs, ys)
            count += 1
        compute_ops[idx] = count

    threads = [threading.Thread(target=worker, args=(i,), daemon=True) for i in range(compute_threads)]
    for t in threads:
        t.start()

    ping_us: list[float] = []
    deadline = time.perf_counter() + duration_s
    while time.perf_counter() < deadline:
        t0 = time.perf_counter_ns()
        time.sleep(0.001)
        # Measure scheduling jitter beyond the requested 1 ms sleep (proxy for /ping tail latency).
        overhead_us = max(0.0, (time.perf_counter_ns() - t0) / 1000.0 - 1000.0)
        ping_us.append(overhead_us)

    stop.set()
    for t in threads:
        t.join(timeout=5.0)

    ping_us.sort()
    return {
        "compute_threads": compute_threads,
        "compute_ops_total": sum(compute_ops),
        "ping_jitter_p50_us": round(percentile(ping_us, 50.0), 2),
        "ping_jitter_p95_us": round(percentile(ping_us, 95.0), 2),
        "ping_jitter_p99_us": round(percentile(ping_us, 99.0), 2),
        "ping_samples": len(ping_us),
    }


def main() -> int:
    parser = argparse.ArgumentParser(description="Boelen S5 compute benchmark runner")
    parser.add_argument("--n", type=int, default=10_000, help="vector length")
    parser.add_argument("--warmup", type=int, default=5, help="warm-up calls per kernel")
    parser.add_argument("--iters", type=int, default=50, help="calls per measurement run")
    parser.add_argument("--runs", type=int, default=3, help="independent repetitions")
    parser.add_argument("--gil-duration", type=float, default=1.0, help="concurrent GIL test duration (s)")
    parser.add_argument(
        "--output",
        type=pathlib.Path,
        default=None,
        help="output JSON path (default: benches/results/s5/<timestamp>.json)",
    )
    args = parser.parse_args()

    n = args.n
    xs_arr = array.array("d", [float(i % 100) * 0.5 for i in range(n)])
    ys_arr = array.array("d", [float((i + 7) % 100) * 0.25 for i in range(n)])
    xs_list = list(xs_arr)
    ys_list = list(ys_arr)

    kernels: dict[str, dict[str, Any]] = {}

    # Windows keeps loaded DLLs locked until process exit; ignore_cleanup_errors prevents spurious failure.
    with tempfile.TemporaryDirectory(prefix="boelen_s5_", ignore_cleanup_errors=True) as tmp:
        # 1. Pure Python
        kernels["pure_python"] = {
            "status": "OK",
            "array_d": bench_single_threaded(pure_dot, xs_arr, ys_arr, args.warmup, args.iters, args.runs),
            "list_float": bench_single_threaded(pure_dot, xs_list, ys_list, args.warmup, args.iters, args.runs),
            "concurrent_ping": bench_concurrent_gil_ping(pure_dot, xs_arr, ys_arr, args.gil_duration),
        }

        # 2. Boelen @native(in_process=True, release_gil=True) C11
        lib, compiler, err = compile_boelen_native(pathlib.Path(tmp))
        if lib is None:
            kernels["boelen_native_c11"] = {"status": "SKIPPED", "reason": err}
        else:
            boelen_fn = make_boelen_native_fn(lib)
            kernels["boelen_native_c11"] = {
                "status": "OK",
                "compiler": compiler,
                "array_d": bench_single_threaded(boelen_fn, xs_arr, ys_arr, args.warmup, args.iters, args.runs),
                "list_float": bench_single_threaded(boelen_fn, xs_list, ys_list, args.warmup, args.iters, args.runs),
                "concurrent_ping": bench_concurrent_gil_ping(boelen_fn, xs_arr, ys_arr, args.gil_duration),
            }

        # 3. Cython (optional)
        cy_mod, cy_err = try_import_module("kernel_cython")
        if cy_mod is None:
            kernels["cython"] = {"status": "SKIPPED", "reason": cy_err}
        else:
            kernels["cython"] = {
                "status": "OK",
                "array_d": bench_single_threaded(cy_mod.dot_product_buffer, xs_arr, ys_arr, args.warmup, args.iters, args.runs),
                "list_float": bench_single_threaded(cy_mod.dot_product_list, xs_list, ys_list, args.warmup, args.iters, args.runs),
                "concurrent_ping": bench_concurrent_gil_ping(cy_mod.dot_product_buffer, xs_arr, ys_arr, args.gil_duration),
            }

        # 4. mypyc (optional)
        mp_mod, mp_err = try_import_module("kernel_mypyc")
        if mp_mod is None or getattr(mp_mod, "__file__", "").endswith(".py"):
            kernels["mypyc"] = {
                "status": "SKIPPED",
                "reason": mp_err or "kernel_mypyc is not compiled with mypyc (.so/.pyd missing)",
            }
        else:
            kernels["mypyc"] = {
                "status": "OK",
                "array_d": bench_single_threaded(mp_mod.dot_product_array, xs_arr, ys_arr, args.warmup, args.iters, args.runs),
                "list_float": bench_single_threaded(mp_mod.dot_product_list, xs_list, ys_list, args.warmup, args.iters, args.runs),
                "concurrent_ping": bench_concurrent_gil_ping(mp_mod.dot_product_array, xs_arr, ys_arr, args.gil_duration),
            }

        # 5. PyO3 + maturin (optional)
        rs_mod, rs_err = try_import_module("boelen_s5_pyo3")
        if rs_mod is None:
            kernels["pyo3_maturin"] = {"status": "SKIPPED", "reason": rs_err}
        else:
            kernels["pyo3_maturin"] = {
                "status": "OK",
                "array_d": bench_single_threaded(rs_mod.dot_product_buffer, xs_arr, ys_arr, args.warmup, args.iters, args.runs),
                "list_float": bench_single_threaded(rs_mod.dot_product_list, xs_list, ys_list, args.warmup, args.iters, args.runs),
                "concurrent_ping": bench_concurrent_gil_ping(rs_mod.dot_product_buffer, xs_arr, ys_arr, args.gil_duration),
            }

    ts = dt.datetime.now(dt.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out_path = args.output or (REPO_ROOT / "benches" / "results" / "s5" / f"{ts}.json")
    out_path.parent.mkdir(parents=True, exist_ok=True)

    payload = {
        "scenario": "s5_compute_in_process",
        "timestamp_utc": dt.datetime.now(dt.timezone.utc).isoformat(),
        "commit_sha": get_commit_sha(),
        "command": " ".join(sys.argv),
        "environment": {
            "os": platform.system(),
            "os_release": platform.release(),
            "arch": platform.machine(),
            "cpu_count": os.cpu_count(),
            "python_version": sys.version,
        },
        "params": {
            "n": n,
            "warmup": args.warmup,
            "iters": args.iters,
            "runs": args.runs,
            "gil_duration_s": args.gil_duration,
        },
        "kernels": kernels,
    }
    out_path.write_text(json.dumps(payload, indent=2), encoding="utf-8")
    print(f"Wrote S5 results to {out_path}")
    for name, info in kernels.items():
        if info["status"] != "OK":
            print(f"  - {name}: SKIPPED ({info['reason']})")
        else:
            a = info["array_d"]["ns_per_call_median"]
            l = info["list_float"]["ns_per_call_median"]
            p99 = info["concurrent_ping"]["ping_jitter_p99_us"]
            print(f"  - {name}: array('d')={a:.1f} ns | list[float]={l:.1f} ns | ping_jitter_p99={p99:.1f} us")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
