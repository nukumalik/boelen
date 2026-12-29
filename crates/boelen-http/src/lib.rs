//! Boelen `http-surface` (`axum`/`hyper` + `tokio`) and ASGI/WSGI bridge (Phase 2).

pub mod asgi;
pub mod json;
pub mod middleware;
pub mod router;
pub mod server;

pub use asgi::{AsgiBridge, AsgiError, BridgeMode, HttpRequestSpec, HttpResponseSpec};
pub use json::{CheckoutRequest, CheckoutResponse, calc_total};
pub use middleware::{MiddlewareConfig, RateLimiter};
pub use router::{AppState, build_router, build_spec_checkout_router};
pub use server::serve;
