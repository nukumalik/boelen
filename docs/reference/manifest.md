# Manifest & Lockfile Reference

Schema reference for `boelen.toml`, `boelen.lock`, and `.boelen/types.lock`, grounded in `crates/boelen-manifest/src/`.

## `boelen.toml` (`BoelenConfig`)

Defined in `crates/boelen-manifest/src/config.rs`.

| Section / Key | Type | Required | Notes |
| :--- | :--- | :--- | :--- |
| `project.name` | `string` | Yes | Project name. |
| `project.version` | `string` | Yes | Semver string (e.g., `"0.1.0"`). |
| `project.entry` | `string` | No | Entry Python file; `boelen build` defaults to `"app/main.py"`. |
| `project.description` | `string` | No | Optional project summary. |
| `surface.kind` | `string` | No* | Required if `[surface]` is present (e.g., `"http-surface"`, `"cli-surface"`). |
| `surface.host` | `string` | No | Optional bind host. |
| `surface.port` | `u16` | No | Optional bind port. |
| `build.split_cell` | `bool` | No | Forces split-cell build layout (`dist/core/` + `dist/compute/`). |
| `build.opt_level` | `string` | No | Optional optimization level string (parsed, not validated by `boelen-manifest`). |
| `dependencies.<name>` | `string` \| table | No | Shorthand `"^2.2"` or `{ version = "1.0", source = "native" }`. |

Example (exact structure from `config.rs` unit test):

```toml
[project]
name = "checkout-api"
version = "0.1.0"
entry = "app/main.py"

[surface]
kind = "http-surface"
host = "127.0.0.1"
port = 8000

[build]
split_cell = true

[dependencies]
pandas = "^2.2"
serde_json = { version = "1.0", source = "native" }
```

## `boelen.lock` (`BoelenLock`)

Defined in `crates/boelen-manifest/src/lockfile.rs`.

| Key | Type | Required | Notes |
| :--- | :--- | :--- | :--- |
| `version` | `u32` | Yes | Lockfile format version (currently `1`). |
| `packages.<name>.version` | `string` | Yes | Locked package version string. |
| `packages.<name>.source` | `string` | Yes | `"pypi"` or `"native:<crate>"`. |
| `packages.<name>.sha256` | `string` | No | Digest string (currently populated with 64-bit FNV-1a hex by `boelen-pkg`). |
| `packages.<name>.native_sub` | `bool` | No | `true` when resolved via native substitution registry. |

## `.boelen/types.lock` (`TypesLock`)

Defined in `crates/boelen-manifest/src/types_lock.rs`. Constant: `TYPES_LOCK_SCHEMA = "boelen-lock/v1"`.

`TypesLock::from_toml` validates that `meta.schema == "boelen-lock/v1"`, returning `ManifestError::UnsupportedSchema` otherwise.

### `[meta]` (`LockMeta`)

| Key | Type | Required | Values / Notes |
| :--- | :--- | :--- | :--- |
| `schema` | `string` | Yes | Must be `"boelen-lock/v1"`. |
| `compiler` | `string` | Yes | Compiler version string (e.g., `"0.1.0"`). |
| `mode` | `enum` | Yes | `"observe"` or `"enforce"`. |

### `[types."<symbol>"]` (`TypeEntry`)

| Key | Type | Required | Notes |
| :--- | :--- | :--- | :--- |
| `tier` | `enum` | Yes | `"native"` or `"py"`. |
| `kind` | `string` | No | Optional symbol kind (e.g., `"auto_struct"`). |
| `args` | `table<string, string>` | No | Argument name → type string map. |
| `fields` | `table<string, string>` | No | Struct field name → type string map. |
| `return` | `string` | No | Serialized as `return` (`return_type` in Rust). |
| `overflow_check` | `bool` | No | Whether checked overflow guards are required. |
| `reason` | `string` | No | Reason for tier assignment (e.g., `"pypi:pandas"`). |
| `batchable` | `bool` | No | Indicates whether `@py` calls can be batched. |

### `[capabilities."<package>"]` (`CapabilityEntry`)

| Key | Type | Required | Notes |
| :--- | :--- | :--- | :--- |
| `net` | `bool` | Yes | Allow outbound network access. |
| `fs_read` | `string[]` | Yes | Allowed read paths (declared in config; not enforced by `SandboxPolicy::check_action` yet). |
| `fs_write` | `bool` | Yes | Allow filesystem writes. |
| `env` | `string[]` | Yes | Allowed environment variable names. |
| `exec` | `bool` | Yes | Allow subprocess execution. |
| `max_mem_mb` | `u64` | Yes | Memory cap in MiB. |
| `timeout_ms` | `u64` | Yes | Execution timeout in ms. |
| `stub_sha256` | `string` | Yes | Stub digest string. |

> [!NOTE]
> All three manifest parsers operate purely on TOML strings (`from_toml` / `to_toml`). `ManifestError::Io` is defined in `boelen-manifest` but unused inside the crate; callers perform file I/O directly.
