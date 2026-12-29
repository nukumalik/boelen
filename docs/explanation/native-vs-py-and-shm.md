# `@native` vs `@py` and Zero-Copy Shared Memory

Boelen separates predictable, statically typed application logic from dynamic Python ecosystem code so neither side compromises the other.

## Execution Zones

`boelen-ir::splitter::split_module` classifies every function into one of three tiers:

- **`Tier1Native` (`@native`, default):** Static types, predictable memory layout, compiled to C11.
- **`Tier2Py` (`@py`, escape hatch):** Functions explicitly decorated with `@py` or referencing known dynamic PyPI packages (currently matched against a fixed `PY_PACKAGES` list in `boelen-ir/src/splitter.rs`).
- **`Tier3Rejected`:** Code calling disallowed dynamic builtins (`eval`, `exec`, `compile`) inside `@native`. `boelen-frontend::rules` also rejects these directly with diagnostic `E003`.

To reduce boundary crossings inside loops, `boelen-ir::loop_inversion::find_batchable_loops` detects top-level `for ... in range(...)` loops that call `@py` functions and reports `BatchPlan` candidates (analysis-only in v0.1).

## Why Shared Memory Instead of JSON?

Serializing large numerical buffers or DataFrames to JSON across process boundaries adds CPU and allocation overhead. Boelen's IPC design combines:

1. **OS Shared Memory (`boelen-platform::ShmRegion`):** Named memory mappings backed by `shm_open`/`mmap` on Unix and `CreateFileMappingW`/`MapViewOfFile` on Windows.
2. **64-Byte `BoelenMailDesc` (`boelen-rt::mailbox`):** Cache-line-aligned descriptor carrying state (`queued`, `crashed`, etc.), packed trace span, epoch ID, function flags, and input/output offsets.
3. **`BLNA` Frame Header (`boelen-pybridge::shm_ipc` ↔ `runtime/py_worker/shm_codec.py`):** 16-byte header immediately after the 64-byte descriptor specifying format (`Raw`, `ArrowIpc`, or `DlPack`), `item_count`, and `payload_len`.

```mermaid
flowchart LR
    HOST["Boelen Host Process\n(boelen-pybridge::ShmIpcChannel)"]
    SHM["Shared Memory Region\n64B BoelenMailDesc | 16B BLNA Header | Payload"]
    PY["CPython Sidecar\n(runtime/py_worker/shm_codec.py)"]

    HOST -- "write_frame()" --> SHM
    SHM -- "decode_frame()" --> PY
    PY -- "encode_frame()" --> SHM
    SHM -- "read_frame()" --> HOST
```

## Fault Isolation

The design isolates CPython crashes from the native host using:

- **`CircuitBreaker` (`boelen-pybridge::breaker`):** Opens after consecutive crashes hit a threshold (default `3`).
- **`WarmSparePool` (`boelen-pybridge::pool`):** Tracks pre-allocated worker slot handles for fast replacement promotion.
- **`WorkerSupervisorPool` (`boelen-pybridge::supervisor`):** Reaps crashed workers, marks the mailbox slot `MAIL_STATE_CRASHED` (`0xDEAD`), trips the breaker, and promotes a spare slot.

> [!NOTE]
> **Current v0.1 status:** The SHM frame codec (`shm_ipc.rs` / `shm_codec.py`), `CircuitBreaker`, and `WorkerSupervisorPool` state machine are implemented and tested. However, `ManagedWorker::spawn_python_sleep` currently spawns a sleep placeholder, `runtime/py_worker/worker.py` is a single-shot echo stub, and `boelen-codegen-c` skips emitting `@py` dispatch calls.

## ASGI / WSGI Bridge (Separate Path)

For existing FastAPI, Flask, or Django applications, `boelen-http::AsgiBridge` communicates with `runtime/py_worker/asgi_host.py` over NDJSON on stdin/stdout. That path is currently implemented as a standalone primitive and is not yet wired into `boelen dev`.

## Related Documentation

- [`boelen-ir` Crate Reference](../reference/crates/boelen-ir.md)
- [`boelen-pybridge` Crate Reference](../reference/crates/boelen-pybridge.md)
- [`boelen-platform` Crate Reference](../reference/crates/boelen-platform.md)
