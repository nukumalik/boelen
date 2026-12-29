# `boelen-codegen-c`

Emits C11 source code and `boelen-bsmap/v1` line source maps from `IrModule`, and discovers/invokes host C11 compilers.

- **Crate path:** `crates/boelen-codegen-c/`
- **Dependencies:** `boelen-frontend`, `boelen-ir`, `boelen-types`, `thiserror`

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | Public re-exports |
| `src/bsmap.rs` | `SourceMapEntry`, `SourceMap`, `encode()` (`boelen-bsmap/v1`) |
| `src/emitter.rs` | `EmitOutput`, `emit_c(module)` (C11 codegen + `#line` directives + `.bsmap` tracking) |
| `src/toolchain.rs` | `CCompilerKind`, `CCompiler`, `ToolchainError`, `detect_compiler()`, `compile_c_to_binary(...)` |

## Key Public API

- `emit_c(module: &IrModule) -> EmitOutput`
- `SourceMap::new(py_file)`, `record(c_line, py_line)`, `encode() -> String`
- `detect_compiler() -> Result<CCompiler, ToolchainError>` — probes in order: `zig cc` → `clang` → `gcc` → `cl`
- `compile_c_to_binary(compiler, c_file, include_dir, output_bin, release) -> Result<(), ToolchainError>`

## Current Limitations

- `@py` functions are skipped completely during emission (no sidecar dispatch stub is generated).
- `c_type` falls back to `int64_t` for types other than `I64`, `F64`, `Bool`, `Str`, and `Unit`.
- `SetField`, `SetIndex`, `ForEach`, `Raise`, and `Pass` statements are ignored.
- `Try` emits comment blocks for `body`/`finalbody` and drops `handler`; `With` emits a plain block without context-manager protocol calls; `ForRange` assumes a positive step (`<` and `+=`) and ignores `overflow_check`.
- `MethodCall`, `Field`, `Index`, `List`, `Dict`, and non-`print` `FString` expressions emit `"0"`.
- `#line` directives are emitted at global and function granularity only (`.bsmap` records per-statement mappings).
- `compile_c_to_binary` compiles with `-DBOELEN_RT_STANDALONE` instead of linking `libboelen_rt.a`.
