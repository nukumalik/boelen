//! OS sandbox capability & policy trait (`SandboxPolicy`).
//!
//! Phase 0 exposes capability reporting and policy structs.
//! Full enforcement (`seccomp`/Landlock, Seatbelt, Job Objects/Restricted Token) arrives in Phase 4.

/// Degree of kernel-level sandboxing supported by the current OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxCapability {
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

/// Cross-platform sandbox policy interface.
pub trait SandboxPolicy: Send + Sync {
    /// Describe the sandbox enforcement level available on this OS.
    fn capability(&self) -> SandboxCapability;

    /// Apply `config` to the current or target execution context (stub in Phase 0).
    fn validate(&self, config: &SandboxConfig) -> Result<(), String> {
        let _ = config;
        Ok(())
    }
}

/// Minimal Phase 0 sandbox policy stub.
#[derive(Debug, Clone, Copy)]
pub struct StubSandboxPolicy {
    pub capability: SandboxCapability,
}

impl SandboxPolicy for StubSandboxPolicy {
    fn capability(&self) -> SandboxCapability {
        self.capability
    }
}
