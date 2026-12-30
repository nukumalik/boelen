//! Boelen `http-surface` (`axum`/`hyper` + `tokio`), ASGI/WSGI bridge, and 3-Zone Hot-Swap (Phases 2 & 4).

pub mod asgi;
pub mod cache;
pub mod edge;
pub mod fastpath;
pub mod hotswap;
pub mod json;
pub mod middleware;
pub mod parity_edge;
pub mod parity_sampler;
pub mod router;
pub mod server;

pub use asgi::{AsgiBridge, AsgiError, BridgeMode, HttpRequestSpec, HttpResponseSpec};
pub use cache::{
    CacheMemoryConfig, CachedResponse, InvalidationBus, InvalidationError, InvalidationEvent,
    ShmInvalidationBus, SingleflightGuard, SurrogateCache, is_cacheable, parse_surrogate_keys,
    strip_surrogate_key_header,
};
pub use edge::{
    BoundedRateLimiter, DEFAULT_JWT_LEEWAY_SECS, DEFAULT_MAX_BODY_BYTES,
    DEFAULT_RATE_LIMIT_MAX_ENTRIES, EdgeGuardState, JwtEnforcementMode, JwtVerifierConfig,
    STRIPPED_CLIENT_HEADERS, collect_body_bounded, edge_guard_middleware, ip_to_v6_bytes,
    resolve_client_ip, strip_spoofed_headers, v6_bytes_to_ip,
};
pub use fastpath::{
    ConnectionBudgetConfig, FastPathError, FastPathRoute, FastPathSource, ParamBinding,
    is_valid_sql_identifier, resolve_bindings, validate_connection_budget,
    validate_fast_path_route,
};
pub use hotswap::{HotSwapSlot, RouteGeneration};
pub use json::{CheckoutRequest, CheckoutResponse, calc_total};
pub use middleware::{MiddlewareConfig, RateLimiter};
pub use parity_edge::{
    CorsConfig, EdgeMiddlewarePolicy, EdgeRequestContext, MiddlewareOwner, RouteMatcher,
    RouteTarget, UnifiedRouteTable, finalize_edge_response, generate_request_id,
    generate_traceparent, is_valid_traceparent, prepare_edge_context, strip_cors_headers,
};
pub use parity_sampler::{
    ParityMismatchRecord, ParitySampleItem, ParitySampler, ParitySamplerConfig, sha256_hex,
};
pub use router::{AppState, build_router, build_spec_checkout_router};
pub use server::serve;
