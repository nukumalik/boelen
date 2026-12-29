# CLI Reference (`boelen`)

Reference for the `boelen` command-line interface defined in `crates/boelen-cli/src/main.rs` (v0.1.0).

## Synopsis

```text
boelen <COMMAND>
```

Global flags provided by `clap`: `-h`/`--help`, `-V`/`--version`.

## Exit Codes

| Code | Meaning |
| :--- | :--- |
| `0` | Command succeeded (`doctor` exits `0` when all required tools are found or `--perf` is set). |
| `1` | Command returned an error (`anyhow::Result`) or `doctor` detected a missing required tool. |

## Subcommands

### `boelen init <name>`

Initialize a new Boelen project directory.

- **Arguments:**
  - `<name>` (required, positional): Target directory name. Fails if the directory already exists.
- **Files created:**
  - `<name>/boelen.toml` — `version = "0.1.0"`, `entry = "app/main.py"`, `[surface] kind = "cli-surface"`
  - `<name>/app/main.py` — starter script with `TAX_RATE`, `calc_total`, and `print(...)`
  - `<name>/.gitignore` — ignores `/.boelen/` and `/dist/`

### `boelen dev`

Run the local development HTTP server with periodic `TypeProfiler` flushing and an `app/` file watcher.

- **Options:**
  - `--host <HOST>` (default: `"127.0.0.1"`)
  - `--port <PORT>` (default: `8000`)
- **Behavior:**
  - Starts `axum` via `boelen_http::build_router` serving `/health` and `/checkout`.
  - Flushes `.boelen/types.lock` every `250 ms` in `observe` mode.
  - Polls `app/` modification times every `500 ms` and triggers `compile_project(proj, false)` on change (ignores compile errors and does not hot-reload the running server).
- **Files written:** `.boelen/types.lock`, plus `.boelen/build/*` and `dist/*` on rebuild.

### `boelen add <package>`

Add a dependency using the built-in native substitution registry or `uv`.

- **Arguments:**
  - `<package>` (required, positional): Package name to add.
- **Behavior:**
  - Requires `boelen.toml` in the current working directory.
  - Native substitution hit (`ujson`, `orjson`, `tomli`): updates `boelen.toml` (`source = "native"`) and `boelen.lock` (`source = "native:<crate>"`, `native_sub = true`) without invoking `uv`.
  - Otherwise: runs `uv pip install <package>`, writes `.boelen/stubs/<package>.pyi` (generic `__getattr__` stub), stores bytes in `~/.boelen/store/<fnv1a>/<package>.pyi`, and updates `boelen.toml` (`"*"`) and `boelen.lock` (`source = "pypi"`, `sha256 = Some(<fnv1a>)`, `native_sub = false`).

### `boelen doctor`

Check local toolchain and OS sandbox readiness, or display the Migration Heat Map.

- **Options:**
  - `--perf` (flag, default: `false`): Prints `Migration Heat Map (top Tier 2 @py functions):` and exits `0`.
    - **Implementation status:** Currently prints a hardcoded sample entry (`app.ml.analyze_trend`, `14 ms`, `1 crossings`).
- **Default checks (without `--perf`):**
  - Prints OS, architecture, and `current_platform().sandbox_capability().label()`.
  - Probes `rustc --version`, `python3`/`python --version`, C11 compiler (`clang`, `gcc`, `zig`, or `cl`), and `uv --version` (all required).
  - Exits `0` if all four required tools are detected; `1` otherwise.

### `boelen build`

Compile the project into a native binary via `boelen-frontend` → `boelen-types` → `boelen-ir` → `boelen-codegen-c`.

- **Options:**
  - `--release` (flag, default: `false`): Passes release optimization flags to the detected C11 compiler.
- **Files written:**
  - `.boelen/build/<name>.c`
  - `.boelen/build/<name>.bsmap`
  - `.boelen/build/boelen_rt.h`
  - Standard layout: `dist/<name>[.exe]`
  - Split-cell layout (when `build.split_cell = true` or a heavy ML dependency is declared): `dist/core/<name>[.exe]` and `dist/compute/requirements.txt`

### `boelen replay <id>`

Load and print a recorded epoch crash snapshot.

- **Arguments:**
  - `<id>` (required, positional): Crash ID corresponding to `.boelen/crashes/<id>.bcrash`.
- **Behavior:** Loads metadata via `boelen_rt::CrashSnapshot::load` and prints `epoch_id`, `id`, `error`, and `fields`. Does not re-execute code or restore binary arena state.
