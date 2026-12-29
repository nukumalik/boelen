# 3-Layer Hybrid Architecture

Boelen combines Pythonic source ergonomics with native C11/Rust execution and an isolated CPython sidecar. This page explains the conceptual design and highlights how the current v0.1 codebase maps onto that architecture.

For the full blueprint and design rationale, see [Technical Specification (`docs/project/spec.md`)](../project/spec.md) and [Implementation Plan (`docs/project/plan.md`)](../project/plan.md).

## Why Three Layers?

A pure Python runtime pays dynamic typing and GIL overhead on CPU-bound code, while rewriting the entire PyPI ecosystem in Rust is impractical. Boelen splits responsibility into three layers:

1. **Layer 1 — Pythonic Frontend & Unified CLI:** Developers write typed Pythonic code using `boelen` (`init`, `dev`, `add`, `doctor`, `build`, `replay`). `UPPER_SNAKE_CASE` bindings denote immutable constants; functions default to `@native` and opt into `@py` as an escape hatch.
2. **Layer 2 — Static Compiler Pipeline:** Parses source via `rustpython-parser`, validates static rules, infers boundary types, lowers into `Boelen IR`, splits `@native` vs `@py` work, and emits portable C11 source plus `.bsmap` line maps.
3. **Layer 3 — Native Runtime & `@py` Sidecar:** Core runtime primitives live in `boelen-rt` and `boelen-http` (`axum`/`hyper` + `tokio`), while dynamic PyPI packages are intended to run inside a separate CPython subprocess communicating over shared memory.

## Implemented Build Pipeline (`boelen build`)

Today, `boelen build` executes the native Tier 1 pipeline end-to-end:

```mermaid
flowchart LR
    SRC["app/main.py"] --> FE["boelen-frontend\nparse_module + check_rules"]
    FE --> TY["boelen-types\ninfer_module"]
    TY --> IR["boelen-ir\nlower_module"]
    IR --> CC["boelen-codegen-c\nemit_c -> .c + .bsmap"]
    CC --> BIN["Host C11 Compiler\nzig cc / clang / gcc / cl\n(-DBOELEN_RT_STANDALONE)"]
    BIN --> DIST["dist/<name>[.exe]\nor dist/core/ + dist/compute/"]
```

## Planned vs Implemented Boundaries

| Design Concept | Current v0.1 Status |
| :--- | :--- |
| `Boelen IR → C11` + `.bsmap` | Implemented for core Tier 1 subset (`boelen-codegen-c`) |
| Standalone `-DBOELEN_RT_STANDALONE` compilation | Implemented; direct linking of `libboelen_rt.a` is not wired into `toolchain.rs` yet |
| `OsPlatform` shared memory (`ShmRegion`) | Implemented on Unix and Windows (`boelen-platform`) |
| Kernel-level sandbox (`seccomp`/Landlock, Seatbelt, Job Objects) | Planned; currently in-process `check_action` + profile formatters |
| Cranelift JIT `< 100 ms` hot reload | Planned; `boelen-jit` currently provides an IR interpreter prototype (`eval_f64`) |
| `ArcSwap` zero-drop route swapping in `boelen dev` | Library primitive implemented (`boelen-http::HotSwapSlot`); not yet wired into `boelen dev` |
| Automatic `@py` sidecar dispatch from generated C11 | Planned; `@py` functions are currently skipped in `boelen-codegen-c::emitter` |

## Trade-Offs

- **Emitting C11 instead of LLVM IR:** Avoids heavy LLVM C++ build dependencies and keeps generated binaries portable across `x86_64` and `arm64`, at the cost of requiring a host C11 compiler (`zig cc`, `clang`, `gcc`, or `cl`).
- **Standalone CPython sidecar instead of linking `libpython` (`pyo3`):** Decouples the compiled binary from a specific Python ABI version (supporting CPython 3.11–3.15), at the cost of cross-process IPC framing.

## Related Documentation

- [`@native` vs `@py` and Zero-Copy Shared Memory](./native-vs-py-and-shm.md)
- [Workspace Crates Reference](../reference/crates/README.md)
