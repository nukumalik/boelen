# `boelen-manifest`

TOML parsers and serializers for `boelen.toml`, `boelen.lock`, and `.boelen/types.lock`.

- **Crate path:** `crates/boelen-manifest/`
- **Dependencies:** `serde`, `thiserror`, `toml`

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | `ManifestError` enum and public re-exports |
| `src/config.rs` | `BoelenConfig`, `ProjectMeta`, `SurfaceConfig`, `BuildConfig`, `DependencySpec` |
| `src/lockfile.rs` | `BoelenLock`, `LockedPackage` |
| `src/types_lock.rs` | `TYPES_LOCK_SCHEMA`, `TypesLock`, `LockMeta`, `LockMode`, `Tier`, `TypeEntry`, `CapabilityEntry` |

## Key Public API

- Constant: `TYPES_LOCK_SCHEMA = "boelen-lock/v1"`
- `BoelenConfig::from_toml(&str)` / `to_toml(&self)`
- `BoelenLock::from_toml(&str)` / `to_toml(&self)`
- `TypesLock::from_toml(&str)` / `to_toml(&self)` — validates `meta.schema == TYPES_LOCK_SCHEMA`, returning `ManifestError::UnsupportedSchema` on mismatch.

## Current Limitations

- All parsers operate purely on in-memory TOML strings; `ManifestError::Io` is defined but unused inside this crate.
- No semantic validation is performed on `BoelenConfig` fields (such as `surface.kind` or `opt_level`) or `BoelenLock.version`.

For full field-by-field schemas, see [Manifest & Lockfile Reference](../manifest.md).
