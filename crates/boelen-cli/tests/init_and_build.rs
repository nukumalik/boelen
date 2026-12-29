use std::process::Command;

#[test]
fn init_and_build() {
    let tmp = std::env::temp_dir().join(format!("boelen_e2e_init_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("create temp dir");

    let boelen_bin = env!("CARGO_BIN_EXE_boelen");

    let init_out = Command::new(boelen_bin)
        .current_dir(&tmp)
        .args(["init", "hello"])
        .output()
        .expect("run boelen init");
    assert!(
        init_out.status.success(),
        "boelen init failed: {}",
        String::from_utf8_lossy(&init_out.stderr)
    );

    let proj_dir = tmp.join("hello");
    let build_out = Command::new(boelen_bin)
        .current_dir(&proj_dir)
        .args(["build", "--release"])
        .output()
        .expect("run boelen build --release");
    assert!(
        build_out.status.success(),
        "boelen build failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&build_out.stdout),
        String::from_utf8_lossy(&build_out.stderr)
    );

    let exe_name = if cfg!(windows) { "hello.exe" } else { "hello" };
    let exe_path = proj_dir.join("dist").join(exe_name);
    assert!(
        exe_path.exists(),
        "expected binary at {}",
        exe_path.display()
    );

    let run_out = Command::new(&exe_path).output().expect("run built binary");
    assert!(run_out.status.success());
    let stdout = String::from_utf8_lossy(&run_out.stdout);
    assert!(
        stdout.contains("Total: 199.8"),
        "unexpected output: {stdout}"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
