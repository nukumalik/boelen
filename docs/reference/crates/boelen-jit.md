# `boelen-jit`

In-memory dev execution backend prototype with C11 fallback detection.

- **Crate path:** `crates/boelen-jit/`
- **Dependencies:** `boelen-frontend`, `boelen-ir`, `boelen-rt`, `boelen-types`, `thiserror`

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | Module declarations and re-exports (documents future Cranelift drop-in intent) |
| `src/fallback.rs` | `FallbackReason::{IsPyZone, UnsupportedStmt}`, `needs_c11_fallback(&IrFunction)` |
| `src/compiler.rs` | `JitError`, `JitCompiledModule`, `compile_in_memory(&IrModule)` |

## Key Public API

- `needs_c11_fallback(func: &IrFunction) -> Option<FallbackReason>` — flags `func.is_py` or functions containing `Try` (`"try/except"`) or `With` (`"with"`).
- `compile_in_memory(module: &IrModule) -> Result<JitCompiledModule, JitError>`
- `JitCompiledModule::eval_f64(&self, func_name, args) -> Result<f64, JitError>`

## Current Limitations (Prototype / Planned Cranelift)

- **No Cranelift dependency exists yet.** `compile_in_memory` currently validates `needs_c11_fallback` and clones `IrFunction`s into a `BTreeMap`.
- `eval_f64` is an in-memory IR interpreter supporting only `Assign`, `Return(Some(_))`, `Int`, `Float`, `Var`, and arithmetic `BinOp` (`Add`, `Sub`, `Mul`, `Div`, `FloorDiv`, `Mod`, `Pow`). Other expressions return `0.0`, other operators return `lhs`, and other statements are ignored.
- `boelen-jit` is not currently invoked by `boelen dev` (only exercised via crate/integration tests).
