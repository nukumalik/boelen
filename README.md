# Boelen

**Boelen v0.1** — A Pythonic systems language and runtime with a pure Rust compiler (`Boelen IR → C11`), `libboelen_rt.a`, HTTP/ASGI host (`axum`/`hyper` + `tokio`), and an isolated CPython sidecar (zero-copy Arrow/DLPack SHM).

## Documentation

- [Specification (spec.md)](./docs/spec.md)
- [Implementation Plan (plan.md)](./docs/plan.md)
- [Task Breakdown (tasks.md)](./docs/tasks.md)
- [Local Toolchain Setup (dev-setup.md)](./docs/dev-setup.md)

## Quick Start

```bash
cargo check --workspace
cargo test --workspace
cargo run -p boelen-cli -- doctor
```
