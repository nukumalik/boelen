//! OS sandbox capability & policy enforcement (`F4-04`).

pub mod linux;
pub mod macos;
pub mod windows;

/// Degree of kernel-level sandboxing supported by the current OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxCapability {
    /// No kernel-level sandbox enforcement is currently active.
    None,
    /// Full syscall + filesystem + resource enforcement (Linux `seccomp` + Landlock).
    Full,
    /// Profile-based restriction with some gaps (macOS Seatbelt).
    Restricted,
    /// Process limits and restricted token fallback (Windows Job Objects).
    Partial,
}

impl SandboxCapability {
    /// Short human-readable label for `boelen doctor`.
    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None (unimplemented)",
            Self::Full => "Full (seccomp/Landlock)",
            Self::Restricted => "Restricted (Seatbelt)",
            Self::Partial => "Partial (Job Objects/Restricted Token)",
        }
    }
}

/// Declarative capability contract applied to a `@py` worker or package.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SandboxConfig {
    pub allow_net: bool,
    pub fs_read: Vec<String>,
    pub fs_write: bool,
    pub allow_exec: bool,
    pub max_mem_mb: Option<u64>,
    pub timeout_ms: Option<u64>,
}

/// Action attempted by a sandboxed worker for policy enforcement checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxAction {
    Eval,
    NetworkConnect(String),
    FsRead(String),
    FsWrite(String),
    Exec(String),
}

/// Cross-platform sandbox policy interface.
pub trait SandboxPolicy: Send + Sync {
    /// Describe the sandbox enforcement level available on this OS.
    fn capability(&self) -> SandboxCapability;

    /// Validate `config` before enforcement.
    fn validate(&self, config: &SandboxConfig) -> Result<(), String> {
        let _ = config;
        Ok(())
    }

    /// Enforce `action` against `config` under `enforce` mode.
    fn check_action(&self, config: &SandboxConfig, action: &SandboxAction) -> Result<(), String> {
        match action {
            SandboxAction::Eval if !config.allow_exec => {
                Err("sandbox[enforce]: dynamic eval() blocked".to_string())
            }
            SandboxAction::NetworkConnect(host) if !config.allow_net => Err(format!(
                "sandbox[enforce]: outbound network to `{host}` blocked"
            )),
            SandboxAction::FsRead(path)
                if !config.fs_read.is_empty()
                    && !config
                        .fs_read
                        .iter()
                        .any(|allowed| allowed == "*" || path.starts_with(allowed)) =>
            {
                Err(format!(
                    "sandbox[enforce]: filesystem read from `{path}` blocked"
                ))
            }
            SandboxAction::FsWrite(path) if !config.fs_write => Err(format!(
                "sandbox[enforce]: filesystem write to `{path}` blocked"
            )),
            SandboxAction::Exec(cmd) if !config.allow_exec => {
                Err(format!("sandbox[enforce]: subprocess exec `{cmd}` blocked"))
            }
            _ => Ok(()),
        }
    }
}

/// Default policy stub wrapping a platform [`SandboxCapability`].
#[derive(Debug, Clone, Copy)]
pub struct StubSandboxPolicy {
    pub capability: SandboxCapability,
}

impl SandboxPolicy for StubSandboxPolicy {
    fn capability(&self) -> SandboxCapability {
        self.capability
    }
}
