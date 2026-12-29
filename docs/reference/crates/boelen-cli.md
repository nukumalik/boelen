# `boelen-cli`

The `boelen` command-line binary orchestrating project initialization, dev serving, dependency installation, environment diagnostics, native builds, and crash snapshot inspection.

- **Crate path:** `crates/boelen-cli/`
- **Binary:** `boelen` (`src/main.rs`)
- **Dependencies:** `anyhow`, `axum`, `clap`, `tokio`, and all 11 library crates (`boelen-jit` and `boelen-pybridge` are currently used in integration tests only, not in `src/`)

## Modules

| Module | Subcommand |
| :--- | :--- |
| `src/main.rs` | `clap` parser and command dispatch |
| `src/commands/init.rs` | `boelen init <name>` |
| `src/commands/dev.rs` | `boelen dev [--host] [--port]` |
| `src/commands/add.rs` | `boelen add <package>` |
| `src/commands/doctor.rs` | `boelen doctor [--perf]` |
| `src/commands/build.rs` | `boelen build [--release]` |
| `src/commands/replay.rs` | `boelen replay <id>` |

## Integration Tests (`tests/`)

- `conformance_tier1.rs` — Tier 1 `@native` conformance suite
- `dev_type_profiler.rs` — `TypeProfiler` flushing `.boelen/types.lock`
- `epoch_replay.rs` — `CrashSnapshot` redaction and replay loading
- `hotswap_zero_drop.rs` — `HotSwapSlot` concurrent zero-drop swaps
- `init_and_build.rs` — end-to-end `init` + `build`
- `security.rs` — capability/sandbox policy checks
- `split_cell_build.rs` — split-cell `dist/core/` + `dist/compute/requirements.txt` output

For full flag descriptions, defaults, outputs, and exit codes, see [CLI Reference](../cli.md).
