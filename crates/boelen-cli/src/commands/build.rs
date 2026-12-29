use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use boelen_codegen_c::{compile_c_to_binary, detect_compiler, emit_c};
use boelen_frontend::{check_rules, parse_module};
use boelen_ir::lower_module;
use boelen_manifest::BoelenConfig;
use boelen_pkg::{needs_split_cell, shake_py_deps};
use boelen_types::infer_module;

const BOELEN_RT_H: &str = include_str!("../../../../runtime/boelen_rt.h");

pub fn compile_project(project_dir: &Path, release: bool) -> Result<PathBuf> {
    let manifest_path = project_dir.join("boelen.toml");
    let manifest_raw = fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed to read {}", manifest_path.display()))?;
    let config = BoelenConfig::from_toml(&manifest_raw)?;

    let entry_rel = config
        .project
        .entry
        .as_deref()
        .unwrap_or("app/main.py")
        .to_string();
    let entry_path = project_dir.join(&entry_rel);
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

pub fn run(release: bool) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let bin = compile_project(&cwd, release)?;
    println!("Built native binary: {}", bin.display());
    Ok(())
}
