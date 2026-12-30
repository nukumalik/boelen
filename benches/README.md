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

## 5-Scenario Fair-Play Suite (`docs/project/benchmark-spec.md`)

Harness berdampingan dengan `benches/harness/` lama (tanpa mengubah `.github/workflows/bench.yml`):

- `benches/run_all.sh` — orkestrator CPU pinning, warm-up 15s, measurement 60s, 3x repetisi, output JSON ke `benches/results/<scenario>/<timestamp>.json`.
- `benches/docker-compose.yml` — isolasi SUT via `profiles:` (`boelen`, `uvicorn`, `granian`, `nginx-granian`, `granian-redis`, `loadgen`), `shm_size: "256mb"` pada Boelen, dan `cpuset` terparameterisasi (`SUT_CPUS`, `LOADGEN_CPUS`).
- `crates/boelen-http/examples/bench_server.rs` — *thin wrapper* di atas modul publik `boelen-http` (`edge_guard_middleware`, `SurrogateCache`, `ShmInvalidationBus`, `AsgiBridge` → `runtime/py_worker/asgi_host.py`). Selalu dikompilasi dengan `--release` pada `Dockerfile.boelen`.
- `benches/workloads/s3_chunked_verifier.py` — companion raw-socket verifier untuk mengirim `Transfer-Encoding: chunked` nyata **tanpa** `Content-Length` (karena `k6` / Go `net/http` otomatis menambahkan `Content-Length`).
- `benches/workloads/s4_stampede.js` — pengecekan *read-your-writes* deterministik di dalam VU yang sama (`version >= committedVersion`) untuk memverifikasi `stale_reads == 0`.
- `benches/fixtures/compute_kernels/` — 5 kernel S5 (Pure Python, Boelen `@native(in_process=True)` C11 `.so`/`.dll`, Cython, mypyc, PyO3+maturin) + runner `run_s5.py`.

```bash
# Default host 8+ vCPU (SUT: 0-3, loadgen: 4-7)
./benches/run_all.sh s1 boelen
./benches/run_all.sh s2 boelen
./benches/run_all.sh s3 nginx-granian
./benches/run_all.sh s4 boelen

# Host lokal 4 vCPU (mis. WSL2)
SUT_CPUS=0-1 LOADGEN_CPUS=2-3 ./benches/run_all.sh s1 boelen

# Skenario 5 (jalan langsung di lokal tanpa Docker)
python benches/fixtures/compute_kernels/run_s5.py
```

## Latest Results

<!-- BENCH:START -->
Latest run: `commit ff65126` · `--mode full` · `2026-12-29T10:40:41.838956+00:00` · **PASS=4** / **FAIL=2** / **SKIPPED=4**

| ID | Benchmark | Target | Status | Details |
| :--- | :--- | :--- | :--- | :--- |
| `cold_start` | Cold Start (@native API & CLI) | `< 40 ms` | **FAIL** | `519.76 ms` median (`target/release/boelen.exe`) |
| `ram_baseline` | RAM Baseline (Core Cell @native) | `< 25 MB` | **PASS** | `6.34 MB` idle / `6.55 MB` post-warmup (1000 req) |
| `ram_under_load` | RAM Under Load (Epoch Arena) | `flat RSS drift (< 5 MB)` | **PASS** | `+0.17 MB` drift (`6.55` -> `6.72 MB`, 50000 req) |
| `http_throughput` | HTTP/JSON Throughput vs FastAPI/Uvicorn | `>= 5x FastAPI` | **FAIL** | `3.82x` (`2937.9` vs `769.02` RPS on `/checkout`) |
| `compute_microbench` | Compute Micro-Benchmark (@native vs CPython) | `> 1x CPython (report ratio)` | **SKIPPED** | no C11 compiler found on PATH (clang/gcc/zig); CPython baseline recorded |
| `shm_bridge_latency` | SHM Bridge Latency (@native -> @py) | `< 100 us` | **PASS** | Arrow zero-copy test PASS vs `960.20 us` JSON IPC (1,000 rows) |
| `loop_inversion_batching` | Auto Loop-Inversion Batching | `batch >> per-item crossings` | **PASS** | `545.08x` speedup (`0.87 ms` median batch) |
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
