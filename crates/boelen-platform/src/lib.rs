//! Cross-platform OS abstraction layer (`OsPlatform`) for Boelen.
//!
//! All direct POSIX/Windows syscalls live exclusively in this crate.

pub mod pool;
pub mod sandbox;
pub mod shm;
pub mod supervisor;
pub mod wake;

#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod windows;

pub use pool::{
    DefaultWorkerLauncher, EXIT_CODE_FALLBACK_SPAWN, PyRuntimeCapability, PyRuntimeMode,
    WorkerLaunchMode, WorkerLauncher, WorkerPoolConfig,
};
pub use sandbox::{SandboxCapability, SandboxConfig, SandboxPolicy};
pub use shm::{ShmError, ShmRegion};
pub use supervisor::{SupervisorError, WorkerHandle, WorkerStatus, WorkerSupervisor};
pub use wake::{
    CachePadded, MailboxWakeHeader, PlatformNotifier, WakeNotifier, WorkerState,
    create_platform_notifier,
};

use thiserror::Error;

/// Unified error type returned by [`OsPlatform`] operations.
#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("shared memory error: {0}")]
    Shm(#[from] ShmError),
    #[error("worker supervisor error: {0}")]
    Supervisor(#[from] SupervisorError),
    #[error("sandbox policy error: {0}")]
    Sandbox(String),
}

/// Primary cross-platform abstraction implemented for Linux, macOS, and Windows.
pub trait OsPlatform: Send + Sync {
    /// Human-readable OS identifier (e.g. `"linux"`, `"macos"`, `"windows"`).
    fn os_name(&self) -> &'static str;

    /// Allocate a named shared-memory region of `size` bytes.
    fn create_shm(&self, name: &str, size: usize) -> Result<ShmRegion, PlatformError>;

    /// Open an existing named shared-memory region.
    fn open_shm(&self, name: &str, size: usize) -> Result<ShmRegion, PlatformError>;

    /// Report the sandbox enforcement capability supported on this OS.
    fn sandbox_capability(&self) -> SandboxCapability;

    /// Access the platform's [`WorkerSupervisor`] implementation (stub in Phase 0).
    fn supervisor(&self) -> &dyn WorkerSupervisor;

    /// Access the platform's [`SandboxPolicy`] implementation (stub in Phase 0).
    fn sandbox(&self) -> &dyn SandboxPolicy;
}

/// Return the default [`OsPlatform`] implementation for the current target OS.
pub fn current_platform() -> &'static dyn OsPlatform {
    #[cfg(unix)]
    {
        &unix::UnixPlatform
    }
    #[cfg(windows)]
    {
        &windows::WindowsPlatform
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_reports_os_and_sandbox_capability() {
        let plat = current_platform();
        assert!(!plat.os_name().is_empty());
        let cap = plat.sandbox_capability();
        let _ = format!("{cap:?}");
    }

    #[test]
    fn shm_roundtrip_write_read_and_open() {
        let plat = current_platform();
        let name = format!("boelen_test_shm_{}", std::process::id());
        let mut writer = plat.create_shm(&name, 4096).expect("create_shm");
        let payload = b"hello boelen zero-copy shm";
        writer.write_at(0, payload).expect("write_at");

        let reader = plat.open_shm(&name, 4096).expect("open_shm");
        let mut buf = vec![0u8; payload.len()];
        reader.read_at(0, &mut buf).expect("read_at");
        assert_eq!(&buf, payload);
        assert_eq!(writer.len(), 4096);
        assert_eq!(reader.len(), 4096);
    }

    #[test]
    fn shm_rejects_out_of_bounds_access() {
        let plat = current_platform();
        let name = format!("boelen_test_oob_{}", std::process::id());
        let mut region = plat.create_shm(&name, 16).expect("create_shm");
        let err = region.write_at(10, &[0u8; 8]).unwrap_err();
        assert!(matches!(err, ShmError::OutOfBounds { .. }));
        let mut buf = [0u8; 8];
        let err = region.read_at(12, &mut buf).unwrap_err();
        assert!(matches!(err, ShmError::OutOfBounds { .. }));
    }
}
