use std::collections::BTreeMap;
use std::fs;
use std::process::Command;

use boelen_rt::CrashSnapshot;

#[test]
fn epoch_replay() {
    let tmp = std::env::temp_dir().join(format!("boelen_cli_replay_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let crashes_dir = tmp.join(".boelen").join("crashes");

    let mut raw = BTreeMap::new();
    raw.insert("order_id".to_string(), "ORD-42".to_string());
    raw.insert("secret_token".to_string(), "do-not-leak".to_string());
    let snap = CrashSnapshot::new_redacted("c42", 77, "RuntimeError: boom", raw);
    snap.save(&crashes_dir).expect("save .bcrash");

    let out = Command::new(env!("CARGO_BIN_EXE_boelen"))
        .current_dir(&tmp)
        .args(["replay", "c42"])
        .output()
        .expect("run boelen replay");
    assert!(out.status.success());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("ORD-42"));
    assert!(stdout.contains("[REDACTED]"));
    assert!(!stdout.contains("do-not-leak"));

    let _ = fs::remove_dir_all(&tmp);
}
