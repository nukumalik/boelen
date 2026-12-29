use std::fs;
use std::process::Command;

#[test]
fn split_cell_build() {
    let tmp = std::env::temp_dir().join(format!("boelen_split_cell_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("create temp");

    let boelen_bin = env!("CARGO_BIN_EXE_boelen");
    assert!(
        Command::new(boelen_bin)
            .current_dir(&tmp)
            .args(["init", "mlapp"])
            .status()
            .expect("init")
            .success()
    );

    let proj = tmp.join("mlapp");
    let manifest = proj.join("boelen.toml");
    let mut raw = fs::read_to_string(&manifest).expect("read manifest");
    raw.push_str("\n[dependencies]\npandas = \"^2.2\"\n");
    fs::write(&manifest, raw).expect("update manifest");

    let out = Command::new(boelen_bin)
        .current_dir(&proj)
        .args(["build", "--release"])
        .output()
        .expect("build");
    assert!(
        out.status.success(),
        "split build failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    let exe_name = if cfg!(windows) { "mlapp.exe" } else { "mlapp" };
    let core_bin = proj.join("dist").join("core").join(exe_name);
    let compute_reqs = proj.join("dist").join("compute").join("requirements.txt");
    assert!(core_bin.exists());
    assert!(compute_reqs.exists());
    let size_mb = fs::metadata(&core_bin).expect("meta").len() as f64 / (1024.0 * 1024.0);
    assert!(size_mb < 20.0, "core binary {size_mb:.2} MB >= 20 MB");

    let _ = fs::remove_dir_all(&tmp);
}
