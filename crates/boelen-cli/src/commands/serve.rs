//! `boelen serve` — Day-1 zero-code-change edge server backed by `boelen-http` & `UnifiedRouteTable`.

use std::net::SocketAddr;

use anyhow::{Context, Result};
use boelen_http::{AppState, MiddlewareOwner, UnifiedRouteTable, build_router, serve};

pub fn run(host: &str, port: u16, cors_origin: Vec<String>) -> Result<()> {
    let mut table = UnifiedRouteTable::default();
    if !cors_origin.is_empty() {
        table.cors.allowed_origins = cors_origin;
    }

    let addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .with_context(|| format!("invalid bind address `{host}:{port}`"))?;

    println!("Boelen Serve v{}", env!("CARGO_PKG_VERSION"));
    println!("  Listening   : http://{addr}");
    println!(
        "  Middleware  : cors={:?} request_id={:?} trace_context={:?} jwt_auth={:?}",
        table.middleware.cors,
        table.middleware.request_id,
        table.middleware.trace_context,
        table.middleware.jwt_auth
    );
    if table.middleware.cors == MiddlewareOwner::Edge {
        println!("  CORS parity : active (Access-Control-* from @py responses stripped by edge)");
    }

    let router = build_router(AppState::default());
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("failed to start tokio runtime")?;
    rt.block_on(serve(addr, router))
        .with_context(|| format!("edge server failed on {addr}"))
}
