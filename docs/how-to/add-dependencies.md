# How to Add Dependencies

Use `boelen add <package>` to add either a native Rust substitution or a PyPI package (resolved via `uv`) to your Boelen project.

## Prerequisites

- An initialized Boelen project containing `boelen.toml` in the current working directory.
- `uv` installed and available on `PATH` for non-substituted PyPI packages (see [How to Set Up a Local Development Toolchain](./dev-setup.md)).

## Add a Package

Run from inside your project directory:

```bash
boelen add <package>
```

From the Boelen workspace without installing the binary globally:

```bash
cargo run --manifest-path /path/to/boelen/Cargo.toml -p boelen-cli -- add <package>
```

`boelen add` reads `boelen.toml` and any existing `boelen.lock` (creating a lockfile with `version = 1` if missing), then takes one of two branches:

### Case A: Native Substitution Available

If `<package>` matches an entry in the built-in native substitution registry (`boelen-pkg`):

| PyPI Package | Native Replacement | Version |
| :--- | :--- | :--- |
| `ujson` | `serde_json` | `1.0` |
| `orjson` | `serde_json` | `1.0` |
| `tomli` | `toml` | `0.8` |

`boelen add` skips `uv` and writes:

- `boelen.toml`: `{ version = "<ver>", source = "native" }` under `[dependencies]`
- `boelen.lock`: `source = "native:<crate>"` and `native_sub = true`

### Case B: Standard PyPI Package

Otherwise, `boelen add`:

1. Runs `uv pip install <package>`.
2. Generates a stub file at `.boelen/stubs/<package>.pyi` (currently emits a generic `def __getattr__(name: str) -> Any: ...` stub; AST/runtime introspection is not yet implemented).
3. Stores the stub bytes in the content-addressed global store (`~/.boelen/store/<hash>/<package>.pyi`, or `%USERPROFILE%\.boelen\store\<hash>\<package>.pyi` on Windows) using a 64-bit FNV-1a hash.
4. Updates `boelen.toml` with `<package> = "*"` and `boelen.lock` with `source = "pypi"`, `sha256 = "<hash>"`, and `native_sub = false`.

> [!NOTE]
> The lockfile field is named `sha256`, but the current `boelen-pkg` implementation populates it with the 64-bit FNV-1a hex digest of the generated stub bytes from `GlobalStore::put_bytes`.

## Verify the Result

Check that both `boelen.toml` and `boelen.lock` list the new package:

```bash
cat boelen.toml
cat boelen.lock
```

For PyPI packages, verify `.boelen/stubs/<package>.pyi` exists.

## Split-Cell Builds for Heavy ML Packages

If you add any of `torch`, `tensorflow`, `pandas`, `scipy`, or `transformers` (or set `split_cell = true` under `[build]` in `boelen.toml`), running `boelen build` automatically emits:

- `dist/core/<name>[.exe]` — native binary
- `dist/compute/requirements.txt` — non-native dependencies filtered by `shake_py_deps`

## Related References

- [Manifest & Lockfile Reference](../reference/manifest.md)
- [`boelen-pkg` Crate Reference](../reference/crates/boelen-pkg.md)
