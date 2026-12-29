use boelen_manifest::{CapabilityEntry, LockMode};
use boelen_platform::sandbox::SandboxAction;
use boelen_pybridge::enforce_capability;

#[test]
fn security_enforce_blocks_illegal_actions() {
    let cap = CapabilityEntry {
        net: false,
        fs_read: vec!["./data".to_string()],
        fs_write: false,
        env: vec![],
        exec: false,
        max_mem_mb: 256,
        timeout_ms: 5000,
        stub_sha256: "e3b0c44298fc1c14".to_string(),
    };

    assert!(enforce_capability(LockMode::Enforce, &cap, &SandboxAction::Eval).is_err());
    assert!(
        enforce_capability(
            LockMode::Enforce,
            &cap,
            &SandboxAction::NetworkConnect("evil.example:443".to_string())
        )
        .is_err()
    );
    assert!(
        enforce_capability(
            LockMode::Enforce,
            &cap,
            &SandboxAction::FsWrite("/etc/passwd".to_string())
        )
        .is_err()
    );
    assert!(enforce_capability(LockMode::Observe, &cap, &SandboxAction::Eval).is_ok());
}
