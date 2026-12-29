# End-to-End Implementation Plan: Boelen v0.1

| Attribute | Detail |
| :--- | :--- |
| **Source Specification** | [spec.md](./spec.md) (Draft v0.1 — Complete Blueprint) |
| **Target Audience** | Solo developer + AI coding agent |
| **OS Strategy** | Strict cross-platform from day one (`linux`, `macos`, `windows`) |
| **Implementation Stack** | Pure Rust Cargo workspace (`crates/boelen-*`), `ruff_python_parser`, `Boelen IR → C11`, `libboelen_rt.a`, `axum`/`hyper` + `tokio`, standalone CPython sidecar (Arrow/DLPack SHM), Cranelift JIT (Phase 4) |
| **Target Python** | CPython 3.11–3.15 sidecar (no compile-time `pyo3` linking) |
| **Atomic Task List** | [tasks.md](./tasks.md) |

---

## 1. Locked Architecture Decisions

1. **Pure Rust Compiler & Monorepo** — All of Layer 2 (parser frontend, type checker, graph splitter, IR, C11 emitter, auto-shim) and Layer 3 core runtime (`libboelen_rt.a`) live in a single Cargo workspace.
2. **Parser Frontend: `ruff_python_parser`** — Uses a fast, modern Rust parser instead of writing a Python lexer/parser from scratch, while enforcing Boelen Tier 1–3 subset rules.
3. **Release Codegen: `Boelen IR → C11` + `#line` Directives** — Portable across `x86_64`, `arm64`, and `wasm32` without massive LLVM C++ dependencies and without fighting the borrow checker in generated code. C11 toolchains are invoked via the `cc` crate (`clang`/`gcc`/`cl.exe`), with optional `zig cc` support as a zero-config cross-compiler.
4. **Cross-Platform From Day One (`OsPlatform` Trait)** — No direct POSIX/Windows syscalls outside `boelen-platform`. CI runs a 3-OS matrix (`ubuntu-latest`, `macos-latest`, `windows-latest`) starting in Phase 0.
5. **HTTP & ASGI Host: `axum`/`hyper` + `tokio`** — `@native` routers and middleware run directly on Tokio; existing FastAPI/Flask/Django apps connect via a Uvicorn-free ASGI/WSGI bridge protocol to CPython workers.
6. **Standalone `@py` Sidecar Subprocess** — No static `libpython` linking via `pyo3`. Communication uses shared memory + a 64-byte `BoelenMailDesc` lock-free mailbox + Apache Arrow IPC / DLPack C-ABI, so one Boelen binary can talk to any CPython 3.11–3.15 on the user's machine.
7. **Staged Dual-Gear Dev Backend** — Phases 1–3 use fast incremental C11 compilation/running; Phase 4 adds **Cranelift JIT (`boelen-jit`)**, **3-Zone Hot-Swap (`ArcSwap`)**, and **Dual-Track Shadow-Compile** to hit the `< 100 ms` hot-reload target.
8. **Current Local Environment (Baseline)** — `rustc 1.100.1`, `cargo 1.100.1`, `Python 3.15.3`, `git`, `uv 0.14.0`, `zig 0.17.1`, and `gcc 16.2.0` (MinGW-W64 UCRT) are installed and detected in `PATH`.

---

## 2. Workspace Architecture (Cargo Monorepo)

```text
boelen/
├── Cargo.toml                  # Workspace root (resolver = "2")
├── Cargo.lock
├── .github/workflows/ci.yml    # Matrix: ubuntu-latest, macos-latest, windows-latest
├── docs/
│   ├── README.md
│   ├── glossary.md
│   ├── tutorials/
│   ├── how-to/
│   ├── reference/
│   ├── explanation/
│   └── project/
│       ├── spec.md
│       ├── plan.md
│       └── tasks.md
├── crates/
│   ├── boelen-platform/        # OsPlatform trait: ShmRegion, WorkerSupervisor, SandboxPolicy
│   ├── boelen-manifest/        # Parser/serializer for boelen.toml, boelen.lock, .boelen/types.lock
│   ├── boelen-frontend/        # ruff_python_parser -> Boelen AST, UPPERCASE const, boundary types
│   ├── boelen-types/           # Type inference, Smart Type Lowering, Unified Shape Struct, Range Analysis
│   ├── boelen-ir/              # Boelen IR, Graph Splitter (@native vs @py), Loop-Inversion pass
│   ├── boelen-codegen-c/       # IR -> C11 emitter + #line + .bsmap compact source map
│   ├── boelen-rt/              # libboelen_rt.a: Epoch Arena, BoelenVal, Tokio colorless async, Mailbox ABI
│   ├── boelen-http/            # Pluggable http-surface (axum/hyper) + ASGI/WSGI bridge protocol
│   ├── boelen-pybridge/        # Sidecar launcher, Arrow/DLPack SHM, .pyi auto-shim, crash supervisor
│   ├── boelen-jit/             # (Phase 4) Cranelift JIT backend + 3-Zone Hot-Swap (ArcSwap)
│   ├── boelen-pkg/             # uv/cargo wrapper, Smart Native Substitution, ~/.boelen/store/
│   └── boelen-cli/             # `boelen` binary: init, dev, add, doctor, build, replay
├── runtime/
│   ├── boelen_rt.h             # C11 ABI header for generated code & libboelen_rt.a
│   └── py_worker/              # Minimal Python scripts/modules for @py sidecar & ASGI worker
├── tests/
│   ├── conformance/            # Tier 1 (@native), Tier 2 (@py fallback), Tier 3 (rejected) tests
│   ├── security/               # Capability Lock enforcement tests (eval, net, fs, mem, timeout)
│   └── e2e/                    # Full-stack app fixtures (checkout API, FastAPI ASGI, pandas SHM)
└── benches/
    └── harness/                # Benchmarks: cold start, RSS, binary size, HTTP wrk/oha, SHM latency, token ratio
```

### Crate Dependency Graph

```mermaid
flowchart TB
    CLI["boelen-cli"]
    PKG["boelen-pkg"]
    MAN["boelen-manifest"]
    PLAT["boelen-platform"]
    FE["boelen-frontend"]
    TY["boelen-types"]
    IR["boelen-ir"]
    CC["boelen-codegen-c"]
    JIT["boelen-jit (Phase 4)"]
    RT["boelen-rt (libboelen_rt.a)"]
    HTTP["boelen-http"]
    PY["boelen-pybridge"]

    CLI --> PKG & MAN & FE & TY & IR & CC & JIT & HTTP & PY & PLAT
    PKG --> MAN & PLAT
    FE --> MAN
    TY --> FE & MAN
    IR --> TY
    CC --> IR
    JIT --> IR & RT
    HTTP --> RT & PY
    PY --> RT & PLAT & MAN
    RT --> PLAT
```

---

## 3. Cross-Platform Strategy (`boelen-platform`)

| Trait Abstraction | Linux (`x86_64`/`aarch64`) | macOS (`x86_64`/`arm64`) | Windows (`x86_64`/`arm64`) |
| :--- | :--- | :--- | :--- |
| `ShmRegion` | `shm_open` + `ftruncate` + `mmap` (`MAP_SHARED`) | `shm_open` + `ftruncate` + `mmap` (`MAP_SHARED`) | `CreateFileMappingW` + `MapViewOfFile` |
| `WorkerSupervisor` | `pidfd_open` / `waitpid` + `SIGKILL` | `kqueue` (`EVFILT_PROC`) / `waitpid` + `SIGKILL` | Job Objects + I/O Completion Port + `TerminateProcess` |
| `SandboxPolicy` (Enforce) | `seccomp-bpf` + Landlock LSM + `rlimit` | Seatbelt (`sandbox-exec` profile) + `rlimit` | Job Object limits + Restricted Token / AppContainer fallback |
| `Signal & Draining` | `SIGTERM`/`SIGINT` via Tokio signal | `SIGTERM`/`SIGINT` via Tokio signal | Ctrl-C / Console handler via Tokio signal |
| `Hardlink Store` | `std::fs::hard_link` (`~/.boelen/store`) | `std::fs::hard_link` (`~/.boelen/store`) | `std::fs::hard_link` (`%USERPROFILE%\.boelen\store`) |

> **CI Note:** Every new feature in `boelen-platform` and `boelen-pybridge` must include unit/integration tests passing on all three OSes in `.github/workflows/ci.yml`.

---

## 4. End-to-End Roadmap by Phase & Vertical Slice MVP

### Phase 0 — Foundation, Scaffolding & Cross-Platform Harness
- **Goal:** Set up the Git repository, 12-crate Cargo workspace (initial stubs), C11 toolchain detection (`cc` + `zig cc`), initial `OsPlatform` trait, and 3-OS GitHub Actions matrix.
- **Vertical Slice Exit Criteria:** `cargo test --workspace` passes on Linux, macOS, and Windows; `boelen --version` and `boelen doctor` run and report status for `rustc`, `python`, C11 compiler, and `uv`.

### Phase 1 — Core Language, Smart Type Lowering & AOT C11 Compiler
- **Goal:** Compile Tier 1 Pythonic programs into native C11 binaries linked with `libboelen_rt.a`.
- **Key Scope:**
  - Tier 1 subset: `int` (`i64` + auto-`BigInt` hook), `float` (`f64`), `bool`, `str` (`Arc<str>`), `bytes`, `list[T]`, `dict` (*Unified Shape Struct* vs `HashMap`), `T | None`, `@dataclass`, single-inheritance `class`, `if`/`for`/`while`/`match`, comprehensions, `f-string`, `with`, `try/except/finally`.
  - `UPPER_SNAKE_CASE` = deeply immutable `const` (`.rodata` / `OnceLock` for `env()`), everything else is `let` with *auto-mutability inference*.
  - Basic Range Analysis to elide overflow checks in loops.
  - C11 emitter + `#line` directives + basic `.bsmap` source maps.
  - CLI `boelen init <name>`, `boelen build --release` (core cell), and CLI runner (`cli-surface`).
- **Vertical Slice Exit Criteria:** The `calc_total` example from spec §6 compiles to a native binary on all 3 OSes, `cold start < 40 ms`, binary size `< 20 MB`, and **100% of Tier 1 Conformance Tests** pass.

### Phase 2 — Native Runtime Core, `http-surface` & ASGI/WSGI Bridge
- **Goal:** Bring *Epoch-Scoped Region Memory*, *Colorless Tokio Async*, the `@native` HTTP/JSON router, and the ASGI/WSGI host online so existing FastAPI/Flask apps run behind the Rust router.
- **Key Scope:**
  - Bump arena `EpochArena` with O(1) per-request reset + *auto-promotion* for values escaping an epoch.
  - `BoelenVal` (16-byte tagged enum) as a lightweight mixed-type fallback.
  - `boelen-http` powered by `axum`/`hyper` + `tokio` (`@app.get`, `@app.post`, JSON auto-struct zero-copy serialization, rate-limit/timeout middleware).
  - Uvicorn-free ASGI/WSGI bridge protocol to a minimal CPython worker via temporary pipe/socket (upgraded to SHM in Phase 3).
  - `boelen dev` v1 (file watcher + incremental fast C11 rebuild + *Type Profiler* writing `.boelen/types.lock` in `observe` mode).
- **Vertical Slice Exit Criteria:** `@native` `/checkout` endpoint reaches `≥ 5×` the FastAPI/Uvicorn 1-core baseline with idle RAM `< 25 MB`; a sample FastAPI app runs end-to-end behind the Rust host.

### Phase 3 — `@py` Escape Hatch, Zero-Copy SHM, Auto-Shim & Loop-Inversion
- **Goal:** Integrate the fully isolated CPython sidecar, *64-byte `BoelenMailDesc` lock-free mailbox*, Arrow/DLPack SHM, `.pyi` *Auto-Shim*, and the *Loop-Inversion* pass.
- **Key Scope:**
  - Byte-level `BoelenMailDesc` (64 bytes, cache-line-aligned) + 8-byte `trace_span` causal tracing.
  - *Priority lanes*, *backpressure*, *timeout supervisor* (`SIGKILL` / `TerminateProcess`), *warm spare pool* (`< 50 ms` recovery), and *circuit breaker* (3× consecutive crashes).
  - Apache Arrow IPC & DLPack descriptor passing over `ShmRegion` (`mmap` / `CreateFileMappingW`).
  - Automatic Graph Splitter (`@native` vs `@py`) + **Auto Loop-Inversion & Speculative Batching** (1× crossing per batch).
  - `boelen add <package>` backed by `uv` + `~/.boelen/store/` content-addressed store + Smart Native Substitution + `.pyi` auto-shim generator (with AST/introspection fallback → `.boelen/stubs/<package>.pyi`).
  - *Unified Pythonic Traceback* across `@native` ↔ `@py` + *AI-Ready Compact Diagnostics* format.
- **Vertical Slice Exit Criteria:** The `analyze_trend(df: DataFrame)` example using `pandas` runs zero-copy over Arrow; SHM bridge latency `< 100 µs`; killing a `@py` worker mid-request never drops the core server (`< 50 ms` recovery).

### Phase 4 — Dual-Gear Cranelift JIT, Hot-Swap, Security Lock & Split-Cell Release
- **Goal:** Complete the Expo-grade DX, supply-chain security, and Split-Cell production builds.
- **Key Scope:**
  - `boelen-jit` using Cranelift (in-memory `Boelen IR` compilation) for `< 100 ms` hot reload.
  - **3-Zone Hot-Swap** (Zone A persistent host & warm AI models, Zone B `ArcSwap` + *Zero-Drop Draining*, Zone C selective `@py` reload).
  - **Dual-Track Dev Server** (background *shadow-compile* thread + real-time diagnostics).
  - **Time-Travel Epoch Replay** (`.boelen/crashes/<id>.bcrash`, auto-redaction of `Secret` fields, `boelen replay <id>`).
  - **Capability Lock Enforcement** (`mode = "enforce"` in `boelen build --release` and CI) via `SandboxPolicy` across 3 OSes.
  - **Split-Cell Deployment + Deep Graph Shaking** (`Core Cell` `@native` ~15 MB + optional `Compute Cell` `@py` over SHM/Unix Socket/internal gRPC).
  - `boelen doctor --perf` displaying the **Migration Heat Map** (top 3–5 hottest Tier 2 functions).
  - Automated CI benchmark & security gate aligned with the DoD table in spec §11.5.
- **Vertical Slice Exit Criteria:** All 10 metrics in DoD table §11.5 pass on the benchmark harness.

---

## 5. Technical Risk Management & Mitigations

| Risk | Impact | Primary Mitigation |
| :--- | :--- | :--- |
| **Sandbox behavior differences on macOS/Windows vs Linux** | High | `SandboxPolicy` reports actual capability (`Full` / `Restricted` / `Partial`); Windows uses Job Objects + Restricted Token and surfaces gaps explicitly in `boelen doctor`. |
| **Missing C11 compiler on Windows user machines** | Medium | `boelen doctor` detects `cl.exe`/`clang`/`gcc`/`zig`; prints a one-command install instruction and supports `zig cc` as a portable fallback. |
| **Arrow/DLPack ABI drift across Python 3.11–3.15** | High | Rely solely on stable binary **Apache Arrow IPC** & **DLPack** v0.8/v1.0 C structs (no internal CPython structs), tested across a multi-version fixture matrix. |
| **`@native` binary size exceeding `< 20 MB`** | Medium | Gate `boelen-rt` behind feature flags (`http`, `asgi`, `pybridge`, `jit`), enable `lto = "thin"`, optional `opt-level = "s"`/`"z"`, and `strip = true` in release profiles. |
| **Cranelift JIT complexity for all Tier 1 features** | Medium | Target a hot-reloadable subset in Phase 4; fall back transparently to incremental C11 compilation for IR features not yet supported by JIT. |

---

## 6. Verification Targets & Definition of Done (v0.1)

Referencing [spec.md §11.5](./spec.md) directly:

| Metric | v0.1 Target | Measurement Method (`benches/harness`) |
| :--- | :--- | :--- |
| Cold Start (`@native` API / CLI) | `< 40 ms` | `hyperfine` 50 runs of `--release` binary |
| Baseline RAM (`Core Cell` `@native`) | `< 25 MB` | Process RSS after 5 s idle |
| Binary Size (`--release`) | `< 20 MB` | Stripped binary file size for pure `@native` service |
| HTTP/JSON Throughput (`@native`) | `≥ 5×` FastAPI/Uvicorn | `oha` / `wrk` JSON echo, 1 CPU core |
| SHM Bridge Latency (`@native` → `@py`) | `< 100 µs` | Microbenchmark of 10,000 64-byte `BoelenMailDesc` roundtrips |
| Hot Reload (`boelen dev`) | `< 100 ms` | End-to-end timer from file save to active route swap |
| `@py` Worker Crash Recovery | `< 50 ms` | Inject `SIGKILL` / `TerminateProcess` under load |
| AI Token Efficiency | `≤ 1.05×` standard Python | `cl100k_base` token count on equivalent CRUD app |
| Tier 1 Conformance Tests | `100%` passing | `cargo test --test conformance` across 3 OSes |
| Security Enforcement Gate | `0` illegal escapes | `cargo test --test security` (`mode = "enforce"`) |
