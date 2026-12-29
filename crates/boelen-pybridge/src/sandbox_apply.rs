//! Capability Lock enforcement applied to `@py` workers (`F4-04`).

use boelen_manifest::{CapabilityEntry, LockMode};
use boelen_platform::current_platform;
use boelen_platform::sandbox::{SandboxAction, SandboxConfig};

/// Convert a `.boelen/types.lock` [`CapabilityEntry`] into a runtime [`SandboxConfig`].
pub fn config_from_capability(entry: &CapabilityEntry) -> SandboxConfig {
    SandboxConfig {
        allow_net: entry.net,
        fs_read: entry.fs_read.clone(),
        fs_write: entry.fs_write,
        allow_exec: entry.exec,
        max_mem_mb: Some(entry.max_mem_mb),
        timeout_ms: Some(entry.timeout_ms),
    }
}

/// Enforce `action` according to `mode` and `entry`.
pub fn enforce_capability(
    mode: LockMode,
    entry: &CapabilityEntry,
    action: &SandboxAction,
) -> Result<(), String> {
    if mode == LockMode::Observe {
        return Ok(());
    }
    let cfg = config_from_capability(entry);
    current_platform().sandbox().check_action(&cfg, action)
}
