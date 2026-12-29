<p align="center">
  <img src="./docs/assets/logo.png" alt="Boelen logo" width="160" />
</p>

<h1 align="center">Boelen</h1>

**Boelen v0.1** — A Pythonic systems language and runtime with a pure Rust compiler (`Boelen IR → C11`), `boelen-rt`, an `axum`/`tokio` HTTP/ASGI surface, and a CPython sidecar design over shared memory.

## Quick Start

```bash
cargo check --workspace
cargo test --workspace
cargo run -p boelen-cli -- doctor
```

## Documentation

Browse the full Diátaxis documentation hub at [**docs/README.md**](./docs/README.md):

- **Tutorial:** [Build Your First Boelen Project](./docs/tutorials/first-project.md)
- **How-to Guides:** [Toolchain Setup](./docs/how-to/dev-setup.md) · [Add Dependencies](./docs/how-to/add-dependencies.md) · [Dev Server & Type Profiler](./docs/how-to/run-dev-and-hotswap.md) · [Replay a Crash](./docs/how-to/replay-crash.md)
- **Reference:** [CLI](./docs/reference/cli.md) · [Manifest & Lockfiles](./docs/reference/manifest.md) · [C11 Runtime ABI](./docs/reference/runtime-abi.md) · [All 12 Crates](./docs/reference/crates/README.md) · [Glossary](./docs/glossary.md)
- **Explanation:** [3-Layer Architecture](./docs/explanation/architecture.md) · [`@native` vs `@py` & SHM](./docs/explanation/native-vs-py-and-shm.md) · [Runtime Model](./docs/explanation/runtime-model.md)
- **Project Records:** [Specification](./docs/project/spec.md) · [Plan](./docs/project/plan.md) · [Tasks](./docs/project/tasks.md)
