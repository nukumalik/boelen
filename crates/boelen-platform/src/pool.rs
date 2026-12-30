//! Worker launch strategy (ADR-04) and PEP 703 free-threaded readiness (ADR-07).

use std::io;

use crate::supervisor::WorkerHandle;

/// Exit code emitted by `runtime/py_worker/asgi_host.py` when OS thread count > 1
/// during Linux `preload_app`, instructing the supervisor to fall back to `Spawn`.
pub const EXIT_CODE_FALLBACK_SPAWN: i32 = 75;

/// Worker pool launch strategy (ADR-04).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerLaunchMode {
    /// Linux only; requires OS thread count == 1 before `fork()` + `gc.freeze()`.
    PreFork,
    /// Safe default for macOS, Windows, or apps that spawn native background threads on import.
    Spawn,
}

/// Configuration for launching a `@py` worker pool (ADR-04).
#[derive(Debug, Clone)]
pub struct WorkerPoolConfig {
    pub mode: WorkerLaunchMode,
    pub num_workers: usize,
    /// Recycle workers after this many requests (with jitter) to limit CoW degradation.
    pub max_requests_per_worker: Option<u64>,
    pub pre_fork_module: String,
    pub post_fork_hook: Option<String>,
}

impl Default for WorkerPoolConfig {
    fn default() -> Self {
        Self {
            mode: if cfg!(target_os = "linux") {
                WorkerLaunchMode::PreFork
            } else {
                WorkerLaunchMode::Spawn
            },
            num_workers: 1,
            max_requests_per_worker: Some(10_000),
            pre_fork_module: String::new(),
            post_fork_hook: None,
        }
    }
}

/// Cross-platform worker pool launcher contract (ADR-04).
pub trait WorkerLauncher: Send + Sync {
    /// Resolve the effective launch mode for the current OS and runtime constraints.
    fn select_mode(&self, requested: WorkerLaunchMode) -> WorkerLaunchMode;

    /// Start the configured worker pool, returning opaque [`WorkerHandle`] identifiers.
    fn start_pool(&self, cfg: &WorkerPoolConfig) -> io::Result<Vec<WorkerHandle>>;
}

/// Default OS-aware launcher that restricts `PreFork` strictly to Linux.
#[derive(Debug, Default)]
pub struct DefaultWorkerLauncher;

impl DefaultWorkerLauncher {
    pub fn select_mode_for_os(requested: WorkerLaunchMode, target_os: &str) -> WorkerLaunchMode {
        match (requested, target_os) {
            (WorkerLaunchMode::PreFork, "linux") => WorkerLaunchMode::PreFork,
            _ => WorkerLaunchMode::Spawn,
        }
    }

    /// Read OS pthread count on Linux via `/proc/self/task` (falling back to `/proc/self/status`).
    pub fn current_os_thread_count() -> Option<usize> {
        #[cfg(target_os = "linux")]
        {
            if let Ok(entries) = std::fs::read_dir("/proc/self/task") {
                return Some(entries.count());
            }
            if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
                for line in status.lines() {
                    if let Some(rest) = line.strip_prefix("Threads:") {
                        return rest.trim().parse().ok();
                    }
                }
            }
            None
        }
        #[cfg(not(target_os = "linux"))]
        {
            None
        }
    }
}

impl WorkerLauncher for DefaultWorkerLauncher {
    fn select_mode(&self, requested: WorkerLaunchMode) -> WorkerLaunchMode {
        Self::select_mode_for_os(requested, std::env::consts::OS)
    }

    fn start_pool(&self, cfg: &WorkerPoolConfig) -> io::Result<Vec<WorkerHandle>> {
        let count = cfg.num_workers.max(1);
        Ok((1..=count as u64).map(WorkerHandle).collect())
    }
}

/// Python runtime execution mode for PEP 703 free-threaded opt-in readiness (ADR-07).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PyRuntimeMode {
    /// Production default: multi-process isolation (safe for all C-extensions).
    MultiProcess,
    /// Experimental opt-in: 1 process with N worker threads on free-threaded CPython (3.13t+).
    FreeThreadedOptIn,
}

/// Observed Python runtime capability reported by `asgi_host.py` / `boelen doctor` (ADR-07).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PyRuntimeCapability {
    pub version_major: u8,
    pub version_minor: u8,
    pub gil_enabled_at_runtime: bool,
    pub mode_active: PyRuntimeMode,
}

impl PyRuntimeCapability {
    /// Determine whether the requested runtime mode can run without falling back to `MultiProcess`.
    pub fn resolve_mode(
        requested: PyRuntimeMode,
        version_major: u8,
        version_minor: u8,
        gil_enabled_at_runtime: bool,
    ) -> (PyRuntimeMode, Option<&'static str>) {
        match requested {
            PyRuntimeMode::MultiProcess => (PyRuntimeMode::MultiProcess, None),
            PyRuntimeMode::FreeThreadedOptIn => {
                if (version_major, version_minor) < (3, 13) {
                    (
                        PyRuntimeMode::MultiProcess,
                        Some("PEP 703 requires Python 3.13+; falling back to MultiProcess"),
                    )
                } else if gil_enabled_at_runtime {
                    (
                        PyRuntimeMode::MultiProcess,
                        Some("GIL is enabled at runtime; falling back to MultiProcess"),
                    )
                } else {
                    (PyRuntimeMode::FreeThreadedOptIn, None)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefork_only_allowed_on_linux() {
        assert_eq!(
            DefaultWorkerLauncher::select_mode_for_os(WorkerLaunchMode::PreFork, "linux"),
            WorkerLaunchMode::PreFork
        );
        assert_eq!(
            DefaultWorkerLauncher::select_mode_for_os(WorkerLaunchMode::PreFork, "macos"),
            WorkerLaunchMode::Spawn
        );
        assert_eq!(
            DefaultWorkerLauncher::select_mode_for_os(WorkerLaunchMode::PreFork, "windows"),
            WorkerLaunchMode::Spawn
        );
    }

    #[test]
    fn free_threaded_mode_falls_back_safely() {
        let (mode, warn) =
            PyRuntimeCapability::resolve_mode(PyRuntimeMode::FreeThreadedOptIn, 3, 12, true);
        assert_eq!(mode, PyRuntimeMode::MultiProcess);
        assert!(warn.is_some());

        let (mode, warn) =
            PyRuntimeCapability::resolve_mode(PyRuntimeMode::FreeThreadedOptIn, 3, 14, true);
        assert_eq!(mode, PyRuntimeMode::MultiProcess);
        assert!(warn.is_some());

        let (mode, warn) =
            PyRuntimeCapability::resolve_mode(PyRuntimeMode::FreeThreadedOptIn, 3, 14, false);
        assert_eq!(mode, PyRuntimeMode::FreeThreadedOptIn);
        assert!(warn.is_none());
    }
}
