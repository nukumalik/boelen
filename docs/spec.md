# Technical Specification: Boelen — Hybrid Pythonic-Native Framework ("Expo-for-Python")

| Attribute | Detail |
| :--- | :--- |
| **Status** | Mature Architecture Concept Draft (v0.1 — Complete Blueprint) |
| **Date** | December 29, 2026 |
| **Working Codename** | **Boelen** (CLI: `boelen`) |
| **Primary Goal** | Combine Python's ergonomics and AI token efficiency, Rust's speed and memory safety, Expo/React Native's developer experience (DX), and full compatibility with the existing PyPI/Python ecosystem. |

## 1. Executive Summary & Vision

Modern software development often forces teams to pick one extreme:

* **Python** wins decisively on ease of learning, the AI/data ecosystem, and LLM token efficiency (~4.55 bytes/token), but struggles with CPU-bound execution (~26× slower than Rust on standard benchmarks) and high RAM overhead per object due to dynamic typing and the GIL.

* **Rust & C** excel at execution speed, cold start (~30 ms), RAM efficiency (~15–25 MB baseline), and memory safety, but carry a steep learning curve and much higher verbosity for both humans and AI agents.

* **React Native + Expo** proved a winning pattern: developers write logic in a comfortable upper layer while heavy work executes inside native components below through a zero-serialization ABI/JSI contract.

**Framework Vision (Boelen)** builds a two-tier hybrid architecture:

1. **The "React Native" Layer (Engine & Compiler):** A statically typed Python dialect + static compiler/codegen + zero-copy memory bridge to native Rust components.

2. **The "Expo" Layer (Platform & DX):** One unified CLI (`dev`, `add`, `build`), instant hot reload, batteries-included native Rust modules, and an automatic escape hatch so existing Python libraries keep working unchanged.

```mermaid
flowchart TB
    L1["Layer 1: Application Source Code (Pythonic Syntax + Type Annotations)\nConcise, AI token-efficient | @native (default) & @py (escape hatch) | CLI: dev / add / build"]
    L2A["Static Compiler & Type Checker\nStatic type validation -> Emit Rust / C11\n+ Profile-Guided Types from Dev Mode"]
    L2B["Graph Splitter & Auto-Shim Codegen\nSplit @native vs @py zones\nRead .pyi files -> Generate typed wrappers"]
    L3A["Native Core & Components (Rust)\nHTTP/ASGI Router, UI, Concurrency, Data Engine\n#[repr(C)] structs | ~15-25 MB base RAM"]
    L3B["Embedded CPython Sidecar (@py Island)\nPyTorch, Django, FastAPI, SciPy, Pandas\nRuns dynamic PyPI packages as-is"]

    L1 --> L2A
    L1 --> L2B
    L2A <--> L2B
    L2A -- "AOT Binary" --> L3A
    L2B -- "Typed Shim" --> L3B
    L3A <-- "Zero-Copy SHM (Arrow / DLPack)" --> L3B
```

> High-resolution image: [Diagram 1: 3-Layer Hybrid Architecture](https://www.google.com/search?q=https%3A%2F%2Fdrive.google.com%2Ffile%2Fd%2F1lKZScdtamBry81J0BXk_Ej0jjlCbu2KE%2Fview%3Fusp%3Ddrivesdk)

## 2. Core Design Principles

1. **Static by Default, Dynamic by Escape Hatch:** All new code defaults to the statically typed `@native` zone for speed and safety; legacy or dynamic Python code and libraries are automatically isolated in the `@py` zone.

2. **Zero-Copy First:** Avoid JSON serialization across layers; use `#[repr(C)]` structs for small data and Shared Memory (`mmap` using Apache Arrow / DLPack formats) for large buffers and tensors.

3. **No Rewrite Trap:** Do not attempt to reimplement all of CPython; use CPython as an isolated co-processor for the PyPI ecosystem.

4. **Expo-Grade DX:** One command each to start the dev server (`boelen dev`), add packages (`boelen add`), and produce release binaries (`boelen build`).

5. **AI-Friendly Contract:** Preserve concise Pythonic syntax (minimizing LLM tokens) while enforcing strict compile-time type safety so AI-generated bugs are caught before runtime.

6. **Fast, Efficient, Easy, Stable & Secure by Construction:** The four major risks of hybrid architectures (ownership, bridge overhead, sidecar size, and dev/release drift) are solved inside the compiler/runtime so developers keep Pythonic DX without sacrificing performance or security.

## 3. Three-Layer Architecture & End-to-End Mechanics

### 3.1 Layer 1 — Pythonic Frontend & Static Type System

Boelen keeps **100% standard Python types** so the learning curve is near zero and AI token efficiency stays maximal. Developers write ordinary Python; the compiler lowers it to the fastest memory representation (*Smart Type Lowering*):

| Standard Python Type | Automatic Rust / C ABI Representation | Optimization & Memory Notes |
| :--- | :--- | :--- |
| `int` | Native `i64` (auto-promoted to `BigInt`) | Range Analysis elides overflow checks in loops; auto-promotes on huge integers |
| `float` | `f64` (IEEE-754) | 100% identical to Python `float` semantics |
| `bool` / `str` / `bytes` | `bool`, `Arc<str>` / `&str`, `Arc<[u8]>` | Immutable UTF-8 views & zero-copy slices |
| `list[T]` (homogeneous) | `Vec<T>` (contiguous array) | CPU cache-friendly, not an array of pointers |
| `dict` (fixed keys) | `#[repr(C)] struct` (*Auto-Struct / Shape Specialization*) | No extra class required; performance matches a Rust `struct` |
| `dict[str, T]` (dynamic) | `HashMap<Str, T>` | Fast hashing (`ahash`/`FxHash`) |
| `T \| None` & `try/except` | `Option<T>` & `Result<T, E>` | Explicit null/error handling without hidden exceptions |
| `@dataclass` / `class` | `#[repr(C)] struct` | Fixed memory layout, zero boxing/unboxing |
| `Tensor` / `DataFrame` | DLPack / Apache Arrow buffer | Shared Memory (`mmap`), pass pointers without copying bytes |
| `Any` / mixed | `BoelenVal` (16-byte tagged enum) or `@py` sidecar | Auto-fallback for highly dynamic structures |

**Variable & Constant Rules (Zero New Keywords):**

* **`UPPER_SNAKE_CASE` = `const`:** Any all-caps identifier (e.g., `TAX_RATE = 0.11`, `MAX_RETRY = 3`) is automatically treated as `const` (immutable / compile-time constant). Reassignment is rejected at compile time.

* **Everything else = `let`:** All other variables (`snake_case` or lowercase/mixed, e.g., `subtotal = 0`) default to `let`, and the compiler performs *auto-mutability inference* (`let` vs `let mut` in Rust).

**Boundary-Only Typing:** Type annotations are required only on function parameters/returns (`def`) and `dataclass` fields (local variables are inferred automatically). Explicit width types (`i32`, `u8`, `f32`) remain **optional** via `from boelen.types import ...` for extreme workloads (games/graphics/embedded).

### 3.2 Layer 2 — Static Compiler, Graph Splitter & Auto-Shim Codegen

The compiler performs three primary tasks:

1. **Type Checking & Validation:** Verifies that all `@native` code has complete types (combining manual annotations with `.boelen/types.lock` captured during Dev Mode).

2. **Graph Splitter (`@native` vs `@py` Partitioning):** Similar to `"use client"` / `"use server"` in React Server Components. The compiler analyzes the import graph and automatically marks functions or modules calling dynamic packages (`django`, `scipy`, `transformers`) as `@py`.

3. **Codegen / Auto-Shim:** For every function crossing the `@native` ↔ `@py` boundary, the compiler automatically generates typed Rust/C glue code (inspired by UniFFI / PyO3) so developers never write manual FFI.

### 3.3 Layer 3 — Dual Execution Worlds

A single application spans two harmonious execution worlds:

* **`@native` Zone (Rust Core & Native Components):** Handles HTTP/ASGI routing, input validation, async concurrency, UI/rendering, CLI logic, and lightweight data processing. Runs as a native binary with zero GC overhead, ~15–25 MB baseline RAM, and ~30 ms cold start.

* **`@py` Zone (Embedded CPython Sidecar):** Lightweight worker process / embedded CPython dedicated to running dynamic PyPI packages that lack native Rust equivalents. Isolated so crashes or the GIL inside legacy packages never take down the core router.

## 4. Python Ecosystem Compatibility Strategy (Out-of-the-Box)

1. **Zero-Copy Shared Memory (Arrow & DLPack):**
   When the Rust Native Core calls PyTorch or Pandas in the `@py` zone, data is never serialized to JSON. Rust writes data once into an `mmap` region formatted as **Apache Arrow** (tables) or **DLPack** (CPU/GPU tensors), then passes a compact (~64-byte) descriptor/pointer to the CPython sidecar. Both sides read the same physical memory.

2. **Auto-Shim Generator from `.pyi` Files (`boelen add <package>`):**
   Inspired by *Expo Config Plugins*. When a developer runs `boelen add numpy` or `boelen add fastapi`, the CLI reads the package's `.pyi` type stubs (plus an AST/introspection fallback cached in the lockfile) and generates statically typed Rust wrappers. Result: full autocomplete and compile-time type checking.

3. **ASGI/WSGI Protocol Compatibility for Web Frameworks:**
   Instead of forcing a rewrite of FastAPI, Django, or Flask, the native Rust HTTP/TLS server acts as a fluent ASGI/WSGI *host*. Existing FastAPI/Django apps plug directly behind Rust routing, rate-limiting, and middleware. Critical endpoints can be migrated to `@native` one by one as needed.

4. **WebAssembly (`WIT`) Component Model for Isolated Plugins:**
   Pure-Python packages without C extensions can be compiled as Wasm components with **WIT** (*WebAssembly Interface Types*) contracts, allowing safe, sandboxed, cross-OS plugin execution with zero memory corruption risk.

## 5. Developer Workflow: Dev Mode vs Release Build

```mermaid
flowchart LR
    subgraph DEV["DEV MODE (boelen dev)"]
        direction LR
        D1["1. Edit .py Code\nInstant hot reload (<100 ms)"] --> D2["2. Dev Runtime\nFlexible execution + preview"] --> D3["3. Type Profiler\nRecord real types -> .boelen/types.lock"]
    end

    subgraph REL["RELEASE BUILD (boelen build --release)"]
        direction LR
        R1["1. Freeze Types\nMerge annotations + types.lock + .pyi"] --> R2["2. Split & Codegen\n@native -> Rust | @py -> Shim"] --> R3["3. Production Binary\n1 small native binary (~30-45 ms cold start)"]
    end

    D3 -. "types.lock" .-> R1
```

> High-resolution image: [Diagram 2: Dev Mode vs Release Build Flow](https://www.google.com/search?q=https%3A%2F%2Fdrive.google.com%2Ffile%2Fd%2F1Hm2H4sc4ujJf_Fjekn9wLsyS2mrMA36a%2Fview%3Fusp%3Ddrivesdk)

### Development Mode (`boelen dev`)

1. Developers edit normal `.py` files.

2. Changes hot-reload instantly (`< 100 ms`) without waiting for a full Rust compilation.

3. In the background, the **Type Profiler** records actual runtime types flowing into and out of functions during testing and writes them to `.boelen/types.lock`.

### Production Mode (`boelen build --release`)

1. The compiler merges manual type annotations, `.pyi` stubs, and `.boelen/types.lock` profiles (*Freeze Types*).

2. The Graph Splitter separates `@native` functions (AOT-compiled into a Rust/C binary) from `@py` zones (wrapped with shims).

3. Final output: **1 slim native binary ready to deploy** (plus an optional CPython sidecar bundle only if the app actually uses dynamic libraries).

## 6. Code Example & Usage Illustration

```python
from boelen import app, py, DataFrame

# UPPERCASE automatically becomes const (immutable & compile-time verified)
TAX_RATE = 0.11

# Default @native zone: 100% Python syntax, lowered to Rust/C by the compiler
def calc_total(price: float, qty: int, discount_pct: float) -> float:
    subtotal = price * qty                  # let (automatic type inference)
    discount = subtotal * (discount_pct / 100.0)
    return (subtotal - discount) * (1.0 + TAX_RATE)

# @py zone (escape hatch): uses PyPI libraries over zero-copy Arrow SHM
@py(deps=["pandas"])
def analyze_trend(df: DataFrame) -> float:
    import pandas as pd
    pdf = df.to_pandas_zero_copy()
    return float(pdf["total"].mean())

@app.post("/checkout")
def checkout(price: float, qty: int, discount_pct: float) -> dict[str, float]:
    total = calc_total(price, qty, discount_pct)
    return {"total": total}
```

* Developers write plain Python (no `i64`/`f64`, no new `const`/`let` keywords).

* `TAX_RATE` is locked as a compile-time constant; `subtotal` and `discount` are inferred as `let`.

* `calc_total` and the returned `dict` are automatically lowered to native Rust (`#[repr(C)]`), while `analyze_trend` stays isolated inside the CPython sidecar over zero-copy Arrow.

## 7. Project Structure & CLI Reference

### Standard Directory Layout

```text
my-app/
├── boelen.toml           # Project config, native components & CPython sidecar toggle
├── app/                  # Pythonic application source code (main.py, routes/, services/)
├── components/           # Optional: custom native Rust modules (#[repr(C)]) like Expo Native Modules
├── .boelen/
│   └── types.lock        # Profile-Guided Types & Capability Contract lockfile
└── dist/                 # Deployable release artifacts (Core Cell + optional Compute Cell)
```

### Primary CLI Commands

| Command | Purpose | Expo / RN Analogy |
| :--- | :--- | :--- |
| `boelen init <name>` | Scaffold a new project & template layout | `create-expo-app` |
| `boelen dev` | Dev server, instant hot reload, type profiler & shadow-compile | `npx expo start` |
| `boelen add <package>` | Install native Rust packages or auto-shim PyPI packages via `.pyi` | `npx expo install` |
| `boelen doctor` | Verify toolchain health, Python sidecar & type compatibility | `npx expo-doctor` |
| `boelen build --release` | Freeze types & AOT-compile production binary (*Split-Cell*) | `eas build` |

## 8. v0.1 Architectural Solutions for Long-Term Risks (Fast, Efficient, Easy, Stable & Secure)

### 8.1 Epoch-Scoped Region Memory + Auto-Promoted Immutability (Ownership & Lifetime Solution)

* **Problem:** Forcing developers to reason about `&mut`, `'a` lifetimes, or `Arc::clone()` breaks Pythonic DX.

* **Mechanism:** Each HTTP request or event gets a linear memory block (bump arena). Allocating objects advances a single pointer (`O(1)`, zero repeated `malloc`, zero GC pauses). When the request finishes, the entire arena resets in **1 CPU instruction**.

* **Auto-Promotion:** If the compiler detects an object escaping the arena (e.g., stored in a global cache), it automatically promotes it to an immutable snapshot (structural sharing).

* **Impact:** Plain Python DX, no use-after-free, no data races, and maximal memory efficiency.

### 8.2 Automated Loop-Inversion & Speculative Batching (Tight-Loop Bridge Overhead Solution)

* **Problem:** Calling a `@py` function inside a 10,000-iteration `for` loop wastes time on boundary crossings.

* **Mechanism:** The compiler runs an automatic **Loop-Inversion Pass**—instead of Rust calling Python 10,000 times, Rust packs all inputs into a single Apache Arrow Shared Memory block, executes **1 crossing** into the CPython sidecar for vectorized batch processing, and reads all results back at once.

* **Security & Stability:** Rust arena checkpoints isolate batch exceptions/crashes without bringing down the core server.

### 8.3 Split-Cell Deployment & True Bytecode/C-Ext Shaking (CPython Sidecar Size Solution)

* **Problem:** Shipping the entire CPython runtime plus hundreds of packages in one container bloats image sizes.

* **Mechanism:** During `boelen build --release`:

  * **Deep Graph Shaking:** Traces dependencies down to bytecode and `*.so` level, stripping modules never referenced by `@py` functions.

  * **Auto-Split:** For huge packages (e.g., PyTorch 2+ GB), the CLI automatically splits the build into a **Core Cell (`@native`, ~15 MB, instant autoscale)** and an isolated **Compute Cell (`@py`, reached via `shm`/Unix Socket or internal gRPC)** with zero source changes.

* **Security:** The Compute Cell is locked down under sandbox/`seccomp` with no outbound network or unrestricted filesystem access.

### 8.4 Shadow-Compiled Verification & Capability Contracts (Dev/Release Drift & Supply-Chain Security)

* **Problem:** Code passes in `boelen dev` but fails during `boelen build --release` in CI.

* **Mechanism:** The **Dual-Track Dev Server** provides instant hot reload (`< 100 ms`) while a background thread runs incremental shadow-compilation on modified functions—surfacing real-time IDE warnings whenever type contracts break.

* **Capability Lock:** `.boelen/types.lock` acts as a behavioral contract storing permitted capabilities for `@py` modules (network access, disk read/write, RAM quota). Third-party package updates that violate the contract (*supply-chain attacks*) are blocked automatically.

### Combined Impact Summary

| Innovation | Fast | Efficient | Easy (DX) | Stable | Secure |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Epoch-Scoped Region Memory** | O(1) allocation | Instant reset, zero GC | Zero lifetime annotations | Leak-free | No use-after-free |
| **Auto Loop-Inversion & Batching** | 1× crossing / batch | Minimal buffer copies | Write normal `for` loops | Batch error isolation | Checkpoint rollback |
| **Split-Cell + Deep Shaking** | Fast core cold start | Core stays ~15 MB | Zero config | Crash-resilient core | `seccomp` sandbox |
| **Shadow-Compile + Capability Lock** | Zero slow prod checks | Incremental validation | Real-time feedback | Zero dev/prod drift | Anti supply-chain attack |

## 9. Staged MVP Roadmap

* **Phase 1 — Core Language & AOT Compiler:** Define the standard Python type subset (`int`, `float`, `bool`, `str`, `list[T]`, `dict`, `T | None`, `dataclass`) + *Smart Type Lowering*, `UPPERCASE const` / auto-mut `let` rules, Rust/C codegen, and the basic CLI runner.

* **Phase 2 — Native Components & HTTP/ASGI Host:** Add batteries-included native Rust modules (HTTP router, JSON, crypto, DB drivers) plus the ASGI host so existing FastAPI/Flask apps run directly behind it.

* **Phase 3 — `@py` Escape Hatch, Zero-Copy SHM & Memory/Loop Engine:** Integrate the CPython sidecar with Apache Arrow shared-memory IPC, the `.pyi` auto-shim generator, and the core *Epoch-Scoped Arena* and *Loop-Inversion* pass.

* **Phase 4 — DX Polish, Security & Split-Cell:** Complete `boelen dev` with fast hot reload + *Dual-Track Shadow-Compile*, *Capability Lock* in `.boelen/types.lock`, `boelen doctor`, and *Split-Cell* production builds (`boelen build --release`).

## 10. Locked Architecture Decisions (Execution, DX & Security)

### 10.1 Concurrency & Async: Colorless Tokio + Mailbox Actors + Epoch Cancellation

* **Colorless Async:** `async def`/`await` remains 100% supported for Python/FastAPI compatibility; plain `def` functions in `@native` that perform I/O are automatically promoted into cooperative Tokio tasks (*zero function coloring*).

* **Actor-Mailbox Isolation:** Tokio threads never block on Python code. Every `@py` call is sent as a 64-byte Arrow descriptor into a **Lock-Free Mailbox** (with priority lanes & backpressure) served by a pool of `N` independent CPython processes (zero GIL starvation).

* **Structured Concurrency:** All child tasks bind to the request's **Epoch Region Arena**. On disconnect or timeout, Boelen cancels the Tokio tasks, aborts the `@py` worker, and resets the arena in `O(1)`.

### 10.2 Source Maps & Debugging: Unified Traceback + 8-Byte Causal Tracing + Time-Travel Replay

* **Compact Source Map (`.bsmap`):** `.py` ↔ Rust/C line mappings live in a separate debug section (zero cost on the happy path).

* **8-Byte Causal Tracing:** Every 64-byte mailbox descriptor carries `trace_id` + `caller_span` so exceptions in `@py` workers stitch seamlessly back to the `@native` `.py` call site as **1 Unified Pythonic Traceback**.

* **Time-Travel Epoch Replay:** On crashes in `boelen dev` (or opt-in staging mode with auto-redaction for `Secret` fields), the arena snapshot is saved to `.boelen/crashes/<id>.bcrash` and can be replayed deterministically via `boelen replay <id>`.

* **AI-Ready Compact Diagnostics:** Structured, token-dense error output designed to stay compact when pasted into LLMs.

### 10.3 Compatibility Matrix: 3-Tier Graduated Execution + Migration Heat Map

| Tier | Status & Execution | Covered Python Features |
| :--- | :--- | :--- |
| **Tier 1: Full `@native`** | AOT to Rust/C (peak speed) | Standard Python types, collections, `T \| None`, `@dataclass`, single-inheritance `class`, `if`/`for`/`while`/`match`, comprehensions, `f-string`, `with` (RAII `Drop`), `try/except/finally` (`Result`), `async/await`, `UPPERCASE const` & auto-mut `let` |
| **Tier 2: Auto-Fallback `@py`** | Automatically isolated to CPython Sidecar | `yield from`/complex coroutines, dynamic multiple inheritance, `__getattr__`, monkey patching, `inspect`/reflection, PyPI C-extension packages (`torch`, `pandas`, `scipy`, `django`) |
| **Tier 3: Rejected / Quarantined** | Blocked at compile time | Dynamic `eval()`/`exec()`/`compile()` in `@native` (requires `@py(unsafe=True)` + *Capability Lock*); reassigning `UPPERCASE const`; disk/network access outside the contract |

* **`boelen doctor --perf`:** Displays the **Migration Heat Map** (top 3–5 hottest Tier 2 functions) for targeted 80/20 optimization.

### 10.4 Package Manager: One Manifest, Smart Substitution & Hermetic Store

* **One Door (`boelen.toml` + `boelen.lock`):** `boelen add <package>` orchestrates `uv` (PyPI) and managed `cargo` (Rust) behind the scenes—without touching `Cargo.toml` or `requirements.txt`.

* **Smart Native Substitution:** (1) Prefer API-compatible native Rust modules when available; (2) otherwise install from PyPI via `uv` + `.pyi` auto-shim; (3) fallback to AST/introspection for packages without `.pyi`, locked under `.boelen/stubs/<package>.pyi`.

* **Content-Addressed Global Store (`~/.boelen/store/`):** Hash-based cache akin to `pnpm`/Nix with instant hardlinks to prevent duplicating heavy packages (e.g., PyTorch 2+ GB) while keeping projects isolated.

### 10.5 v0.1 Scope Focus: Compute-First Core + Pluggable Surface ABI

* **v0.1 Focus:** Backend APIs/microservices (ASGI/WSGI), AI/data pipelines (Arrow/DLPack + *Split-Cell*), and CLI/automation tools.

* **Pluggable Surface ABI:** The core runtime is platform-agnostic (`http-surface`, `cli-surface` in v0.1) so future Desktop/Mobile UI targets (e.g., GPUI/Slint/native views) simply add a new *Surface Driver* without rewriting the compiler or runtime.

### 10.6 Concrete `.boelen/types.lock` Format & Zero-Friction Security

Git-diff-friendly **TOML** format using **Observe-in-Dev** (`boelen dev` automatically records real package permissions and proposes a draft) → **Enforce-in-Prod** (`boelen build --release` / CI locks permissions via `seccomp` / OS sandbox to prevent supply-chain attacks):

```toml
[meta]
schema = "boelen-lock/v1"
compiler = "0.1.0"
mode = "enforce" # automatically "observe" during boelen dev

[types."app.checkout.calc_total"]
tier = "native"
args = { price = "float", qty = "int[0..1_000_000]", discount_pct = "float" }
return = "float"
overflow_check = false # elided automatically via Range Analysis

[types."app.checkout.checkout_response"]
tier = "native"
kind = "auto_struct"   # fixed-key dict -> #[repr(C)] struct
fields = { total = "float" }

[types."app.ml.analyze_trend"]
tier = "py"
reason = "pypi:pandas"
batchable = true       # passed Auto Loop-Inversion pass

[capabilities."pandas"]
net = false
fs_read = ["./data"]
fs_write = false
env = []
exec = false
max_mem_mb = 256
timeout_ms = 5000
stub_sha256 = "e3b0c44298fc1c14..."
```

---

## 11. Advanced Implementation Specification (Codegen, ABI, Edge Cases, Hot-Swap & v0.1 Targets)

### 11.1 Codegen Strategy: `Boelen IR → C11` + `libboelen_rt.a` (Rust) + Cranelift Dev

- **Rust Runtime Core (`libboelen_rt.a`):** Tokio *Colorless Async*, *Lock-Free Mailbox*, Arrow/DLPack *Shared Memory*, *Epoch Arena*, HTTP/ASGI router, and `seccomp` sandbox are written once in Rust and linked as a static library.
- **Release Backend (C11):** Emits C11 + built-in `#line` directives for `.py` source maps, compiled with Clang/GCC `-O3` (portable across `x86_64`, `arm64`, `wasm32` without a huge LLVM C++ dependency and without fighting the borrow checker in generated code).
- **Dev Backend (*Dual-Gear*, Phase 4):** *Boelen IR* compiles in-memory via **Cranelift JIT** for instant hot reload (`< 100 ms`) without invoking `clang`.

### 11.2 Byte-Level `BoelenMailDesc` Layout (64 Bytes, Cache-Line-Aligned) & Crash Recovery

| Byte Offset | Type | Field Name | Purpose |
| :--- | :--- | :--- | :--- |
| `0..8` | `u64` | `state_ver` | Magic tag + protocol version + atomic state (`EMPTY` → `QUEUED` → `CLAIMED` → `DONE` / `ABORTED` / `CRASHED`) |
| `8..16` | `u64` | `trace_span` | **8-byte Causal Tracing** (48-bit `trace_id` + 16-bit `caller_span`) for Unified Tracebacks |
| `16..24` | `u64` | `epoch_id` | Request **Epoch Region Arena** ID (for epoch cancellation & replay) |
| `24..32` | `u64` | `fn_flags` | `@py` function ID, priority lane, batch flag, payload format (`Arrow` / `DLPack` / `Raw`) |
| `32..40` | `u64` | `in_offset` | Input byte offset inside Shared Memory (`mmap`) |
| `40..48` | `u64` | `in_len` | Input byte length (or item count during Auto Loop-Inversion) |
| `48..56` | `u64` | `out_offset` | Output byte offset where the worker writes results in Shared Memory |
| `56..64` | `u64` | `out_len_err` | Output length (when `DONE`) or compact error code (when `ABORTED`/`CRASHED`) |

- **Timeout Supervisor:** Exceeding `timeout_ms` marks the slot `ABORTED` and immediately terminates the worker via `SIGKILL`.
- **Instant Slot Reclaim:** Monitored via `pidfd`/`waitpid`; on worker segfault/OOM, the supervisor transitions `CLAIMED` → `CRASHED`, returns a structured error to the Tokio caller, resets the SHM segment, and rotates in a worker from the *warm spare pool*.
- **Circuit Breaker:** 3× consecutive crashes on the same `@py` function automatically pause retries temporarily.

### 11.3 Edge-Case Rules: `dict` *Unified Shape Struct* & Deeply Immutable `UPPERCASE const`

- **Unified Shape Struct:** If a `dict` is only accessed/mutated with literal string keys (e.g., `user["role"] = "admin"`), the compiler unifies all keys into one `#[repr(C)] struct` (using `Option<T>` for conditionally assigned fields). As soon as a single dynamic key access or `del` occurs, it transparently falls back to `HashMap<Str, T>` with no compile error.
- **Deeply Immutable `const`:** `UPPER_SNAKE_CASE` (excluding `class` / `PascalCase` names) forbids both reassignment and interior mutation (`.append()`, `d[k] = v`), living in read-only `.rodata` (zero heap allocation, lock-free thread-safe). Values known only at boot (e.g., `DB_URL = env("DATABASE_URL")`) automatically lower to write-once `OnceLock`.

### 11.4 Stateful Hot Reload: *3-Zone Hot-Swap* + *Zero-Drop Draining*

- **Zone A (Persistent Host):** HTTP/Tokio port, DB pool, `OnceLock`, and CPython worker pool (2+ GB PyTorch models stay warm in RAM/VRAM).
- **Zone B (Hot-Swappable Logic):** Route/service modules recompile incrementally (`< 100 ms`), then swap pointers atomically (`ArcSwap`/RCU).
- **Zero-Drop Draining:** In-flight requests finish on the old code epoch; new requests route immediately to the new code with zero 502s.
- **Zone C (Selective `@py` Reload):** Refreshes only changed Python modules without unloading heavy `@state` models. Full restarts occur only for structural changes (`boelen.toml`, SHM `#[repr(C)]` layout, or Capability Contracts).

### 11.5 Benchmark Targets & Definition of Done (Boelen v0.1)

| Metric | Boelen v0.1 Target | Notes / Baseline Comparison |
| :--- | :--- | :--- |
| **Cold Start (`@native` API / CLI)** | `< 40 ms` | vs Python/FastAPI ~300–500 ms |
| **Baseline RAM (`Core Cell` `@native`)** | `< 25 MB` | Idle RSS (without `@py` sidecar) |
| **Binary Size (`--release`)** | `< 20 MB` | Stripped binary for pure `@native` service |
| **HTTP/JSON Throughput (`@native`)** | `≥ 5×` FastAPI / Uvicorn | `wrk`/`oha` JSON echo benchmark, 1 CPU core |
| **SHM Bridge Latency (`@native` → `@py`)** | `< 100 µs` | Zero-copy 64-byte Arrow descriptor |
| **Hot Reload (`boelen dev`)** | `< 100 ms` | Without restarting DB pool or `@py` AI models |
| **`@py` Worker Crash Recovery** | `< 50 ms` (warm spare) | Worker hit by `SIGKILL`/OOM, core server stays 100% up |
| **AI Token Efficiency** | `≤ 1.05×` standard Python | `cl100k_base` token ratio on equivalent CRUD/business app |
| **Tier 1 Conformance Tests** | `100%` passing | All Tier 1 features, *Unified Shape Struct*, `UPPERCASE const` |
| **Security Enforcement Gate** | `0` illegal escapes | Automated `eval`, illegal net/fs checks under `mode = "enforce"` |
