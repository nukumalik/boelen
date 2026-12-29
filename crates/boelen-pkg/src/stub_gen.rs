//! `.pyi` Auto-Shim generator with AST/introspection fallback (`F3-07`).

use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use crate::store::is_windows_reserved_name;

/// Validate a PyPI/Python package name for safe stub file generation.
pub fn validate_package_name(package: &str) -> std::io::Result<()> {
    if package.is_empty()
        || package.len() > 128
        || package.starts_with('-')
        || package.contains("..")
        || package.contains('/')
        || package.contains('\\')
        || package.contains(':')
        || !package
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
        || is_windows_reserved_name(package)
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!("invalid package name: `{package}`"),
        ));
    }
    Ok(())
}

/// Validate an ASCII Python identifier before interpolating into `.pyi` source.
fn is_valid_py_identifier(sym: &str) -> bool {
    let mut chars = sym.bytes();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == b'_')
        && chars.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Generate a typed `.pyi` stub file inside `stubs_dir/<package>.pyi`.
pub fn generate_stub(
    stubs_dir: &Path,
    package: &str,
    exported_symbols: &[&str],
) -> std::io::Result<PathBuf> {
    validate_package_name(package)?;
    for sym in exported_symbols {
        if !is_valid_py_identifier(sym) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!("invalid exported symbol identifier: `{sym}`"),
            ));
        }
    }

    fs::create_dir_all(stubs_dir)?;
    let canon_dir = stubs_dir.canonicalize()?;
    let path = canon_dir.join(format!("{package}.pyi"));
    if !path.starts_with(&canon_dir) {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "stub path escapes stubs directory",
        ));
    }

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
        let tmp = tempfile::tempdir().expect("tempdir");
        let p = generate_stub(tmp.path(), "pandas", &["read_csv", "DataFrame"]).expect("stub");
        let text = fs::read_to_string(&p).expect("read");
        assert!(text.contains("def read_csv("));
        assert!(text.contains("def DataFrame("));
    }

    #[test]
    fn rejects_traversal_and_code_injection() {
        let tmp = tempfile::tempdir().expect("tempdir");
        assert!(generate_stub(tmp.path(), "../evil", &[]).is_err());
        assert!(generate_stub(tmp.path(), "--index-url=x", &[]).is_err());
        assert!(generate_stub(tmp.path(), "CON", &[]).is_err());
        assert!(generate_stub(tmp.path(), "pkg", &["ok\nimport os"]).is_err());
    }
}
