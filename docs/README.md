<p align="center">
  <img src="./assets/logo.png" alt="Boelen logo" width="120" />
</p>

<h1 align="center">Boelen Documentation</h1>

Documentation for **Boelen v0.1** is organized using the [Diátaxis](https://diataxis.fr/) framework so you can jump straight to the kind of help you need.

Two tracks are covered: **App Developers** (using the `boelen` CLI) and **Contributors** (working across the 12 Rust crates).

## Tutorials *(learning-oriented)*

- [Build Your First Boelen Project](./tutorials/first-project.md) — go from `boelen doctor` → `init` → `build` → `dev` step by step.

## How-to Guides *(task-oriented)*

- [How to Set Up a Local Development Toolchain](./how-to/dev-setup.md) — install and verify Rust, Python, a C11 compiler, and `uv` on Windows, Linux, or macOS.
- [How to Add Dependencies](./how-to/add-dependencies.md) — use native substitutions (`ujson`, `orjson`, `tomli`), PyPI packages via `uv`, and split-cell builds.
- [How to Run the Dev Server and Inspect Type Profiling](./how-to/run-dev-and-hotswap.md) — run `boelen dev`, inspect `.boelen/types.lock`, and check `boelen doctor --perf`.
- [How to Replay an Epoch Crash Snapshot](./how-to/replay-crash.md) — load and inspect `.boelen/crashes/<id>.bcrash` files.

## Reference *(information-oriented)*

- [CLI Reference (`boelen`)](./reference/cli.md) — all subcommands, flags, defaults, outputs, and exit codes.
- [Manifest & Lockfile Reference](./reference/manifest.md) — schemas for `boelen.toml`, `boelen.lock`, and `.boelen/types.lock` (`boelen-lock/v1`).
- [C11 Runtime ABI Reference (`runtime/boelen_rt.h`)](./reference/runtime-abi.md) — exported structs, checked arithmetic, and standalone helpers.
- [Workspace Crates Reference](./reference/crates/README.md) — dependency graph and API reference for all 12 crates (`boelen-platform` through `boelen-cli`).
- [Glossary](./glossary.md) — concise definitions of Boelen terms.

## Explanation *(understanding-oriented)*

- [3-Layer Hybrid Architecture](./explanation/architecture.md) — how the frontend, compiler pipeline, runtime, and planned features fit together.
- [`@native` vs `@py` and Zero-Copy Shared Memory](./explanation/native-vs-py-and-shm.md) — execution zones, `BLNA` SHM framing, fault isolation, and ASGI/WSGI bridging.
- [Runtime Model](./explanation/runtime-model.md) — Epoch Arena, `BoelenVal`, colorless async, checked `i64` arithmetic, and crash replay.

## Project Records

Historical architecture specs, roadmap decisions, and task tracking:

- [Technical Specification (`spec.md`)](./project/spec.md)
- [Implementation Plan (`plan.md`)](./project/plan.md)
- [Task Breakdown (`tasks.md`)](./project/tasks.md)
