//! macOS Seatbelt sandbox profile generator (`F4-04`).

use crate::sandbox::SandboxConfig;

pub fn describe_profile(config: &SandboxConfig) -> String {
    format!(
        "macos:seatbelt(net={},fs_write={},exec={},mem_mb={:?})",
        config.allow_net, config.fs_write, config.allow_exec, config.max_mem_mb
    )
}
