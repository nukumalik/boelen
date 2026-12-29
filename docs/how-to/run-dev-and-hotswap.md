# How to Run the Dev Server and Inspect Type Profiling

Use `boelen dev` to run the local HTTP development server, collect runtime type observations into `.boelen/types.lock`, and trigger rebuilds when files under `app/` change.

## Prerequisites

- A Boelen project directory containing `boelen.toml` and an `app/` directory.
- A free TCP port (default: `8000`).

## Start the Dev Server

From your project directory:

```bash
boelen dev --host 127.0.0.1 --port 8000
```

Both flags are optional and default to `--host 127.0.0.1` and `--port 8000`.

While running, `boelen dev`:

1. Initializes an in-memory `TypeProfiler` and writes `.boelen/types.lock` in `observe` mode.
2. Starts the `axum` HTTP server using `boelen_http::build_router`, exposing:
   - `GET /health`
   - `POST /checkout` (built-in spec checkout handler that records observed call metadata into `TypeProfiler`)
3. Flushes `.boelen/types.lock` every `250 ms`.
4. Polls file modification times under `app/` every `500 ms` and triggers `compile_project(proj, false)` whenever a change is detected.

> [!NOTE]
> **Current v0.1 scope:** The `app/` watcher rebuilds the binary artifact on disk, but does **not** yet hot-reload the running `axum` server or invoke `boelen-jit`. Lock-free route swapping (`HotSwapSlot<T>` backed by `ArcSwap`) exists in `boelen-http` as a library primitive and is tested in `crates/boelen-cli/tests/hotswap_zero_drop.rs`, but is not yet wired into `boelen dev`.

## Verify the Server and Type Lockfile

Send a request to `/checkout` and inspect `.boelen/types.lock`:

```bash
curl -s http://127.0.0.1:8000/health
curl -s -X POST http://127.0.0.1:8000/checkout \
  -H "Content-Type: application/json" \
  -d '{"price": 100.0, "qty": 2, "discount_pct": 10.0}'
cat .boelen/types.lock
```

Within ~250 ms of the request, `.boelen/types.lock` should contain `[meta]` with `schema = "boelen-lock/v1"` and `mode = "observe"`, plus entries under `[types.*]` recorded by the checkout handler.

## Inspect the Migration Heat Map

To print the Tier 2 `@py` crossing report:

```bash
boelen doctor --perf
```

> [!WARNING]
> In v0.1, `boelen doctor --perf` prints a **hardcoded sample entry** (`app.ml.analyze_trend`, `14 ms`, `1 crossings`) rather than live profiler telemetry.

## Related Documentation

- [CLI Reference](../reference/cli.md)
- [Manifest & Lockfile Reference](../reference/manifest.md)
- [`boelen-http` Crate Reference](../reference/crates/boelen-http.md)
- [`boelen-jit` Crate Reference](../reference/crates/boelen-jit.md)
