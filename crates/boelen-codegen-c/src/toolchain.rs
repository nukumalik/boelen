//! C11 compiler toolchain discovery & invocation (`F1-08`).
//!
//! Priority order: `zig cc` -> `clang` -> `gcc` -> `cl.exe`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CCompilerKind {
    ZigCc,
    Clang,
    Gcc,
    Msvc,
}

#[derive(Debug, Clone)]
pub struct CCompiler {
    pub kind: CCompilerKind,
    pub bin: PathBuf,
}

#[derive(Debug, Error)]
pub enum ToolchainError {
    #[error("no C11 compiler found on PATH (install zig, clang, gcc, or MSVC)")]
    NoCompilerFound,
    #[error("C11 compilation failed:\n{0}")]
    CompileFailed(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

fn find_on_path(name: &str, check_args: &[&str]) -> Option<PathBuf> {
    let status = Command::new(name)
        .args(check_args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok()?;
    if status.success() {
        Some(PathBuf::from(name))
    } else {
        None
    }
}

/// Detect the preferred C11 compiler on the host machine.
pub fn detect_compiler() -> Result<CCompiler, ToolchainError> {
    if let Some(bin) = find_on_path("zig", &["version"]) {
        return Ok(CCompiler {
            kind: CCompilerKind::ZigCc,
            bin,
        });
    }
    if let Some(bin) = find_on_path("clang", &["--version"]) {
        return Ok(CCompiler {
            kind: CCompilerKind::Clang,
            bin,
        });
    }
    if let Some(bin) = find_on_path("gcc", &["--version"]) {
        return Ok(CCompiler {
            kind: CCompilerKind::Gcc,
            bin,
        });
    }
    if let Some(bin) = find_on_path("cl", &["/?"]) {
        return Ok(CCompiler {
            kind: CCompilerKind::Msvc,
            bin,
        });
    }
    Err(ToolchainError::NoCompilerFound)
}

fn safe_compiler_path(path: &Path, is_msvc: bool) -> PathBuf {
    let s = path.to_string_lossy();
    if s.starts_with('-') || (is_msvc && s.starts_with('/')) {
        PathBuf::from(".").join(path)
    } else {
        path.to_path_buf()
    }
}

fn query_target_triple(bin: &Path) -> Option<String> {
    let output = Command::new(bin).arg("-dumpmachine").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let triple = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if triple.is_empty() {
        None
    } else {
        Some(triple)
    }
}

fn needs_libm(target_triple: Option<&str>, is_windows: bool) -> bool {
    match target_triple {
        Some(triple) => {
            let lower = triple.to_ascii_lowercase();
            !(lower.contains("windows-msvc") || lower.contains("-msvc"))
        }
        None => !is_windows,
    }
}

fn build_compile_args(
    kind: CCompilerKind,
    c_file: &Path,
    include_dir: &Path,
    output_bin: &Path,
    release: bool,
    link_libm: bool,
) -> Vec<OsString> {
    let mut args = Vec::new();
    match kind {
        CCompilerKind::ZigCc => {
            args.push(OsString::from("cc"));
            args.push(OsString::from("-std=c11"));
            args.push(OsString::from("-Wall"));
            args.push(OsString::from("-Wextra"));
            args.push(OsString::from("-DBOELEN_RT_STANDALONE"));
            args.push(OsString::from(if release { "-O3" } else { "-O0" }));
            args.push(OsString::from("-I"));
            args.push(include_dir.as_os_str().to_os_string());
            args.push(c_file.as_os_str().to_os_string());
            args.push(OsString::from("-o"));
            args.push(output_bin.as_os_str().to_os_string());
        }
        CCompilerKind::Clang | CCompilerKind::Gcc => {
            args.push(OsString::from("-std=c11"));
            args.push(OsString::from("-Wall"));
            args.push(OsString::from("-Wextra"));
            args.push(OsString::from("-DBOELEN_RT_STANDALONE"));
            args.push(OsString::from(if release { "-O3" } else { "-O0" }));
            args.push(OsString::from("-I"));
            args.push(include_dir.as_os_str().to_os_string());
            args.push(c_file.as_os_str().to_os_string());
            if link_libm {
                args.push(OsString::from("-lm"));
            }
            args.push(OsString::from("-o"));
            args.push(output_bin.as_os_str().to_os_string());
        }
        CCompilerKind::Msvc => {
            args.push(OsString::from("/std:c11"));
            args.push(OsString::from("/W4"));
            args.push(OsString::from("/DBOELEN_RT_STANDALONE"));
            args.push(OsString::from(if release { "/O2" } else { "/Od" }));
            args.push(OsString::from(format!("/I{}", include_dir.display())));
            args.push(c_file.as_os_str().to_os_string());
            args.push(OsString::from(format!("/Fe:{}", output_bin.display())));
        }
    }
    args
}

/// Return the platform shared-library extension (`dll`, `dylib`, or `so`).
pub fn shared_lib_extension() -> &'static str {
    if cfg!(target_os = "windows") {
        "dll"
    } else if cfg!(target_os = "macos") {
        "dylib"
    } else {
        "so"
    }
}

fn build_shared_lib_args(
    kind: CCompilerKind,
    c_file: &Path,
    include_dir: &Path,
    output_lib: &Path,
    release: bool,
    link_libm: bool,
) -> Vec<OsString> {
    let mut args = Vec::new();
    match kind {
        CCompilerKind::ZigCc => {
            args.push(OsString::from("cc"));
            args.push(OsString::from("-std=c11"));
            args.push(OsString::from("-shared"));
            args.push(OsString::from("-fPIC"));
            args.push(OsString::from("-Wall"));
            args.push(OsString::from("-Wextra"));
            args.push(OsString::from("-DBOELEN_RT_STANDALONE"));
            args.push(OsString::from("-DBOELEN_SHARED_LIB"));
            args.push(OsString::from(if release { "-O3" } else { "-O0" }));
            args.push(OsString::from("-I"));
            args.push(include_dir.as_os_str().to_os_string());
            args.push(c_file.as_os_str().to_os_string());
            args.push(OsString::from("-o"));
            args.push(output_lib.as_os_str().to_os_string());
        }
        CCompilerKind::Clang | CCompilerKind::Gcc => {
            args.push(OsString::from("-std=c11"));
            args.push(OsString::from("-shared"));
            if !cfg!(target_os = "windows") {
                args.push(OsString::from("-fPIC"));
            }
            args.push(OsString::from("-Wall"));
            args.push(OsString::from("-Wextra"));
            args.push(OsString::from("-DBOELEN_RT_STANDALONE"));
            args.push(OsString::from("-DBOELEN_SHARED_LIB"));
            args.push(OsString::from(if release { "-O3" } else { "-O0" }));
            args.push(OsString::from("-I"));
            args.push(include_dir.as_os_str().to_os_string());
            args.push(c_file.as_os_str().to_os_string());
            if link_libm {
                args.push(OsString::from("-lm"));
            }
            args.push(OsString::from("-o"));
            args.push(output_lib.as_os_str().to_os_string());
        }
        CCompilerKind::Msvc => {
            args.push(OsString::from("/std:c11"));
            args.push(OsString::from("/LD"));
            args.push(OsString::from("/W4"));
            args.push(OsString::from("/DBOELEN_RT_STANDALONE"));
            args.push(OsString::from("/DBOELEN_SHARED_LIB"));
            args.push(OsString::from(if release { "/O2" } else { "/Od" }));
            args.push(OsString::from(format!("/I{}", include_dir.display())));
            args.push(c_file.as_os_str().to_os_string());
            args.push(OsString::from(format!("/Fe:{}", output_lib.display())));
        }
    }
    args
}

/// Compile a generated C11 file into an in-process shared library (`.so`/`.dylib`/`.dll`).
pub fn compile_c_to_shared_lib(
    compiler: &CCompiler,
    c_file: &Path,
    include_dir: &Path,
    output_lib: &Path,
    release: bool,
) -> Result<(), ToolchainError> {
    let is_msvc = compiler.kind == CCompilerKind::Msvc;
    let c_file = safe_compiler_path(c_file, is_msvc);
    let include_dir = safe_compiler_path(include_dir, is_msvc);
    let output_lib = safe_compiler_path(output_lib, is_msvc);
    let link_libm = match compiler.kind {
        CCompilerKind::Clang | CCompilerKind::Gcc => {
            let triple = query_target_triple(&compiler.bin);
            needs_libm(triple.as_deref(), cfg!(target_os = "windows"))
        }
        CCompilerKind::ZigCc | CCompilerKind::Msvc => false,
    };
    let args = build_shared_lib_args(
        compiler.kind,
        &c_file,
        &include_dir,
        &output_lib,
        release,
        link_libm,
    );
    let mut cmd = Command::new(&compiler.bin);
    cmd.args(args);

    let output = cmd.output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(ToolchainError::CompileFailed(format!("{stdout}{stderr}")));
    }
    Ok(())
}

/// Compile a generated C11 file into a native executable.
pub fn compile_c_to_binary(
    compiler: &CCompiler,
    c_file: &Path,
    include_dir: &Path,
    output_bin: &Path,
    release: bool,
) -> Result<(), ToolchainError> {
    let is_msvc = compiler.kind == CCompilerKind::Msvc;
    let c_file = safe_compiler_path(c_file, is_msvc);
    let include_dir = safe_compiler_path(include_dir, is_msvc);
    let output_bin = safe_compiler_path(output_bin, is_msvc);
    let link_libm = match compiler.kind {
        CCompilerKind::Clang | CCompilerKind::Gcc => {
            let triple = query_target_triple(&compiler.bin);
            needs_libm(triple.as_deref(), cfg!(target_os = "windows"))
        }
        CCompilerKind::ZigCc | CCompilerKind::Msvc => false,
    };
    let args = build_compile_args(
        compiler.kind,
        &c_file,
        &include_dir,
        &output_bin,
        release,
        link_libm,
    );
    let mut cmd = Command::new(&compiler.bin);
    cmd.args(args);

    let output = cmd.output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(ToolchainError::CompileFailed(format!("{stdout}{stderr}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_libm_respects_target_triple_and_fallback() {
        assert!(!needs_libm(Some("x86_64-pc-windows-msvc"), false));
        assert!(!needs_libm(Some("aarch64-pc-windows-msvc"), true));
        assert!(!needs_libm(Some("X86_64-PC-WINDOWS-MSVC"), true));
        assert!(needs_libm(Some("x86_64-w64-mingw32"), true));
        assert!(needs_libm(Some("x86_64-pc-windows-gnu"), true));
        assert!(needs_libm(Some("x86_64-unknown-linux-gnu"), false));
        assert!(needs_libm(Some("arm64-apple-darwin"), false));
        assert!(!needs_libm(None, true));
        assert!(needs_libm(None, false));
    }

    #[test]
    fn build_compile_args_toggles_libm_for_clang_and_gcc() {
        let c_file = Path::new("calc_total.c");
        let inc = Path::new("include");
        let out = Path::new("calc_total.exe");

        let clang_msvc = build_compile_args(CCompilerKind::Clang, c_file, inc, out, false, false);
        assert!(!clang_msvc.iter().any(|a| a == "-lm"));

        let clang_unix = build_compile_args(CCompilerKind::Clang, c_file, inc, out, true, true);
        assert!(clang_unix.iter().any(|a| a == "-lm"));
        assert!(clang_unix.iter().any(|a| a == "-O3"));

        let gcc_mingw = build_compile_args(CCompilerKind::Gcc, c_file, inc, out, false, true);
        assert!(gcc_mingw.iter().any(|a| a == "-lm"));

        let zig = build_compile_args(CCompilerKind::ZigCc, c_file, inc, out, false, false);
        assert!(!zig.iter().any(|a| a == "-lm"));

        let msvc = build_compile_args(CCompilerKind::Msvc, c_file, inc, out, false, false);
        assert!(!msvc.iter().any(|a| a == "-lm"));
    }
}
