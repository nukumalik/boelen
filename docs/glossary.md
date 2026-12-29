# Glossary

Key terms used across Boelen documentation, crates, and design records.

- **`@native` zone**: Default execution tier for Boelen code. Functions are statically lowered through `boelen-types`, `boelen-ir`, and `boelen-codegen-c` to native C11 code.
- **`@py` zone**: Escape-hatch execution tier for code decorated with `@py` or using dynamic PyPI libraries. Designed to execute inside an isolated CPython sidecar subprocess.
- **Tier 1 / Tier 2 / Tier 3**: Conformance classification used by `boelen-ir::splitter`:
  - `Tier1Native`: Compiles natively in `@native`.
  - `Tier2Py`: Routed to the `@py` sidecar (explicit `@py` or known PyPI package import/call).
  - `Tier3Rejected`: Uses disallowed dynamic builtins (`eval`, `exec`, `compile`) inside `@native`.
- **Auto-Struct (Unified Shape Struct)**: Representation chosen by `boelen-types::dict_shape` when a `dict` literal has statically known string keys without dynamic mutation/aliasing, lowering it to a C struct instead of a `HashMap`.
- **`BoelenMailDesc`**: 64-byte `#[repr(C, align(64))]` descriptor (`boelen-rt::mailbox`) carrying mailbox state, trace span, epoch ID, function flags, and SHM input/output offsets/lengths.
- **`BoelenVal`**: 16-byte `#[repr(C)]` tagged value enum (`boelen-rt::value`) representing `None`, `Bool(bool)`, `Int(i64)`, `Float(f64)`, or `Handle(u64)`.
- **`.bsmap` (`boelen-bsmap/v1`)**: Compact line source map emitted alongside generated C11 files by `boelen-codegen-c::bsmap`, mapping generated C lines back to source `.py` lines.
- **`.bcrash`**: Crash snapshot file written under `.boelen/crashes/<id>.bcrash` by `boelen_rt::CrashSnapshot`, storing redacted key-value metadata for `boelen replay`.
- **Circuit Breaker**: Crash guard in `boelen-pybridge::breaker` (`Closed` / `Open`) that opens after consecutive worker crashes reach a threshold (default: `3`).
- **Colorless Async**: Runtime model where async/task execution is bound to an `EpochContext` and `EpochTaskGroup` (`boelen-rt::async_rt`) backed by Tokio cancellation.
- **Epoch Arena**: Per-epoch O(1) bump allocator (`boelen-rt::arena::EpochArena`) that resets in bulk when an epoch finishes or is cancelled; surviving values can be copied out via `promote()`.
- **Graph Splitter**: Compiler pass (`boelen-ir::splitter`) that classifies functions into `Tier1Native`, `Tier2Py`, or `Tier3Rejected`.
- **Hot-Swap Slot**: Lock-free route generation container (`boelen-http::hotswap::HotSwapSlot<T>`) backed by `ArcSwap`.
- **Loop Inversion**: Analysis pass (`boelen-ir::loop_inversion`) that identifies `for ... in range(...)` loops calling `@py` functions as candidates for batching (`BatchPlan`).
- **Native Substitution**: Built-in registry (`boelen-pkg::substitution`) mapping supported PyPI packages (`ujson`, `orjson`, `tomli`) to native Rust equivalents during `boelen add`.
- **Smart Type Lowering**: Mapping from `BoelenType` to native ABI `LoweredType` in `boelen-types::lowering`.
- **Split-Cell Build**: Build layout triggered by `build.split_cell = true` or heavy ML dependencies (`torch`, `tensorflow`, `pandas`, `scipy`, `transformers`) that writes the binary to `dist/core/` and non-native Python requirements to `dist/compute/requirements.txt`.
- **Type Lockfile (`.boelen/types.lock`)**: TOML file (`boelen-lock/v1`) storing compiler mode (`observe`/`enforce`), inferred or observed symbol types, and package capabilities.
- **Warm Spare Pool**: Queue of pre-allocated worker slot handles in `boelen-pybridge::pool` used to promote replacements after a worker crash.
