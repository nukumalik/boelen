use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use boelen_http::{AppState, build_router};
use boelen_rt::TypeProfiler;
use tokio::net::TcpListener;
use tokio::sync::watch;

/// Lightweight mtime-based file watcher (`std::fs`, zero external OS crate deps).
/// Ignores broken symlinks or unreadable entries rather than aborting the whole scan.
pub fn latest_mtime(dir: &Path) -> Option<SystemTime> {
    let mut latest: Option<SystemTime> = None;
    let entries = fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let t = if meta.is_dir() {
            latest_mtime(&path)
        } else {
            meta.modified().ok()
        };
        if let Some(ts) = t {
            latest = Some(latest.map_or(ts, |prev| prev.max(ts)));
        }
    }
    latest
}

/// Start the `boelen dev` v1 HTTP server with live Type Profiler flushing `.boelen/types.lock`.
pub async fn run_dev_server(
    project_dir: PathBuf,
    addr: SocketAddr,
    max_requests: Option<usize>,
) -> Result<()> {
    let profiler = TypeProfiler::new(env!("CARGO_PKG_VERSION"));
    let lock_path = project_dir.join(".boelen").join("types.lock");
    profiler
        .flush_to_file(&lock_path)
        .map_err(|e| anyhow::anyhow!(e))
        .context("write initial .boelen/types.lock")?;

    let app = build_router(AppState {
        profiler: Some(profiler.clone()),
    });

    let listener = TcpListener::bind(addr)
        .await
        .with_context(|| format!("bind dev server on {addr}"))?;
    let bound = listener.local_addr()?;
    println!("boelen dev v1 listening on http://{bound}");
    println!(
        "Type Profiler writing observe-mode lockfile to {}",
        lock_path.display()
    );

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

    // Background mtime watcher checking `app/` for incremental fast rebuilds.
    let watch_dir = project_dir.join("app");
    let watcher_proj = project_dir.clone();
    let mut watcher_rx = shutdown_rx.clone();
    let watcher = tokio::spawn(async move {
        let mut last = latest_mtime(&watch_dir);
        loop {
            tokio::select! {
                _ = watcher_rx.changed() => break,
                _ = tokio::time::sleep(Duration::from_millis(500)) => {
                    let current = latest_mtime(&watch_dir);
                    if current != last {
                        last = current;
                        println!("change detected in app/, running incremental fast C11 rebuild...");
                        if let Err(err) = crate::commands::build::compile_project(&watcher_proj, false) {
                            eprintln!("dev rebuild error: {err:#}");
                        }
                    }
                }
            }
        }
    });

    // Background Type Profiler flusher.
    let flusher_profiler = profiler.clone();
    let flusher_lock = lock_path.clone();
    let mut flusher_rx = shutdown_rx.clone();
    let flusher = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = flusher_rx.changed() => break,
                _ = tokio::time::sleep(Duration::from_millis(250)) => {
                    if let Err(err) = flusher_profiler.flush_to_file(&flusher_lock) {
                        eprintln!("type profiler flush error: {err}");
                    }
                }
            }
        }
    });

    if let Some(limit) = max_requests {
        // Bounded mode for automated smoke tests: wait until `limit` observations or shutdown.
        let deadline = tokio::time::sleep(Duration::from_secs(30));
        tokio::pin!(deadline);
        let serve = axum::serve(listener, app);
        tokio::select! {
            res = serve => { res?; }
            _ = &mut deadline => {}
            _ = async {
                while profiler.snapshot().types.len() < limit {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            } => {}
        }
    } else {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = shutdown_rx.changed().await;
            })
            .await?;
    }

    let _ = shutdown_tx.send(true);
    let _ = watcher.await;
    let _ = flusher.await;
    Ok(())
}

pub fn run(host: &str, port: u16) -> Result<()> {
    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let cwd = std::env::current_dir()?;
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(run_dev_server(cwd, addr, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latest_mtime_handles_valid_dir_and_missing_dir() {
        let tmp = tempfile::tempdir().expect("tempdir");
        assert!(latest_mtime(&tmp.path().join("missing")).is_none());
        let file = tmp.path().join("main.py");
        fs::write(&file, "x = 1\n").expect("write");
        assert!(latest_mtime(tmp.path()).is_some());
    }
}
