# `boelen-pybridge`

Sidecar process supervision primitives, circuit breaker, warm spare slot pool, Arrow/DLPack shared-memory framing, unified traceback stitching, and capability-to-sandbox policy adapter.

- **Crate path:** `crates/boelen-pybridge/`
- **Dependencies:** `boelen-manifest`, `boelen-platform`, `boelen-rt`, `thiserror`

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | Module declarations and public re-exports |
| `src/breaker.rs` | `BreakerState::{Closed, Open}`, `CircuitBreaker` (default threshold `3`) |
| `src/pool.rs` | `PoolWorker`, `WarmSparePool` (`VecDeque` of pre-allocated slot handles) |
| `src/supervisor.rs` | `ManagedWorker`, `WorkerSupervisorPool`, `CrashReport` |
| `src/shm_ipc.rs` | `ARROW_FRAME_MAGIC` (`b"BLNA"`), `HEADER_SIZE` (`80`), `ArrowShmFrame`, `ShmIpcChannel` |
| `src/error_map.rs` | `stitch_unified_traceback(...) -> UnifiedTraceback` |
| `src/sandbox_apply.rs` | `config_from_capability`, `enforce_capability` |

## Frame Wire Format (`src/shm_ipc.rs` ↔ `runtime/py_worker/shm_codec.py`)

| Offset | Size | Content |
| :--- | :--- | :--- |
| `0` | `64 B` | `BoelenMailDesc` descriptor header |
| `64` | `4 B` | Magic bytes `BLNA` |
| `68` | `1 B` | Format byte (`Raw`, `ArrowIpc`, or `DlPack`) |
| `69` | `3 B` | Zero padding |
| `72` | `4 B` | `item_count` (`u32`, little-endian) |
| `76` | `4 B` | `payload_len` (`u32`, little-endian) |
| `80` | `payload_len` | Payload bytes |

## Current Limitations

- `WarmSparePool` holds pre-allocated slot structs (`pid: None`) and does **not** pre-spawn OS processes.
- `ManagedWorker::spawn_python_sleep` spawns `python -c "import time; time.sleep(60)"` rather than `runtime/py_worker/worker.py`.
- `runtime/py_worker/worker.py` is currently a single-shot echo stub (`decode_frame` → `encode_frame` → exit) with no function dispatch loop.
- `enforce_capability` delegates to `current_platform().sandbox().check_action(...)` (in-process check only; no-op when `LockMode::Observe`).
