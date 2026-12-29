# `boelen-frontend`

Pythonic source parser (backed by `rustpython-parser`), AST definition, compact diagnostics, and static rule checking.

- **Crate path:** `crates/boelen-frontend/`
- **Dependencies:** `rustpython-parser`, `thiserror`, `boelen-manifest` (declared, unused in `src/`)

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | Re-exports AST, diagnostics, parser, and rule-checking APIs |
| `src/ast.rs` | `BoelenAst`, `Span`, `Stmt`/`StmtKind`, `Expr`/`ExprKind`, `TypeAnn`, `Pattern`, operators |
| `src/diagnostics.rs` | `Severity`, `Diagnostic`, `format_compact()` (`file:line:col severity[code]: msg | hint: ...`) |
| `src/parser.rs` | Converts `rustpython-parser` AST into `BoelenAst` with 1-indexed `Span`s and `ParseError` |
| `src/rules.rs` | `check_rules` and `is_upper_snake_case` static checks |

## Key Public API

- `parse_module(source: &str, file: &str) -> Result<BoelenAst, ParseError>`
- `check_rules(ast: &BoelenAst) -> Vec<Diagnostic>`
- `is_upper_snake_case(name: &str) -> bool`
- `FunctionDef::is_py(&self) -> bool`, `ClassDef::is_dataclass(&self) -> bool`
- `Diagnostic::error(...)`, `with_hint(...)`, `format_compact(&self)`

## Static Rules (`src/rules.rs`)

| Code | Condition |
| :--- | :--- |
| `E001` | Reassignment to an `UPPER_SNAKE_CASE` constant (including `CONST[i] = ...`) |
| `E002` | Call to a mutating method (`MUTATING_METHODS`) on an `UPPER_SNAKE_CASE` constant |
| `E003` | Call to `eval`, `exec`, or `compile` inside `@native` code |

## Current Limitations

- `Assign`/`Delete` keep only the first target (`a = b = 1` drops extra targets).
- `For` and `ListComp` only accept simple identifier targets (`Expr::Name`); `ListComp` keeps only the first generator.
- Unsupported syntax (`Lambda`, `Set`, `DictComp`, `SetComp`, `Yield`, `Await`, `Assert`, `Global`, `Nonlocal`, `Slice`, `Starred`) returns `ParseError::Unsupported` (`E010`).
- Function signatures only process positional `args.args` (`posonlyargs`, `kwonlyargs`, `vararg`, `kwarg` are ignored).
- Unrecognized type annotations fall back to `TypeAnn::Named("Any")`.
- `E001`/`E002` do not track indirect aliases (`x = CONST; x.append(1)`), attribute writes (`CONST.x = 1`), or tuple unpacking.
