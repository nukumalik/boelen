# Boelen Benchmarks

Sistem benchmark nyata untuk repo `boelen` sesuai `docs/project/spec.md §11.5`.

Semua skrip di `benches/harness/` **tidak pernah** meng-hardcode status `PASS`/`READY` atau rasio palsu. Jika compiler C11, tool beban HTTP, paket Python, atau fitur runtime tertentu belum tersedia di mesin lokal, skenario terkait akan ditandai **`SKIPPED`** secara eksplisit beserta alasannya.

## Menjalankan di Lokal

Gunakan `python` (atau `python3` di Linux/macOS):

```bash
# Cek efisiensi token Boelen vs Python standar (cl100k_base via tiktoken)
python benches/harness/token_ratio.py

# Cek ukuran binary @native --release stripped (< 20 MB)
python benches/harness/binary_size.py --max-mb 20

# Benchmark cepat (dipakai di CI hard-gate)
python benches/harness/run_all.py --mode smoke --output benches/results/bench-results.json

# Benchmark menengah (5 warmup, 15 iterasi + RSS drift 5.000 request)
python benches/harness/run_all.py --mode ci --output benches/results/bench-results.json

# Benchmark penuh (5 warmup, 20 iterasi, ke-10 skenario)
python benches/harness/run_all.py --mode full --output benches/results/bench-results.json
```

Opsional dependensi untuk pengukuran lengkap:
```bash
python -m pip install tiktoken fastapi uvicorn psutil
# Plus compiler C11 (clang / gcc / zig) dan load generator (oha / wrk)
```

## Latest Results

<!-- BENCH:START -->
Latest run: `commit 20d1ad2` · `--mode smoke` · `2026-12-29T09:49:53.187528+00:00` · **PASS=3** / **FAIL=1** / **SKIPPED=6**

| ID | Benchmark | Target | Status | Details |
| :--- | :--- | :--- | :--- | :--- |
| `cold_start` | Cold Start (@native API & CLI) | `< 40 ms` | **FAIL** | `513.09 ms` median (`target/debug/boelen.exe`) |
| `ram_baseline` | RAM Baseline (Core Cell @native) | `< 25 MB` | **PASS** | `9.31 MB` idle / `9.67 MB` post-warmup (100 req) |
| `ram_under_load` | RAM Under Load (Epoch Arena) | `flat RSS drift (< 5 MB)` | **SKIPPED** | skipped in smoke mode (run with --mode ci or --mode full) |
| `http_throughput` | HTTP/JSON Throughput vs FastAPI/Uvicorn | `>= 5x FastAPI` | **SKIPPED** | skipped in smoke/ci modes (run with --mode full) |
| `compute_microbench` | Compute Micro-Benchmark (@native vs CPython) | `> 1x CPython (report ratio)` | **SKIPPED** | no C11 compiler found on PATH (clang/gcc/zig); CPython baseline recorded |
| `shm_bridge_latency` | SHM Bridge Latency (@native -> @py) | `< 100 us` | **PASS** | Arrow zero-copy test PASS vs `939.60 us` JSON IPC (1,000 rows) |
| `loop_inversion_batching` | Auto Loop-Inversion Batching | `batch >> per-item crossings` | **PASS** | `338.78x` speedup (`1.26 ms` median batch) |
| `websocket_concurrency` | WebSocket Concurrency (1,000+ connections) | `RSS/conn + echo p99` | **SKIPPED** | boelen-http does not yet expose a WebSocket endpoint |
| `hot_reload` | Hot Reload (boelen dev) | `< 100 ms (DB/@py PID unchanged)` | **SKIPPED** | boelen dev requires C11 compiler for rebuild and does not yet manage live DB/@py worker PIDs |
| `worker_crash_recovery` | Worker @py Crash Recovery (SIGKILL) | `< 50 ms (0 core errors)` | **SKIPPED** | boelen-pybridge::WarmSparePool is currently an in-memory slot pool without OS worker PIDs |
<!-- BENCH:END -->

## Format `benches/results/bench-results.json`

```json
{
  "schema_version": "1.0",
  "mode": "smoke | ci | full",
  "commit_sha": "abc1234",
  "os": "Linux | Darwin | Windows",
  "os_release": "...",
  "arch": "x86_64 | AMD64 | arm64",
  "cpu_count": 4,
  "python_version": "3.12.x",
  "timestamp_utc": "2026-12-29T09:00:00+00:00",
  "tools": {
    "c11_compiler": "/usr/bin/clang",
    "oha": null,
    "tiktoken": true,
    "psutil": true,
    "fastapi": true,
    "uvicorn": true
  },
  "summary": { "pass": 0, "fail": 0, "skipped": 0 },
  "benchmarks": [
    {
      "id": "cold_start",
      "name": "Cold Start (@native API & CLI)",
      "target": "< 40 ms",
      "status": "PASS | FAIL | SKIPPED",
      "reason": "...",
      "metrics": {}
    }
  ]
}
```
