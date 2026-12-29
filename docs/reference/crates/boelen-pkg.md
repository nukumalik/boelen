# `boelen-pkg`

Package management helpers for `boelen add` and `boelen build`: `uv` subprocess wrapper, content-addressed global store, native substitution registry, `.pyi` stub generator, and split-cell dependency filtering.

- **Crate path:** `crates/boelen-pkg/`
- **Dependencies:** `boelen-manifest`, `boelen-platform`, `thiserror`

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | Public re-exports |
| `src/uv.rs` | `UvError`, `uv_install(package)` shelling out to `uv pip install <package>` |
| `src/store.rs` | `fnv1a_hex(bytes)`, `GlobalStore` (`~/.boelen/store`, hardlink with copy fallback) |
| `src/substitution.rs` | `lookup_native_substitution(package)` (3-entry hardcoded table) |
| `src/stub_gen.rs` | `generate_stub(stubs_dir, package, exported_symbols)` |
| `src/shaker.rs` | `needs_split_cell(&BoelenConfig)`, `shake_py_deps(&BoelenConfig)` |

## Native Substitution Registry (`src/substitution.rs`)

| PyPI Package | Native Crate | Version |
| :--- | :--- | :--- |
| `ujson` | `serde_json` | `1.0` |
| `orjson` | `serde_json` | `1.0` |
| `tomli` | `toml` | `0.8` |

## Split-Cell Trigger Packages (`src/shaker.rs`)

`needs_split_cell` returns `true` when `build.split_cell == Some(true)` or any dependency key (case-insensitive) matches: `torch`, `tensorflow`, `pandas`, `scipy`, `transformers`.

## Current Limitations

- `GlobalStore` hashes content with 64-bit FNV-1a rather than SHA-256 (even though `boelen.lock` stores it in `sha256`).
- `generate_stub` emits `def <sym>(*args: Any, **kwargs: Any) -> Any: ...` for explicit symbol names, or `def __getattr__(name: str) -> Any: ...` when empty; no Python AST or runtime introspection is implemented.
- `shake_py_deps` is a manifest-level filter that excludes `source: Some("native")` entries rather than performing import-graph tree shaking.
