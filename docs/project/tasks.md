# End-to-End Task Breakdown: Boelen v0.1

This document breaks [plan.md](./plan.md) into atomic tasks ready to be executed by a solo developer + AI coding agent.

**Size Legend:** `S` (≤ 1 hour) · `M` (1–3 hours) · `L` (3–6 hours, ideally split if larger)  
**Execution Rule:** Follow dependency order (`Depends`). Mark a task `[x]` only after `Verify` passes with zero errors.

---

## Phase 0 — Foundation, Scaffolding & Cross-Platform Harness

- [x] **F0-01** `[S]` Initialize Git repository, `.gitignore`, and minimal `README.md`.
  - **Depends:** —
  - **Target:** `.git/`, `.gitignore`, `README.md`
  - **AC:** `target/`, `.boelen/`, `dist/`, and `.bcrash` files are ignored.
  - **Verify:** `git status` is clean after the initial commit.

- [x] **F0-02** `[S]` Set up local Windows toolchain prerequisites (`clang` or `zig`, and `uv`).
  - **Depends:** F0-01
  - **Target:** Local environment (setup documented in [`docs/how-to/dev-setup.md`](../how-to/dev-setup.md))
  - **AC:** At least one C11 compiler (`clang`/`gcc`/`cl.exe`/`zig`) and `uv` are detected on `PATH`.
  - **Verify:** `uv --version` and `(clang --version; zig version)` succeed for at least one compiler.

- [x] **F0-03** `[M]` Create root `Cargo.toml` workspace + 12 crate skeletons (`crates/boelen-*`) with stub `lib.rs`/`main.rs`.
  - **Depends:** F0-01
  - **Target:** `Cargo.toml`, `crates/boelen-{platform,manifest,frontend,types,ir,codegen-c,rt,http,pybridge,jit,pkg,cli}`
  - **AC:** Workspace uses `resolver = "2"`, latest stable edition, and shared `[workspace.dependencies]`.
  - **Verify:** `cargo check --workspace`

- [x] **F0-04** `[M]` Set up 3-OS GitHub Actions CI matrix (`ubuntu-latest`, `macos-latest`, `windows-latest`).
  - **Depends:** F0-03
  - **Target:** `.github/workflows/ci.yml`
  - **AC:** Runs `cargo fmt --check`, `cargo clippy --workspace --all-targets`, and `cargo test --workspace` on all three OSes.
  - **Verify:** Valid YAML workflow (and green on the first GitHub push).

- [x] **F0-05** `[M]` Implement `OsPlatform` trait skeleton (`ShmRegion`, `WorkerSupervisor`, `SandboxPolicy`) in `boelen-platform`.
  - **Depends:** F0-03
  - **Target:** `crates/boelen-platform/src/{lib.rs,shm.rs,supervisor.rs,sandbox.rs,unix.rs,windows.rs}`
  - **AC:** Allocating, writing, reading, and unmapping `ShmRegion` work identically on Linux, macOS, and Windows.
  - **Verify:** `cargo test -p boelen-platform`

- [x] **F0-06** `[M]` Implement `boelen-manifest` for `boelen.toml`, `boelen.lock`, and `.boelen/types.lock` (`boelen-lock/v1`).
  - **Depends:** F0-03
  - **Target:** `crates/boelen-manifest/src/{lib.rs,config.rs,lockfile.rs,types_lock.rs}`
  - **AC:** Round-trip TOML parse & serialize matches spec §10.6 (including `types.*` and `capabilities.*`).
  - **Verify:** `cargo test -p boelen-manifest`

- [x] **F0-07** `[S]` Scaffold `boelen-cli` (`init`, `dev`, `add`, `doctor`, `build`, `replay`) + real `boelen doctor` (checks `rustc`, `python`, C11 compiler, `uv`, and OS sandbox status).
  - **Depends:** F0-05, F0-06
  - **Target:** `crates/boelen-cli/src/{main.rs,commands/doctor.rs,commands/mod.rs}`
  - **AC:** `boelen doctor` prints a clear cross-OS report and exits `0` when the core toolchain is ready.
  - **Verify:** `cargo run -p boelen-cli -- doctor`

---

## Phase 1 — Core Language, Smart Type Lowering & AOT C11 Compiler

- [ ] **F1-01** `[M]` Integrate `rustpython-parser` (spec originally proposed `ruff_python_parser`) in `boelen-frontend` and define `BoelenAst` + span tracking (file, line, col).
  - **Depends:** F0-03
  - **Target:** `crates/boelen-frontend/src/{lib.rs,ast.rs,parser.rs}`
  - **AC:** Parses Tier 1 Pythonic modules, including function type annotations, `@dataclass`, `@native`/`@py` decorators, `match`, comprehensions, and `f-string`.
  - **Status:** Prototype implemented with `rustpython-parser = "0.4"`; some constructs (multi-target assign, `orelse`, format specs) still need full coverage.
  - **Verify:** `cargo test -p boelen-frontend`

- [x] **F1-02** `[S]` Implement `UPPER_SNAKE_CASE` = deeply immutable `const` vs `let` rules + Tier 3 detection (`eval`/`exec`/`compile` in `@native`).
  - **Depends:** F1-01
  - **Target:** `crates/boelen-frontend/src/{rules.rs,diagnostics.rs}`
  - **AC:** Reassigning or mutating `UPPERCASE` contents is rejected with compact (AI-ready) diagnostics.
  - **Verify:** `cargo test -p boelen-frontend -- rules`

- [x] **F1-03** `[M]` Implement `boelen-types`: *boundary-only typing*, local inference, *auto-mutability*, and **Smart Type Lowering** (`int`, `float`, `bool`, `str`, `bytes`, `list[T]`, `T | None`, `dataclass`).
  - **Depends:** F1-02
  - **Target:** `crates/boelen-types/src/{lib.rs,infer.rs,lowering.rs,env.rs}`
  - **AC:** Functions like `calc_total` from spec §6 are fully inferred with zero local variable annotations.
  - **Verify:** `cargo test -p boelen-types`

- [x] **F1-04** `[M]` Implement **Unified Shape Struct** for `dict` with literal keys and auto-fallback to `HashMap<Str, T>`.
  - **Depends:** F1-03
  - **Target:** `crates/boelen-types/src/dict_shape.rs`
  - **AC:** Fixed literal-key `dict` → `AutoStruct` (`Option<T>` if conditional); any dynamic key access/`del` → `HashMap`.
  - **Verify:** `cargo test -p boelen-types -- dict_shape`

- [x] **F1-05** `[M]` Implement basic **Range Analysis** for `int` and overflow-check elimination on safe loops.
  - **Depends:** F1-03
  - **Target:** `crates/boelen-types/src/range.rs`
  - **AC:** `for i in range(0, n)` loops with provably safe bounds are marked `overflow_check = false`.
  - **Verify:** `cargo test -p boelen-types -- range`

- [x] **F1-06** `[M]` Define `BoelenIr` (lightweight SSA/CFG) and lower `BoelenAst` + type info → `BoelenIr` in `boelen-ir`.
  - **Depends:** F1-04, F1-05
  - **Target:** `crates/boelen-ir/src/{lib.rs,ir.rs,lower.rs,printer.rs}`
  - **AC:** Prints deterministic snapshot-testable IR for all Tier 1 control-flow constructs.
  - **Verify:** `cargo test -p boelen-ir`

- [x] **F1-07** `[M]` Implement C11 ABI header `runtime/boelen_rt.h` and minimal `libboelen_rt.a` core (refcounted string/bytes, `Vec<T>`, `HashMap`, `Result`/`Option`, `BigInt` overflow hook).
  - **Depends:** F0-05
  - **Target:** `runtime/boelen_rt.h`, `crates/boelen-rt/src/{lib.rs,ffi.rs,types.rs,bigint.rs}`
  - **AC:** `boelen-rt` builds a `staticlib` (`libboelen_rt.a` / `boelen_rt.lib`) on all 3 OSes.
  - **Verify:** `cargo build -p boelen-rt --release`

- [x] **F1-08** `[L]` Implement **C11 Codegen (`boelen-codegen-c`)** + `#line` directives + compact `.bsmap` source map generator.
  - **Depends:** F1-06, F1-07
  - **Target:** `crates/boelen-codegen-c/src/{lib.rs,emitter.rs,bsmap.rs,toolchain.rs}`
  - **AC:** Emits valid, warning-free C11 (`-Wall -Wextra` / `/W4`), compiles & links automatically via `cc` (plus `zig cc` detection).
  - **Verify:** `cargo test -p boelen-codegen-c`

- [x] **F1-09** `[M]` Wire up `boelen init <name>` and `boelen build --release` (Core Cell, `cli-surface`) in `boelen-cli`.
  - **Depends:** F0-07, F1-08
  - **Target:** `crates/boelen-cli/src/commands/{init.rs,build.rs}`
  - **AC:** `boelen init hello && cd hello && boelen build --release` produces a runnable native binary on all 3 OSes.
  - **Verify:** Integration test `cargo test -p boelen-cli -- init_and_build`

- [ ] **F1-10** `[M]` Create the **Tier 1 Conformance Test Suite** (`tests/conformance/tier1/`), including spec §6 `calc_total`, `UPPERCASE const`, `Unified Shape Struct`, and `match`/`try`/`with`/`f-string`.
  - **Depends:** F1-09
  - **Target:** `tests/conformance/tier1/*`
  - **AC:** 100% of test cases pass with output identical to CPython.
  - **Status:** Partial — 3 fixtures exist (`try_with.py` currently covers `try`/`finally` only, without `except` or `with`). Requires C11 compiler to execute.
  - **Verify:** `cargo test --test conformance_tier1`

---

## Phase 2 — Native Runtime Core, `http-surface` & ASGI/WSGI Bridge

- [x] **F2-01** `[M]` Implement **Epoch-Scoped Region Memory (`EpochArena`)** O(1) bump allocator + 1-step reset + immutable snapshot auto-promotion.
  - **Depends:** F1-07
  - **Target:** `crates/boelen-rt/src/arena.rs`
  - **AC:** Stress test of 100,000 allocate/reset cycles with zero leaks (verified via allocation counter).
  - **Verify:** `cargo test -p boelen-rt -- arena`

- [x] **F2-02** `[S]` Implement `BoelenVal` (16-byte tagged enum) as a lightweight dynamic-type fallback at `@native` boundaries.
  - **Depends:** F1-07
  - **Target:** `crates/boelen-rt/src/value.rs`
  - **AC:** `std::mem::size_of::<BoelenVal>() == 16` enforced via `const_assert!`.
  - **Verify:** `cargo test -p boelen-rt -- value`

- [x] **F2-03** `[M]` Implement **Colorless Async Runtime** (`tokio` task spawner bound to `EpochId` + structured cancellation).
  - **Depends:** F2-01
  - **Target:** `crates/boelen-rt/src/async_rt.rs`
  - **AC:** Cancelling a parent epoch automatically cancels all child tasks and resets the arena safely.
  - **Verify:** `cargo test -p boelen-rt -- async_rt`

- [x] **F2-04** `[M]` Implement `boelen-http` (`http-surface` powered by `axum`/`hyper` + `tokio`): `@app.get`/`@app.post` route registration, JSON auto-struct serializer, timeout & rate-limit middleware.
  - **Depends:** F2-03, F1-08
  - **Target:** `crates/boelen-http/src/{lib.rs,server.rs,router.rs,json.rs,middleware.rs}`
  - **AC:** The `/checkout` endpoint from spec §6 serves HTTP JSON and maps the response to an `AutoStruct`.
  - **Verify:** `cargo test -p boelen-http -- checkout_route`

- [x] **F2-05** `[L]` Implement **ASGI/WSGI Bridge Protocol** (Uvicorn-free) in `boelen-http` + worker `runtime/py_worker/asgi_host.py`.
  - **Depends:** F2-04
  - **Target:** `crates/boelen-http/src/asgi.rs`, `runtime/py_worker/asgi_host.py`
  - **AC:** Simple FastAPI and Flask apps run behind Rust routing/middleware (`GET`/`POST` JSON & query params).
  - **Verify:** `cargo test -p boelen-http -- asgi_bridge`

- [x] **F2-06** `[M]` Implement `boelen dev` v1: file watcher, incremental fast C11 rebuild, and automatic **Type Profiler** writing `.boelen/types.lock` (`mode = "observe"`).
  - **Depends:** F2-04, F0-06
  - **Target:** `crates/boelen-cli/src/commands/dev.rs`, `crates/boelen-rt/src/profiler.rs`
  - **AC:** Sending a request to the dev server produces valid `[types.*]` entries in `.boelen/types.lock`.
  - **Verify:** `cargo test -p boelen-cli -- dev_type_profiler`

---

## Phase 3 — `@py` Escape Hatch, Zero-Copy SHM, Auto-Shim & Loop-Inversion

- [x] **F3-01** `[M]` Implement byte-level **`BoelenMailDesc` (64 bytes, cache-line-aligned)** + lock-free mailbox ring buffer (priority lanes & backpressure) in `boelen-rt`.
  - **Depends:** F2-01, F0-05
  - **Target:** `crates/boelen-rt/src/mailbox.rs`
  - **AC:** `size_of::<BoelenMailDesc>() == 64` & `align_of::<BoelenMailDesc>() == 64`; MPSC/SPMC concurrency tests pass.
  - **Verify:** `cargo test -p boelen-rt -- mailbox`

- [x] **F3-02** `[M]` Implement cross-OS `WorkerSupervisor` (Linux `pidfd`/`SIGKILL`, macOS `kqueue`/`SIGKILL`, Windows Job Objects/`TerminateProcess`) + **warm spare pool** + **circuit breaker** (3× crashes).
  - **Depends:** F0-05, F3-01
  - **Target:** `crates/boelen-pybridge/src/{supervisor.rs,pool.rs,breaker.rs}`
  - **AC:** Killing a worker while `CLAIMED` transitions the slot to `CRASHED`, returns a structured error to Tokio, and activates a warm spare in `< 50 ms`.
  - **Verify:** `cargo test -p boelen-pybridge -- crash_recovery`

- [x] **F3-03** `[L]` Implement **Arrow IPC & DLPack Zero-Copy SHM** between Rust `boelen-pybridge` and `runtime/py_worker/worker.py`.
  - **Depends:** F3-01, F3-02
  - **Target:** `crates/boelen-pybridge/src/shm_ipc.rs`, `runtime/py_worker/{worker.py,shm_codec.py}`
  - **AC:** Passes `DataFrame`/`Tensor` via `mmap` / `CreateFileMappingW` without JSON serialization; 64-byte descriptor roundtrip `< 100 µs`.
  - **Verify:** `cargo test -p boelen-pybridge -- arrow_zero_copy`

- [x] **F3-04** `[M]` Implement automatic **Graph Splitter** (`@native` vs `@py`) in `boelen-ir` + Tier 1/2/3 classification.
  - **Depends:** F1-06, F3-03
  - **Target:** `crates/boelen-ir/src/splitter.rs`
  - **AC:** Functions calling dynamic modules (`pandas`, `scipy`, `eval`) are automatically isolated into the `@py` zone and logged with reasons in `types.lock`.
  - **Verify:** `cargo test -p boelen-ir -- splitter`

- [x] **F3-05** `[M]` Implement **Auto Loop-Inversion & Speculative Batching** pass in `boelen-ir` (1× SHM crossing per batch for `@py` loops).
  - **Depends:** F3-04, F3-03
  - **Target:** `crates/boelen-ir/src/loop_inversion.rs`
  - **AC:** A 10,000-item loop calling a batchable `@py` function compresses to 1 mailbox crossing.
  - **Verify:** `cargo test -p boelen-ir -- loop_inversion`

- [x] **F3-06** `[M]` Implement **Unified Pythonic Traceback** (8-byte `trace_span` causal tracing + `.bsmap`) and **AI-Ready Compact Diagnostics**.
  - **Depends:** F1-08, F3-03
  - **Target:** `crates/boelen-rt/src/traceback.rs`, `crates/boelen-pybridge/src/error_map.rs`
  - **AC:** Exceptions inside `@py` workers surface as one unified `.py` traceback pointing back to the `@native` caller line.
  - **Verify:** `cargo test -p boelen-pybridge -- unified_traceback`

- [x] **F3-07** `[L]` Implement `boelen-pkg` & `boelen add <package>`: `uv` resolver + `~/.boelen/store/` content-addressed hardlink store + **Smart Native Substitution** + **Auto-Shim `.pyi`** (with AST/introspection fallback → `.boelen/stubs/<package>.pyi`).
  - **Depends:** F0-06, F0-07, F3-04
  - **Target:** `crates/boelen-pkg/src/{lib.rs,store.rs,uv.rs,substitution.rs,stub_gen.rs}`, `crates/boelen-cli/src/commands/add.rs`
  - **AC:** `boelen add pandas` locks versions in `boelen.lock`, caches in the global store, and generates typed shims.
  - **Verify:** `cargo test -p boelen-pkg`

---

## Phase 4 — Dual-Gear Cranelift JIT, Hot-Swap, Security Lock & Split-Cell Release

- [ ] **F4-01** `[L]` Implement **`boelen-jit`** powered by Cranelift (`cranelift-jit` / `cranelift-module`) for in-memory `Boelen IR` compilation (auto-fallback to C11 for unsupported features).
  - **Depends:** F1-06, F2-01
  - **Target:** `crates/boelen-jit/src/{lib.rs,compiler.rs,fallback.rs}`
  - **AC:** Recompiling a small function module in memory finishes in `< 50 ms` without invoking `clang`/`cl.exe`.
  - **Status:** Prototype — currently an IR numeric evaluator (`eval_f64`) with strict fallback rejection for unsupported constructs; Cranelift backend not yet integrated.
  - **Verify:** `cargo test -p boelen-jit`

- [ ] **F4-02** `[M]` Implement **3-Zone Hot-Swap** (`ArcSwap` + *Zero-Drop Draining* + selective `@py` reload) & **Dual-Track Shadow-Compile** in `boelen dev`.
  - **Depends:** F4-01, F2-06, F3-03
  - **Target:** `crates/boelen-cli/src/commands/dev.rs`, `crates/boelen-http/src/hotswap.rs`
  - **AC:** Editing a handler hot-reloads in `< 100 ms` without dropping in-flight requests (0× HTTP 502) and without restarting `@py` workers.
  - **Status:** Partial — `HotSwapSlot` is implemented and unit-tested, but not yet wired into `boelen dev` / `router.rs`.
  - **Verify:** `cargo test -p boelen-cli -- hotswap_zero_drop`

- [ ] **F4-03** `[M]` Implement **Time-Travel Epoch Replay**: persist `.boelen/crashes/<id>.bcrash` (auto-redacting `Secret` fields) and add `boelen replay <id>`.
  - **Depends:** F2-01, F3-06
  - **Target:** `crates/boelen-rt/src/replay.rs`, `crates/boelen-cli/src/commands/replay.rs`
  - **AC:** Crashes in dev mode write redacted `.bcrash` files and `boelen replay <id>` reproduces the error deterministically.
  - **Status:** Partial — `.bcrash` save/load/redaction/validation implemented and `boelen replay <id>` prints snapshot metadata; automatic crash capture and execution replay not yet wired.
  - **Verify:** `cargo test -p boelen-cli -- epoch_replay`

- [ ] **F4-04** `[L]` Implement **Capability Lock Enforcement** (`mode = "enforce"`) in `boelen-platform` (Linux `seccomp`/Landlock, macOS Seatbelt, Windows Job Objects/Restricted Token) + `Observe-in-Dev` updater.
  - **Depends:** F0-05, F0-06, F3-02
  - **Target:** `crates/boelen-platform/src/sandbox/{linux.rs,macos.rs,windows.rs}`, `crates/boelen-pybridge/src/sandbox_apply.rs`
  - **AC:** `tests/security/` verifies illegal `eval`, outbound network, and filesystem writes are blocked under `enforce` mode.
  - **Status:** In-process policy checks and fail-closed `boelen build` gate implemented; platform reports `SandboxCapability::None` until kernel-level enforcement is wired at worker spawn.
  - **Verify:** `cargo test --test security`

- [x] **F4-05** `[L]` Implement **Split-Cell Deployment & Deep Graph Shaking** in `boelen build --release` (`Core Cell` `@native` + optional `Compute Cell` `@py` over SHM/Unix Socket/internal loopback TCP).
  - **Depends:** F1-09, F3-03, F4-04
  - **Target:** `crates/boelen-cli/src/commands/build.rs`, `crates/boelen-pkg/src/shaker.rs`
  - **AC:** Apps using heavy packages automatically emit separated `dist/core` (`< 20 MB`) and `dist/compute` artifacts without source changes.
  - **Verify:** `cargo test -p boelen-cli -- split_cell_build`

- [ ] **F4-06** `[S]` Implement **`boelen doctor --perf`** (Migration Heat Map — showing the top 3–5 hottest Tier 2 functions).
  - **Depends:** F2-06, F3-04
  - **Target:** `crates/boelen-cli/src/commands/doctor.rs`
  - **AC:** Ranks `@py` functions by total execution time and crossing count.
  - **Status:** Formatter unit-tested; live telemetry collection not yet wired (prints labeled placeholder).
  - **Verify:** `cargo test -p boelen-cli -- doctor_perf`

- [ ] **F4-07** `[M]` Implement **Benchmark & DoD Harness** (`benches/harness/`): cold start, idle RSS, binary size, HTTP/JSON throughput vs FastAPI, SHM latency, hot reload, crash recovery, and `cl100k_base` token ratio.
  - **Depends:** F4-02, F4-04, F4-05
  - **Target:** `benches/harness/{run_all.py,token_ratio.py,http_bench.md}`
  - **AC:** Emits an automated pass/fail report table compared against all 10 targets in [spec.md §11.5](./spec.md).
  - **Status:** Smoke report updated to report `NOT_MEASURED` honestly; automated end-to-end benchmarks and `cl100k_base` tokenizer pending.
  - **Verify:** `python benches/harness/run_all.py --smoke`
