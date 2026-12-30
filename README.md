<div align="left">
    <picture>
        <img alt="Boelen logo" src="./docs/assets/logo.png" width="160">
    </picture>

<h1>Boelen</h1>

[![MIT OR Apache-2.0 Licensed](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-brightgreen.svg?style=flat-square)](./LICENSE-MIT)

</div>

Boelen compiles a Pythonic source language through a pure Rust toolchain (`Boelen IR -> C11`) into native binaries backed by `boelen-rt` and an `axum`/`tokio` HTTP/ASGI server, alongside a CPython sidecar design over shared memory. It is built for developers who want Python syntax with compiled runtime predictability and explicit Rust-checked ABI boundaries.

## Requirements

- Rust toolchain (`rustc` and `cargo`, edition `2024`)
- A C11 compiler (`clang`, `gcc`, or `zig`) for compiling `@native` binaries
- Python (`3.12` in CI; `3.11–3.15` supported for local tooling and `@py` sidecar)
- Optional: `uv` (PyPI resolution for `boelen add`), `tiktoken` (exact `cl100k_base` token check), `fastapi`/`uvicorn`/`psutil`/`oha` (full benchmark suite)

See [Toolchain Setup](./docs/how-to/dev-setup.md) for platform-specific install steps.

## Installation

Build the `boelen` CLI from this checkout:

```bash
cargo build --release -p boelen-cli
```

## Quick start

Verify your local toolchain, then inspect the CLI commands:

```bash
cargo run -p boelen-cli -- doctor
cargo run -p boelen-cli -- --help
```

To initialize, build, and run a project, follow [Build Your First Boelen Project](./docs/tutorials/first-project.md) or check the [CLI Reference](./docs/reference/cli.md).

## Benchmarks

<!-- BENCH:START -->
Latest run (`commit 86283ff`, Linux 7.0.0-1024-azure x86_64, 4 vCPU, `--mode full`; raw output in [bench-results.json](./benches/results/bench-results.json)):

| Benchmark | Target v0.1 | Measured | Status |
| :--- | :--- | :--- | :--- |
| Cold Start (@native API & CLI) | `< 40 ms` | `5.70 ms` median (`target/release/boelen`) | **PASS** |
| RAM Baseline (Core Cell @native) | `< 25 MB` | `5.32 MB` idle / `5.38 MB` post-warmup (1000 req) | **PASS** |
| RAM Under Load (Epoch Arena) | `flat RSS drift (< 5 MB)` | `+0.10 MB` drift (`5.35` -> `5.45 MB`, 50000 req) | **PASS** |
| HTTP/JSON Throughput vs FastAPI/Uvicorn | `>= 5x FastAPI` | `42.91x` (`106396.12` vs `2479.44` RPS on `/checkout`) | **PASS** |
| Compute Micro-Benchmark (@native vs CPython) | `> 1x CPython (report ratio)` | `24.91x` vs CPython | **PASS** |
| SHM Bridge Latency (@native -> @py) | `< 100 us` | Arrow zero-copy test PASS vs `742.78 us` JSON IPC (1,000 rows) | **PASS** |
| Auto Loop-Inversion Batching | `batch >> per-item crossings` | `363.59x` speedup (`0.62 ms` median batch) | **PASS** |

> [!NOTE]
> 3 scenario(s) explicitly marked **`SKIPPED`** in this run (`websocket_concurrency`, `hot_reload`, `worker_crash_recovery`) due to mode limits, missing optional tools, or runtime features still pending implementation.
<!-- BENCH:END -->

Run the checks locally:

```bash
python benches/harness/token_ratio.py
python benches/harness/binary_size.py --max-mb 20
python benches/harness/run_all.py --mode smoke --output benches/results/bench-results.json
```

See [benches/README.md](./benches/README.md) for `--mode ci` and `--mode full` usage and the JSON schema. Scheduled and label-triggered reports run via [.github/workflows/bench.yml](./.github/workflows/bench.yml).

## Documentation

Browse the full documentation hub at [docs/README.md](./docs/README.md):

- **Tutorials:** [Build Your First Boelen Project](./docs/tutorials/first-project.md)
- **How-to guides:** [Toolchain Setup](./docs/how-to/dev-setup.md) · [Add Dependencies](./docs/how-to/add-dependencies.md) · [Dev Server & Type Profiler](./docs/how-to/run-dev-and-hotswap.md) · [Replay a Crash](./docs/how-to/replay-crash.md)
- **Reference:** [CLI](./docs/reference/cli.md) · [Manifest & Lockfiles](./docs/reference/manifest.md) · [C11 Runtime ABI](./docs/reference/runtime-abi.md) · [All 12 Crates](./docs/reference/crates/README.md) · [Glossary](./docs/glossary.md)
- **Explanation:** [3-Layer Architecture](./docs/explanation/architecture.md) · [`@native` vs `@py` & SHM](./docs/explanation/native-vs-py-and-shm.md) · [Runtime Model](./docs/explanation/runtime-model.md)
- **Benchmarks & CI:** [Benchmark Guide](./benches/README.md) · [Smoke Results](./benches/results/bench-results.json) · [CI Gate](./.github/workflows/ci.yml) · [Bench Workflow](./.github/workflows/bench.yml)
- **Project records:** [Specification](./docs/project/spec.md) · [Plan](./docs/project/plan.md) · [Tasks](./docs/project/tasks.md)

## Testing

Commands enforced by [.github/workflows/ci.yml](./.github/workflows/ci.yml):

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`cargo test --workspace` includes compile-time C-ABI layout checks (`BoelenMailDesc == 64 bytes`, `BoelenStrC`, `BoelenBytesC`, `BoelenVecI64`, `BoelenVecF64`).

## Changelog

See [CHANGELOG.md](./CHANGELOG.md).

## Contributing

See [CONTRIBUTING.md](./CONTRIBUTING.md) and our [Code of Conduct](./CODE_OF_CONDUCT.md).

## Security

See [SECURITY.md](./SECURITY.md).

## License

Dual-licensed under either of [MIT](./LICENSE-MIT) or [Apache-2.0](./LICENSE-APACHE), matching [Cargo.toml](./Cargo.toml).
