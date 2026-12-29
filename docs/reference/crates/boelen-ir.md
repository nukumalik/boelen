# `boelen-ir`

Structured intermediate representation (`Boelen IR`), AST-to-IR lowering, deterministic IR printer, Graph Splitter, and Loop Inversion analysis.

- **Crate path:** `crates/boelen-ir/`
- **Dependencies:** `boelen-frontend`, `boelen-types`

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | Re-exports core IR types and pass entrypoints |
| `src/ir.rs` | `IrModule`, `IrGlobalConst`, `IrStruct`, `IrFunction`, `IrStmt`/`IrStmtKind`, `IrExpr`, `IrFPart` |
| `src/lower.rs` | `lower_module(ast, typed) -> IrModule` |
| `src/printer.rs` | `print_module(module) -> String` (deterministic text representation) |
| `src/splitter.rs` | `split_module(module) -> BTreeMap<String, SplitDecision>` (`Tier1Native`, `Tier2Py`, `Tier3Rejected`) |
| `src/loop_inversion.rs` | `find_batchable_loops(module) -> Vec<BatchPlan>` |

## Key Public API

- `lower_module(ast: &BoelenAst, typed: &TypedModule) -> IrModule`
- `print_module(module: &IrModule) -> String`
- `split_module(module: &IrModule) -> BTreeMap<String, SplitDecision>`
- `find_batchable_loops(module: &IrModule) -> Vec<BatchPlan>`

## Current Limitations

- `lower.rs`:
  - `BigInt` literals fall back to `i64::MAX` on `i64` parse failure.
  - Chained `Compare` keeps only the first comparator; `Try` and `With` keep only the first handler/item.
  - `ForRange.overflow_check` is always initialized to `false` (even though `IrFunction.loop_overflow_checks` is populated from `tf.loop_ranges`).
- `splitter.rs`: Uses fixed slices (`PY_PACKAGES`, `TIER3_BUILTINS`) and skips scanning `AugAssign`, `Match`, `Try`, `Raise`, `SetField`, `SetIndex`, `IfExp`, `List`, `Dict`, `Compare`, and `FString`.
- `loop_inversion.rs`: Analysis-only — emits `BatchPlan` structs for top-level `ForRange` loops calling `@py` functions directly, without rewriting the IR.
