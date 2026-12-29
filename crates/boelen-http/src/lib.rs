//! Boelen `http-surface` (`axum`/`hyper` + `tokio`), ASGI/WSGI bridge, and 3-Zone Hot-Swap (Phases 2 & 4).

pub mod asgi;
pub mod hotswap;
pub mod json;
pub mod middleware;
pub mod router;
pub mod server;

pub use asgi::{AsgiBridge, AsgiError, BridgeMode, HttpRequestSpec, HttpResponseSpec};
pub use hotswap::{HotSwapSlot, RouteGeneration};
pub use json::{CheckoutRequest, CheckoutResponse, calc_total};
pub use middleware::{MiddlewareConfig, RateLimiter};
pub use router::{AppState, build_router, build_spec_checkout_router};
pub use server::serve;
