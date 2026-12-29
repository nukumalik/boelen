# Changelog

All notable changes to Boelen are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-29

### Added
- Real benchmark harness in `benches/harness/run_all.py` supporting `--mode {smoke,ci,full}` and `--output benches/results/bench-results.json` with environment metadata and honest `PASS` / `FAIL` / `SKIPPED` reporting.
- Exact `cl100k_base` token efficiency check in `benches/harness/token_ratio.py` using `tiktoken`, comparing paired Boelen vs standard Python fixtures in `benches/fixtures/`.
- Deterministic `@native` stripped `--release` binary size checker in `benches/harness/binary_size.py` (`< 20 MB`).
- Two-track GitHub Actions workflows: hard-gate `.github/workflows/ci.yml` and report-only `.github/workflows/bench.yml`.
- GitHub Actions release workflow (`.github/workflows/release.yml`) triggered on `v*` tags for Linux `x86_64`, macOS `arm64`, and Windows `x86_64` with `SHA256SUMS.txt`.
- Benchmark guide (`benches/README.md`) and benchmark anchor/highlights section in `README.md`.
- Community health and licensing files (`LICENSE-MIT`, `LICENSE-APACHE`, `CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md`, `CODE_OF_CONDUCT.md`, issue templates, and PR template).
- **Phase 0 & 1:** Workspace scaffold (`boelen-platform`, `boelen-manifest`, `boelen-frontend`, `boelen-types`, `boelen-ir`, `boelen-codegen-c`, `boelen-rt`, `boelen-cli`), platform SHM abstraction, manifest schemas, `boelen doctor`, C11 codegen, and Tier 1 conformance tests.
- **Phase 2:** Epoch Arena, `BoelenVal`, colorless async runtime, `axum`/`tokio` HTTP surface (`boelen-http`), ASGI bridge, and `boelen dev` Type Profiler.
- **Phase 3:** 64-byte cache-line-aligned `BoelenMailDesc` mailbox ring, warm spare supervisor pool, zero-copy Arrow/DLPack SHM IPC (`BLNA` framing), IR splitter, loop inversion pass, traceback formatting, and `boelen-pkg`.
- **Phase 4:** In-memory JIT fallback (`boelen-jit`), `arc-swap` hot-swap slot, epoch crash replay (`.bcrash`), sandbox enforce gate, split-cell build, and `boelen doctor --perf`.
- **Documentation:** Diátaxis documentation suite under `docs/` covering tutorials, how-to guides, reference, and architecture explanation.

### Fixed
- Omit `-lm` in `boelen-codegen-c` when `clang`/`gcc` targets Windows MSVC (`-dumpmachine` check with `!cfg!(target_os = "windows")` fallback), fixing `LNK1181: cannot open input file 'm.lib'` on Windows.
- Dev watcher shutdown handling, `boelen doctor` link, honest benchmark/task reporting, CI C11 compiler check, and security tests (`20d1ad2`).
- Lexical scoping, C11 semantics, strict JIT fallback, range/dict/rules soundness, and lockfile validation (`ad3966b`).
- C-ABI alignment assertions, lock-free MPMC mailbox, `RateLimiter` CAS, ASGI bounds checking, and persistent Python worker handling (`02e21ae`).
- SHM frame bounds, path/flag validation, fail-closed sandbox gate, SHA-256 verification, and unused dependency cleanup (`b49febc`).
