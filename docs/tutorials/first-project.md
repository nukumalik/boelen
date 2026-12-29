# Build Your First Boelen Project

In this tutorial, we will initialize a new Boelen project, verify the local toolchain, run the development server, and compile a native binary.

## Prerequisites

- A working local toolchain (`rustc`/`cargo`, Python 3.11–3.15, a C11 compiler, and `uv`). If any tool is missing, follow [How to Set Up a Local Development Toolchain](../how-to/dev-setup.md) first.
- The Boelen repository built locally (commands below run `boelen` via `cargo run -p boelen-cli --` from the workspace root).

## Step 1: Verify Your Toolchain

Run `boelen doctor` from the Boelen repository root:

```bash
cargo run -p boelen-cli -- doctor
```

You should see status lines for your OS, architecture, sandbox capability label, and each required tool (`rustc`, `python`/`python3`, C11 compiler, and `uv`), exiting with code `0` when all four are detected.

If any required tool is missing, `boelen doctor` exits with code `1` and reports which check failed. Install the missing tool and re-run the command before continuing.

## Step 2: Initialize a New Project

Create a project directory named `hello-boelen`:

```bash
cargo run -p boelen-cli -- init hello-boelen
```

This fails if `hello-boelen` already exists. On success, it creates:

```text
hello-boelen/
├── .gitignore
├── boelen.toml
└── app/
    └── main.py
```

- `boelen.toml` contains `[project]` metadata (`version = "0.1.0"`, `entry = "app/main.py"`) and `[surface]` configured with `kind = "cli-surface"`.
- `app/main.py` contains a starter script with an immutable `TAX_RATE` constant, a `calc_total` function, and a `print(...)` call.
- `.gitignore` ignores `/.boelen/` and `/dist/`.

## Step 3: Build a Native Binary

Change into the new project directory and compile it (using `--manifest-path` so Cargo still finds the workspace):

```bash
cd hello-boelen
cargo run --manifest-path ../Cargo.toml -p boelen-cli -- build --release
```

The build pipeline parses `app/main.py`, checks static language rules, runs type inference and IR lowering, emits C11 source plus a compact source map, and compiles a native binary using your detected C11 compiler.

Inspect the generated outputs:

- `.boelen/build/<name>.c` — generated C11 source
- `.boelen/build/<name>.bsmap` — `boelen-bsmap/v1` line source map
- `.boelen/build/boelen_rt.h` — embedded C11 runtime ABI header
- `dist/hello-boelen` (or `dist/hello-boelen.exe` on Windows) — compiled native binary

Run the binary to see the output of the starter `app/main.py`:

```bash
./dist/hello-boelen
# Windows PowerShell:
# .\dist\hello-boelen.exe
```

## Step 4: Start the Development Server

Start the dev server from inside `hello-boelen`:

```bash
cargo run --manifest-path ../Cargo.toml -p boelen-cli -- dev --host 127.0.0.1 --port 8000
```

This starts the built-in `axum` HTTP surface on `127.0.0.1:8000` (serving `/health` and `/checkout`), writes `.boelen/types.lock` every 250 ms via `TypeProfiler`, and watches `app/` every 500 ms for changes to re-run compilation.

In a second terminal, check the health endpoint:

```bash
curl http://127.0.0.1:8000/health
```

Stop the server with `Ctrl+C` when finished.

## Step 5: Clean Up

If you only created `hello-boelen` for this walkthrough, remove the directory once you stop the dev server:

```bash
cd ..
rm -rf hello-boelen
# Windows PowerShell:
# Remove-Item -Recurse -Force hello-boelen
```

## Next Steps

- Understand the compiler pipeline in [3-Layer Hybrid Architecture](../explanation/architecture.md).
- Learn how to manage dependencies in [How to Add Dependencies](../how-to/add-dependencies.md).
- Look up every command and flag in [CLI Reference](../reference/cli.md).
