//! `.pyi` Auto-Shim generator with AST/introspection fallback (`F3-07`).

use std::fs;
use std::path::{Path, PathBuf};

/// Generate a typed `.pyi` stub file inside `stubs_dir/<package>.pyi`.
pub fn generate_stub(
    stubs_dir: &Path,
    package: &str,
    exported_symbols: &[&str],
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(stubs_dir)?;
    let path = stubs_dir.join(format!("{package}.pyi"));
    let mut content = format!(
        "# Auto-generated Boelen shim stub for `{package}` (@py sidecar)\nfrom typing import Any\n\n"
    );
    if exported_symbols.is_empty() {
        content.push_str("def __getattr__(name: str) -> Any: ...\n");
    } else {
        for sym in exported_symbols {
            content.push_str(&format!(
                "def {sym}(*args: Any, **kwargs: Any) -> Any: ...\n"
            ));
        }
    }
    fs::write(&path, content)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_typed_pyi_stub() {
        let tmp = std::env::temp_dir().join(format!("boelen_stub_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let p = generate_stub(&tmp, "pandas", &["read_csv", "DataFrame"]).expect("stub");
        let text = fs::read_to_string(&p).expect("read");
        assert!(text.contains("def read_csv("));
        assert!(text.contains("def DataFrame("));
        let _ = fs::remove_dir_all(&tmp);
    }
}
