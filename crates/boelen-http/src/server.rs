//! Tokio HTTP server runner for `http-surface` (`F2-04`).

use std::net::SocketAddr;

use axum::Router;
use tokio::net::TcpListener;

/// Bind `addr` and serve the given Axum router until shutdown.
pub async fn serve(addr: SocketAddr, router: Router) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    axum::serve(listener, router).await
}
