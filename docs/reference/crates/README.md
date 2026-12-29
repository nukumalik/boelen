# Workspace Crates Reference

The Boelen v0.1 Cargo workspace (`Cargo.toml`, `resolver = "2"`, edition `2024`) contains **12 crates** under `crates/`.

## Dependency Map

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
    JIT["boelen-jit"]
    RT["boelen-rt"]
    HTTP["boelen-http"]
    PY["boelen-pybridge"]

    CLI --> PKG & MAN & FE & TY & IR & CC & JIT & HTTP & PY & PLAT & RT
    PKG --> MAN & PLAT
    FE -.-> MAN
    TY --> FE
    TY -.-> MAN
    IR --> TY & FE
    CC --> IR & FE & TY
    JIT --> IR & RT & FE & TY
    HTTP --> RT & MAN
    HTTP -.-> PY
    PY --> RT & PLAT & MAN
    RT --> PLAT & MAN
```

*Solid arrows = actively used dependencies. Dashed arrows = declared in `Cargo.toml` but not currently referenced in `src/`.*

## Crate Index

| Crate | Purpose | Implementation Status |
| :--- | :--- | :--- |
| [`boelen-platform`](./boelen-platform.md) | `OsPlatform` trait for SHM, worker supervision, and sandbox policies | `ShmRegion` implemented on Unix/Windows; supervisor & kernel sandbox are stubs |
| [`boelen-manifest`](./boelen-manifest.md) | TOML schemas for `boelen.toml`, `boelen.lock`, `.boelen/types.lock` | Implemented (string-only round-trip + schema check) |
| [`boelen-frontend`](./boelen-frontend.md) | `rustpython-parser` → `BoelenAst`, diagnostics, static rule checks | Implemented for Tier 1 subset + `E001`–`E003` rules |
| [`boelen-types`](./boelen-types.md) | Type inference, dict shape analysis, Smart Type Lowering, loop range analysis | Implemented (intra-procedural subset, no diagnostics) |
| [`boelen-ir`](./boelen-ir.md) | Boelen IR, lowering, printer, Graph Splitter, Loop Inversion analysis | Implemented (`loop_inversion` is analysis-only) |
| [`boelen-codegen-c`](./boelen-codegen-c.md) | IR → C11 emitter, `.bsmap` source map, C11 compiler detection/invocation | Implemented for core subset; `@py` dispatch skipped |
| [`boelen-rt`](./boelen-rt.md) | Epoch Arena, `BoelenVal`, Tokio async epoch, `MailboxRing`, profiler, replay, C FFI | Core runtime implemented; `BigInt` arithmetic & SHM ring pending |
| [`boelen-http`](./boelen-http.md) | `axum`/`tokio` HTTP server, middleware, `HotSwapSlot`, ASGI/WSGI stdio bridge | Core primitives implemented; router hardcoded to `/health` & `/checkout` |
| [`boelen-pybridge`](./boelen-pybridge.md) | Circuit breaker, warm spare pool, supervisor, Arrow SHM framing, traceback stitcher | Framing & breaker implemented; worker spawns sleep stub |
| [`boelen-jit`](./boelen-jit.md) | In-memory dev backend with C11 fallback checks | Prototype IR interpreter (`eval_f64`); no Cranelift yet |
| [`boelen-pkg`](./boelen-pkg.md) | `uv` wrapper, FNV-1a global store, native substitution, `.pyi` stubgen, split-cell | Implemented (3-entry substitution table; generic stubgen) |
| [`boelen-cli`](./boelen-cli.md) | `boelen` binary (`init`, `dev`, `add`, `doctor`, `build`, `replay`) | All 6 commands implemented with noted v0.1 stubs |
