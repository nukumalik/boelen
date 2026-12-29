use std::fs;
use std::process::Command;

use boelen_manifest::{CapabilityEntry, LockMode};
use boelen_platform::sandbox::SandboxAction;
use boelen_pybridge::enforce_capability;

fn boelen_bin() -> &'static str {
    env!("CARGO_BIN_EXE_boelen")
}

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
            &SandboxAction::FsRead("/etc/shadow".to_string())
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

#[test]
fn build_fails_closed_when_enforce_mode_without_kernel_sandbox() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::create_dir_all(tmp.path().join("app")).expect("mkdir app");
    fs::create_dir_all(tmp.path().join(".boelen")).expect("mkdir .boelen");
    fs::write(
        tmp.path().join("boelen.toml"),
        "[project]\nname = \"demo\"\nversion = \"0.1.0\"\nentry = \"app/main.py\"\n",
    )
    .expect("write boelen.toml");
    fs::write(tmp.path().join("app/main.py"), "print(1)\n").expect("write main.py");
    fs::write(
        tmp.path().join(".boelen/types.lock"),
        "[meta]\nschema = \"boelen-lock/v1\"\ncompiler = \"0.1.0\"\nmode = \"enforce\"\n",
    )
    .expect("write types.lock");

    let out = Command::new(boelen_bin())
        .args(["build"])
        .current_dir(tmp.path())
        .output()
        .expect("run boelen build");
    assert!(!out.status.success(), "expected fail-closed failure");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("--allow-unsandboxed-py"),
        "expected opt-out flag hint, got: {stderr}"
    );
}

#[test]
fn build_and_replay_reject_path_traversal() {
    let tmp = tempfile::tempdir().expect("tempdir");
    fs::write(
        tmp.path().join("boelen.toml"),
        "[project]\nname = \"demo\"\nversion = \"0.1.0\"\nentry = \"../escape.py\"\n",
    )
    .expect("write boelen.toml");
    let out = Command::new(boelen_bin())
        .args(["build"])
        .current_dir(tmp.path())
        .output()
        .expect("run boelen build");
    assert!(!out.status.success());

    let replay_out = Command::new(boelen_bin())
        .args(["replay", "../escape"])
        .current_dir(tmp.path())
        .output()
        .expect("run boelen replay");
    assert!(!replay_out.status.success());
}
