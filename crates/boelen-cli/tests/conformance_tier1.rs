use std::fs;
use std::path::PathBuf;
use std::process::Command;

use boelen_codegen_c::{compile_c_to_binary, detect_compiler, emit_c};
use boelen_frontend::{check_rules, parse_module};
use boelen_ir::lower_module;
use boelen_types::infer_module;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn find_python() -> &'static str {
    for bin in ["python3", "python"] {
        if let Ok(s) = Command::new(bin)
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            && s.success()
        {
            return bin;
        }
    }
    panic!("python not found on PATH");
}

#[test]
fn conformance_tier1_matches_cpython() {
    let root = repo_root();
    let fixtures_dir = root.join("tests").join("conformance").join("tier1");
    let include_dir = root.join("runtime");
    let compiler = detect_compiler().expect("C11 compiler available");
    let python = find_python();

    let tmp = std::env::temp_dir().join(format!("boelen_conf_tier1_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).expect("create temp dir");

    let mut entries: Vec<PathBuf> = fs::read_dir(&fixtures_dir)
        .expect("read fixtures dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("py"))
        .collect();
    entries.sort();
    assert!(!entries.is_empty(), "no tier1 fixtures found");

    for py_path in entries {
        let stem = py_path.file_stem().unwrap().to_str().unwrap();
        let src = fs::read_to_string(&py_path).expect("read fixture");
        let ast = parse_module(&src, py_path.to_str().unwrap()).expect("parse fixture");
        let diags = check_rules(&ast);
        assert!(diags.is_empty(), "{stem} rule errors: {diags:?}");

        let typed = infer_module(&ast);
        let ir = lower_module(&ast, &typed);
        let emitted = emit_c(&ir);

        let c_file = tmp.join(format!("{stem}.c"));
        let bin_name = if cfg!(windows) {
            format!("{stem}.exe")
        } else {
            stem.to_string()
        };
        let bin_file = tmp.join(bin_name);
        fs::write(&c_file, &emitted.c_source).expect("write C file");
        compile_c_to_binary(&compiler, &c_file, &include_dir, &bin_file, false)
            .unwrap_or_else(|e| panic!("compile {stem} failed: {e}\nC:\n{}", emitted.c_source));

        let boelen_out = Command::new(&bin_file).output().expect("run compiled bin");
        assert!(boelen_out.status.success(), "{stem} exited non-zero");

        let py_out = Command::new(python)
            .arg(&py_path)
            .output()
            .expect("run cpython");
        assert!(py_out.status.success(), "{stem} cpython exited non-zero");

        let got = String::from_utf8_lossy(&boelen_out.stdout).replace("\r\n", "\n");
        let expected = String::from_utf8_lossy(&py_out.stdout).replace("\r\n", "\n");
        assert_eq!(got, expected, "output mismatch for fixture `{stem}`");
    }

    // Verify Unified Shape Struct and UPPERCASE const checks also pass directly.
    let shape_src = r#"
def make_user(is_admin: bool):
    user = {"name": "ali", "age": 20}
    if is_admin:
        user["role"] = "admin"
    return user
"#;
    let shape_ast = parse_module(shape_src, "shape.py").expect("parse shape");
    let shape_typed = infer_module(&shape_ast);
    assert!(matches!(
        shape_typed.functions["make_user"].dict_shapes["user"],
        boelen_types::DictShape::AutoStruct { .. }
    ));

    let const_src = "TAX = 0.11\nTAX = 0.2\n";
    let const_ast = parse_module(const_src, "const.py").expect("parse const");
    assert_eq!(check_rules(&const_ast).len(), 1);

    let _ = fs::remove_dir_all(&tmp);
}
