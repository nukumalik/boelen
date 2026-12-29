# `boelen-rt`

Core Boelen runtime (`staticlib` + `rlib`): epoch bump arena, structured Tokio epoch cancellation, checked `i64` arithmetic + C FFI exports, lock-free mailbox descriptor ring, dev-mode type profiler, crash replay snapshots, unified tracebacks, and the 16-byte `BoelenVal`.

- **Crate path:** `crates/boelen-rt/`
- **Dependencies:** `boelen-manifest`, `boelen-platform`, `static_assertions`, `tokio`

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | Module declarations and public re-exports |
| `src/arena.rs` | `EpochId`, `PromotedSnapshot`, `EpochArena` O(1) bump allocator |
| `src/async_rt.rs` | `EpochContext`, `EpochTaskGroup` bound to Tokio cancellation |
| `src/bigint.rs` | Checked `i64` `checked_add`, `checked_sub`, `checked_mul` |
| `src/ffi.rs` | `#[unsafe(no_mangle)] extern "C"` exports for C11 callers |
| `src/mailbox.rs` | 64-byte `BoelenMailDesc`, trace span packing, `MailboxRing` |
| `src/profiler.rs` | Thread-safe `TypeProfiler` flushing `.boelen/types.lock` |
| `src/replay.rs` | `CrashSnapshot` saving/loading `.boelen/crashes/<id>.bcrash` |
| `src/traceback.rs` | `PyFrame`, `UnifiedTraceback` (Pythonic & compact AI formatting) |
| `src/types.rs` | `BoelenStr`, `BoelenBytes`, `BoelenVecI64`, `BoelenOpt*`, `BoelenResultI64`, `BoelenMap` |
| `src/value.rs` | 16-byte `#[repr(C)]` `BoelenVal` tagged enum |

## Key Public API

- `EpochArena::{new, epoch_id, used, capacity, live_allocs, total_resets, alloc_offset, alloc_bytes, slice, promote, reset}`
- `EpochContext::{new, epoch_id, is_cancelled, subscribe_cancel, cancel, arena, task_group}`
- `EpochTaskGroup::{spawn, cancel_and_reset}`
- `BoelenMailDesc` (`#[repr(C, align(64))]`): `new`, `state`, `set_state`, `fn_id`, `is_batch`, `to_bytes`, `from_bytes`
- `MailboxRing::{new, capacity, push, claim, complete_slot, slot_state}`
- `TypeProfiler::{new, record, snapshot, flush_to_file}`
- `CrashSnapshot::{new_redacted, save, load}`
- `UnifiedTraceback::{from_trace_span, push_frame, format_pythonic, format_compact}`
- C FFI (`src/ffi.rs`): `boelen_i64_add_checked`, `boelen_i64_sub_checked`, `boelen_i64_mul_checked`, `boelen_vec_i64_new`, `boelen_vec_i64_push`, `boelen_vec_i64_free`

## Current Limitations

- `bigint.rs` / `ffi.rs` only detect `i64` overflow (returning `(0, true)` / setting `*overflowed = true`); no arbitrary-precision `BigInt` runtime type is implemented yet.
- `ffi.rs` exports only the 6 symbols above; `boelen_print_bool` and `boelen_print_float` live only in `runtime/boelen_rt.h` under `BOELEN_RT_STANDALONE`.
- `MailboxRing` is an in-process Rust heap structure (`Box<[Mutex<BoelenMailDesc>]>`) rather than shared-memory mapped memory; in `claim()`, a racing producer that has not yet written `MAIL_STATE_QUEUED` causes an immediate `Err(MailboxError::Empty)`.
- `CrashSnapshot` stores string key-value metadata rather than binary epoch arena memory; `save` does not escape newlines, and `load` uses the caller's `id` argument instead of `id=` inside the file.

See also [C11 Runtime ABI Reference](../runtime-abi.md) and [Runtime Model Explanation](../../explanation/runtime-model.md).
