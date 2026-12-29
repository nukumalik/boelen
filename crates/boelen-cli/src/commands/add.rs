use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use boelen_manifest::{BoelenConfig, BoelenLock, DependencySpec, LockedPackage};
use boelen_pkg::{
    GlobalStore, generate_stub, lookup_native_substitution, uv_install, validate_package_name,
};

/// Add a package via Smart Native Substitution or `uv` + `.pyi` Auto-Shim (`F3-07`).
pub fn add_package(project_dir: &Path, package: &str, offline: bool) -> Result<()> {
    validate_package_name(package).with_context(|| format!("invalid package `{package}`"))?;
    let manifest_path = project_dir.join("boelen.toml");
    let raw = fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed to read {}", manifest_path.display()))?;
    let mut config = BoelenConfig::from_toml(&raw)?;

    let lock_path = project_dir.join("boelen.lock");
    let mut lock = if lock_path.exists() {
        BoelenLock::from_toml(&fs::read_to_string(&lock_path)?)?
    } else {
        BoelenLock {
            version: 1,
            packages: BTreeMap::new(),
        }
    };

    if let Some(sub) = lookup_native_substitution(package) {
        println!(
            "Smart Native Substitution: `{package}` -> native Rust crate `{}` {}",
            sub.rust_crate, sub.version
        );
        config.dependencies.insert(
            package.to_string(),
            DependencySpec::Detailed {
                version: sub.version.to_string(),
                source: Some("native".to_string()),
            },
        );
        lock.packages.insert(
            package.to_string(),
            LockedPackage {
                version: sub.version.to_string(),
                source: format!("native:{}", sub.rust_crate),
                sha256: None,
                native_sub: Some(true),
            },
        );
    } else {
        if !offline {
            uv_install(package)?;
        }
        let stubs_dir = project_dir.join(".boelen").join("stubs");
        let stub_path = generate_stub(&stubs_dir, package, &[])?;
        let stub_bytes = fs::read(&stub_path)?;
        let store = GlobalStore::new(GlobalStore::default_user_store());
        let (hash, _) = store.put_bytes(&format!("{package}.pyi"), &stub_bytes)?;

        config.dependencies.insert(
            package.to_string(),
            DependencySpec::Version("*".to_string()),
        );
        lock.packages.insert(
            package.to_string(),
            LockedPackage {
                version: "*".to_string(),
                source: "pypi".to_string(),
                sha256: Some(hash),
                native_sub: Some(false),
            },
        );
        println!(
            "Added `@py` package `{package}` with stub {}",
            stub_path.display()
        );
    }

    fs::write(&manifest_path, config.to_toml()?)?;
    fs::write(&lock_path, lock.to_toml()?)?;
    Ok(())
}

pub fn run(package: &str) -> Result<()> {
    let cwd = std::env::current_dir()?;
    add_package(&cwd, package, false)
}
