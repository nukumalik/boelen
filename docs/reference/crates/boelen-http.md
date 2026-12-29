# `boelen-http`

`axum`/`tokio` HTTP server surface, timeout and rate-limit middleware, `ArcSwap` hot-swap slot, spec-checkout JSON handler, and a JSON-lines stdio bridge for Python ASGI 3.0 / WSGI apps.

- **Crate path:** `crates/boelen-http/`
- **Dependencies:** `arc-swap`, `axum`, `boelen-manifest`, `boelen-rt`, `serde`, `serde_json`, `thiserror`, `tokio`, `boelen-pybridge` (declared, unused in `src/`)

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | Module declarations and public re-exports |
| `src/asgi.rs` | `AsgiBridge` spawning `runtime/py_worker/asgi_host.py` over JSON-lines stdio |
| `src/hotswap.rs` | `RouteGeneration<T>` and lock-free `HotSwapSlot<T>` (`ArcSwap`) |
| `src/json.rs` | `TAX_RATE`, `CheckoutRequest`, `CheckoutResponse`, `calc_total` |
| `src/middleware.rs` | `MiddlewareConfig`, atomic fixed-window `RateLimiter`, `timeout_and_rate_limit` |
| `src/router.rs` | `AppState`, `build_spec_checkout_router`, `build_router` (`/health`, `/checkout`) |
| `src/server.rs` | `serve(addr, router)` binding `TcpListener` and running `axum::serve` |

## Key Public API

- `AsgiBridge::{spawn(python_bin, script_path, mode, app_target), handle(req)}`
- `HotSwapSlot::{new(initial), load(), swap(new_handler) -> u64}`
- `RateLimiter::{new(limit_per_sec), allow() -> bool}`
- `build_spec_checkout_router(state, mw) -> Router`
- `build_router(state) -> Router`
- `serve(addr: SocketAddr, router: Router) -> std::io::Result<()>`

## Current Limitations

- `router.rs` only mounts `/health` and `/checkout` with hardcoded `calc_total` logic and hardcoded `TypeProfiler` symbols; custom or compiled route registration is not implemented yet.
- `HotSwapSlot` and `AsgiBridge` are standalone library primitives not yet wired into `router.rs` or `server.rs`.
- `AsgiBridge::handle` performs blocking synchronous `std::io` against a single Python child process.
- `RateLimiter::allow` has a minor rollover race between `window_sec` CAS and `count.store(1)` across second boundaries.
