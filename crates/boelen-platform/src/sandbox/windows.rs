//! Windows Job Objects + Restricted Token sandbox profile descriptor (`F4-04`).

use crate::sandbox::SandboxConfig;

pub fn describe_profile(config: &SandboxConfig) -> String {
    format!(
        "windows:job-object+restricted-token(net={},fs_write={},exec={},mem_mb={:?})",
        config.allow_net, config.fs_write, config.allow_exec, config.max_mem_mb
    )
}
