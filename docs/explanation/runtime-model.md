# Runtime Model: Epoch Arena, `BoelenVal`, Colorless Async & Crash Replay

The `boelen-rt` crate models request/task lifetimes around **epochs** rather than global garbage collection or manual per-object freeing in generated code.

## Epoch Arena (`boelen-rt::arena`)

Each request or logical task can run inside an `EpochArena`:

- Allocations bump an offset in O(1) inside a contiguous byte buffer.
- Values that must outlive the epoch are explicitly copied out via `promote()` into a `PromotedSnapshot(Arc<[u8]>)`.
- When the epoch ends or is cancelled, `reset()` reclaims the entire arena in bulk instead of freeing objects individually.

This pairs well with HTTP request lifecycles where most intermediate allocations die together when the response is sent.

## Colorless Async (`boelen-rt::async_rt`)

`EpochContext` binds an `EpochArena` to a Tokio cancellation token and an `EpochTaskGroup`:

- Tasks spawned into the group share the parent epoch's cancellation lifecycle.
- Calling `cancel_and_reset()` cancels spawned work and resets the arena together, avoiding dangling per-request tasks or leaked scratch memory.

## Compact Dynamic Value (`BoelenVal`)

When a value cannot be lowered to a single primitive type, `boelen-rt::value::BoelenVal` provides a fixed 16-byte `#[repr(C)]` tagged enum covering:

- `None`
- `Bool(bool)`
- `Int(i64)`
- `Float(f64)`
- `Handle(u64)`

The fixed 16-byte layout keeps value passing compact and predictable across ABI boundaries.

## Checked Arithmetic vs `BigInt`

In `boelen-rt::bigint` and `boelen-rt::ffi`, checked `i64` operations (`boelen_i64_add_checked`, `boelen_i64_sub_checked`, `boelen_i64_mul_checked`) detect signed 64-bit overflow and report it via a boolean flag.

> [!NOTE]
> Automatic promotion to an arbitrary-precision `BigInt` value on overflow is described in the spec, but **not yet implemented** in `boelen-rt`. Today, overflowing operations return `0` and set the overflow flag to `true`.

## Epoch Crash Replay & Unified Tracebacks

- **`CrashSnapshot` (`boelen-rt::replay`):** Saves redacted key-value metadata to `.boelen/crashes/<id>.bcrash` so `boelen replay <id>` can inspect failures without leaking secrets. Full binary arena snapshot restoration and deterministic re-execution are planned for future iterations.
- **`UnifiedTraceback` (`boelen-rt::traceback`):** Combines `@native` and `@py` `PyFrame`s into a single stack trace with both `format_pythonic()` (human-readable) and `format_compact()` (token-efficient for AI agents).

## Related Documentation

- [`boelen-rt` Crate Reference](../reference/crates/boelen-rt.md)
- [C11 Runtime ABI Reference](../reference/runtime-abi.md)
- [How to Replay an Epoch Crash Snapshot](../how-to/replay-crash.md)
