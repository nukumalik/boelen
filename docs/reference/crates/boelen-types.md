# `boelen-types`

Boundary-oriented type inference, auto-mutability tracking, Smart Type Lowering, `dict` Unified Shape Struct analysis, and loop `range()` overflow analysis.

- **Crate path:** `crates/boelen-types/`
- **Dependencies:** `boelen-frontend`, `boelen-manifest` (declared, unused in `src/`)

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | Public re-exports |
| `src/env.rs` | `BoelenType`, `StructField`, `LocalInfo`, `TypeEnv`, `from_ann`, `unify` |
| `src/infer.rs` | Two-pass module/function inference (`infer_module`, `TypedModule`, `TypedFunction`) |
| `src/dict_shape.rs` | Intra-procedural `dict` key analysis (`DictShape::AutoStruct` vs `HashMap`) |
| `src/lowering.rs` | Maps `BoelenType` → native ABI `LoweredType` |
| `src/range.rs` | Analyzes `for ... in range(...)` loops for overflow-check elision |

## Key Public API

- `BoelenType::from_ann(ann: &TypeAnn) -> Self`
- `BoelenType::unify(&self, other: &Self) -> Self`
- `infer_module(ast: &BoelenAst) -> TypedModule`
- `analyze_dict_shapes(func: &FunctionDef) -> BTreeMap<String, DictShape>`
- `lower_type(ty: &BoelenType) -> LoweredType`
- `analyze_ranges(func: &FunctionDef) -> BTreeMap<String, LoopRangeInfo>`
- `IntRange::is_safe_for_inc(self) -> bool`

## Current Limitations

- No type errors or diagnostics are emitted; mismatches silently unify to `BoelenType::Any`.
- `BoelenType::from_ann` maps non-optional unions (`T1 | T2`) and unknown generics to `Any`, and unrecognized named types to `Dataclass(other)` without verifying `TypeEnv::dataclasses`.
- `infer_expr` falls through to `Any` for `Attribute` and `Tuple`, does not check `Call` argument types, and hardcodes `Dict` key type to `Str`.
- `analyze_dict_shapes` only inspects literal value types and direct `name = {...}` assignments; aliasing, function calls, and `With` blocks are not tracked for demotion.
- `analyze_ranges` assumes `overflow_check = false` for non-constant `range(0, n)` without checking `n`'s bounds, and does not recurse into `Match` or `With`.
