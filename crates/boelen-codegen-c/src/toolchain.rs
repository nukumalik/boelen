//! C11 compiler toolchain discovery & invocation (`F1-08`).
//!
//! Priority order: `zig cc` -> `clang` -> `gcc` -> `cl.exe`.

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
    let mut cmd = Command::new(&compiler.bin);
    match compiler.kind {
        CCompilerKind::ZigCc => {
            cmd.arg("cc")
                .arg("-std=c11")
                .arg("-Wall")
                .arg("-Wextra")
                .arg("-DBOELEN_RT_STANDALONE")
                .arg(if release { "-O3" } else { "-O0" })
                .arg("-I")
                .arg(include_dir)
                .arg(c_file)
                .arg("-o")
                .arg(output_bin);
        }
        CCompilerKind::Clang | CCompilerKind::Gcc => {
            cmd.arg("-std=c11")
                .arg("-Wall")
                .arg("-Wextra")
                .arg("-DBOELEN_RT_STANDALONE")
                .arg(if release { "-O3" } else { "-O0" })
                .arg("-I")
                .arg(include_dir)
                .arg(c_file)
                .arg("-lm")
                .arg("-o")
                .arg(output_bin);
        }
        CCompilerKind::Msvc => {
            cmd.arg("/std:c11")
                .arg("/W4")
                .arg("/DBOELEN_RT_STANDALONE")
                .arg(if release { "/O2" } else { "/Od" })
                .arg(format!("/I{}", include_dir.display()))
                .arg(c_file)
                .arg(format!("/Fe:{}", output_bin.display()));
        }
    }

    let output = cmd.output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(ToolchainError::CompileFailed(format!("{stdout}{stderr}")));
    }
    Ok(())
}
