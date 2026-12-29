use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use boelen_codegen_c::{compile_c_to_binary, detect_compiler, emit_c};
use boelen_frontend::{check_rules, parse_module};
use boelen_ir::lower_module;
use boelen_manifest::{BoelenConfig, LockMode, TypesLock};
use boelen_pkg::{needs_split_cell, shake_py_deps, validate_safe_filename};
use boelen_platform::{SandboxCapability, current_platform};
use boelen_types::infer_module;

const BOELEN_RT_H: &str = include_str!("../../../../runtime/boelen_rt.h");

fn resolve_entry_within_project(project_dir: &Path, entry_rel: &str) -> Result<PathBuf> {
    let rel_path = Path::new(entry_rel);
    if rel_path.is_absolute() || entry_rel.contains(':') {
        bail!("invalid entry path `{entry_rel}`: must be relative to project root");
    }
    for comp in rel_path.components() {
        match comp {
            Component::Normal(s) => {
                let s = s.to_str().context("entry path is not valid UTF-8")?;
                validate_safe_filename(s)?;
            }
            Component::CurDir => {}
            _ => bail!("invalid entry path `{entry_rel}`: parent/root traversal is forbidden"),
        }
    }
    let canon_root = project_dir
        .canonicalize()
        .with_context(|| format!("failed to canonicalize {}", project_dir.display()))?;
    let entry_path = canon_root.join(rel_path);
    let canon_entry = entry_path
        .canonicalize()
        .with_context(|| format!("failed to read entry {}", entry_path.display()))?;
    if !canon_entry.starts_with(&canon_root) {
        bail!("entry path `{entry_rel}` escapes project root");
    }
    Ok(canon_entry)
}

fn check_sandbox_enforce_gate(project_dir: &Path, allow_unsandboxed_py: bool) -> Result<()> {
    let lock_path = project_dir.join(".boelen").join("types.lock");
    if !lock_path.exists() {
        return Ok(());
    }
    let raw = fs::read_to_string(&lock_path)
        .with_context(|| format!("failed to read {}", lock_path.display()))?;
    let types_lock = TypesLock::from_toml(&raw)?;
    let enforce_requested = types_lock.meta.mode == LockMode::Enforce;
    if enforce_requested
        && current_platform().sandbox_capability() == SandboxCapability::None
        && !allow_unsandboxed_py
    {
        bail!(
            "sandbox mode is `enforce` in .boelen/types.lock, but kernel-level sandboxing is not \
             yet implemented on this platform (capability: {}). Refusing to build fail-closed. \
             Pass `--allow-unsandboxed-py` to explicitly opt out.",
            current_platform().sandbox_capability().label()
        );
    }
    Ok(())
}

pub fn compile_project(project_dir: &Path, release: bool) -> Result<PathBuf> {
    compile_project_with_opts(project_dir, release, false)
}

pub fn compile_project_with_opts(
    project_dir: &Path,
    release: bool,
    allow_unsandboxed_py: bool,
) -> Result<PathBuf> {
    let manifest_path = project_dir.join("boelen.toml");
    let manifest_raw = fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed to read {}", manifest_path.display()))?;
    let config = BoelenConfig::from_toml(&manifest_raw)?;
    validate_safe_filename(&config.project.name)
        .with_context(|| format!("invalid project.name `{}`", config.project.name))?;

    check_sandbox_enforce_gate(project_dir, allow_unsandboxed_py)?;

    let entry_rel = config
        .project
        .entry
        .as_deref()
        .unwrap_or("app/main.py")
        .to_string();
    let entry_path = resolve_entry_within_project(project_dir, &entry_rel)?;
    let source = fs::read_to_string(&entry_path)
        .with_context(|| format!("failed to read entry {}", entry_path.display()))?;

    let ast = parse_module(&source, &entry_rel)?;
    let diags = check_rules(&ast);
    if !diags.is_empty() {
        for d in &diags {
            eprintln!("{}", d.format_compact());
        }
        bail!("compilation aborted due to {} rule error(s)", diags.len());
    }

    let typed = infer_module(&ast);
    let ir = lower_module(&ast, &typed);
    let emitted = emit_c(&ir);

    let build_dir = project_dir.join(".boelen").join("build");
    let split = needs_split_cell(&config);
    let core_dir = if split {
        project_dir.join("dist").join("core")
    } else {
        project_dir.join("dist")
    };
    fs::create_dir_all(&build_dir).context("create .boelen/build")?;
    fs::create_dir_all(&core_dir).context("create dist output dir")?;

    let c_path = build_dir.join(format!("{}.c", config.project.name));
    let bsmap_path = build_dir.join(format!("{}.bsmap", config.project.name));
    let rt_h_path = build_dir.join("boelen_rt.h");

    fs::write(&c_path, &emitted.c_source).context("write generated C11")?;
    fs::write(&bsmap_path, emitted.source_map.encode()).context("write .bsmap")?;
    fs::write(&rt_h_path, BOELEN_RT_H).context("write boelen_rt.h")?;

    let bin_name = if cfg!(windows) {
        format!("{}.exe", config.project.name)
    } else {
        config.project.name.clone()
    };
    let output_bin = core_dir.join(bin_name);

    let compiler = detect_compiler()?;
    compile_c_to_binary(&compiler, &c_path, &build_dir, &output_bin, release)?;

    if split {
        let compute_dir = project_dir.join("dist").join("compute");
        fs::create_dir_all(&compute_dir).context("create dist/compute")?;
        let shaken = shake_py_deps(&config);
        fs::write(
            compute_dir.join("requirements.txt"),
            shaken.join("\n") + "\n",
        )
        .context("write dist/compute/requirements.txt")?;
    }

    Ok(output_bin)
}

pub fn run(release: bool, allow_unsandboxed_py: bool) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let bin = compile_project_with_opts(&cwd, release, allow_unsandboxed_py)?;
    println!("Built native binary: {}", bin.display());
    Ok(())
}
