//! Deep Graph Shaking & Split-Cell detection (`F4-05`).

use boelen_manifest::BoelenConfig;

const HEAVY_PY_PACKAGES: &[&str] = &["torch", "tensorflow", "pandas", "scipy", "transformers"];

/// Determine whether a project should emit a separated `Compute Cell` (`dist/compute`).
pub fn needs_split_cell(config: &BoelenConfig) -> bool {
    if config.build.as_ref().and_then(|b| b.split_cell) == Some(true) {
        return true;
    }
    config
        .dependencies
        .keys()
        .any(|k| HEAVY_PY_PACKAGES.contains(&k.to_ascii_lowercase().as_str()))
}

/// Filter referenced `@py` packages to keep only heavy/needed runtime packages.
pub fn shake_py_deps(config: &BoelenConfig) -> Vec<String> {
    config
        .dependencies
        .iter()
        .filter_map(|(name, spec)| {
            let is_native = matches!(
                spec,
                boelen_manifest::DependencySpec::Detailed {
                    source: Some(src),
                    ..
                } if src == "native"
            );
            if is_native { None } else { Some(name.clone()) }
        })
        .collect()
}
