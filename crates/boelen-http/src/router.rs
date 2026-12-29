//! `http-surface` router registration (`@app.get`, `@app.post`) powered by `axum` (`F2-04`).

use std::collections::BTreeMap;

use axum::extract::State;
use axum::middleware;
use axum::routing::{get, post};
use axum::{Json, Router};
use boelen_manifest::Tier;
use boelen_rt::{EpochContext, ObservedCall, TypeProfiler};

use crate::json::{CheckoutRequest, CheckoutResponse, calc_total};
use crate::middleware::{MiddlewareConfig, RateLimiter, timeout_and_rate_limit};

/// Shared application state attached to `http-surface` handlers.
#[derive(Clone, Default)]
pub struct AppState {
    pub profiler: Option<TypeProfiler>,
}

async fn health() -> &'static str {
    "ok"
}

async fn checkout_handler(
    State(state): State<AppState>,
    Json(req): Json<CheckoutRequest>,
) -> Json<CheckoutResponse> {
    let ctx = EpochContext::new(1024);
    let total = calc_total(req.price, req.qty, req.discount_pct);
    if let Some(profiler) = &state.profiler {
        let mut args = BTreeMap::new();
        args.insert("price".to_string(), "float".to_string());
        args.insert("qty".to_string(), "int".to_string());
        args.insert("discount_pct".to_string(), "float".to_string());
        profiler.record(ObservedCall {
            symbol: "app.checkout.calc_total".to_string(),
            tier: Tier::Native,
            args,
            return_type: Some("float".to_string()),
            kind: None,
            fields: BTreeMap::new(),
        });

        let mut fields = BTreeMap::new();
        fields.insert("total".to_string(), "float".to_string());
        profiler.record(ObservedCall {
            symbol: "app.checkout.checkout_response".to_string(),
            tier: Tier::Native,
            args: BTreeMap::new(),
            return_type: None,
            kind: Some("auto_struct".to_string()),
            fields,
        });
    }
    ctx.task_group().cancel_and_reset().await;
    Json(CheckoutResponse { total })
}

/// Build the default spec §6 router (`/health`, `/checkout`) with middleware.
pub fn build_spec_checkout_router(state: AppState, mw: MiddlewareConfig) -> Router {
    let limiter = RateLimiter::new(mw.max_requests_per_sec);
    Router::new()
        .route("/health", get(health))
        .route("/checkout", post(checkout_handler))
        .with_state(state)
        .layer(middleware::from_fn_with_state(
            (mw.request_timeout, limiter),
            timeout_and_rate_limit,
        ))
}

/// Convenience helper for building a router with custom routes and default middleware.
pub fn build_router(state: AppState) -> Router {
    build_spec_checkout_router(state, MiddlewareConfig::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_manifest::LockMode;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn checkout_route() {
        let profiler = TypeProfiler::new("0.1.0");
        let app = build_router(AppState {
            profiler: Some(profiler.clone()),
        });

        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let mut stream = TcpStream::connect(addr).await.expect("connect");
        let body = r#"{"price":100.0,"qty":2,"discount_pct":10.0}"#;
        let req = format!(
            "POST /checkout HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(req.as_bytes()).await.expect("write");
        let mut resp = String::new();
        stream.read_to_string(&mut resp).await.expect("read");
        server.abort();

        assert!(resp.starts_with("HTTP/1.1 200"), "resp: {resp}");
        assert!(resp.contains("199.8"), "resp: {resp}");

        let snap = profiler.snapshot();
        assert_eq!(snap.meta.mode, LockMode::Observe);
        assert!(snap.types.contains_key("app.checkout.calc_total"));
        assert!(snap.types.contains_key("app.checkout.checkout_response"));
    }
}
