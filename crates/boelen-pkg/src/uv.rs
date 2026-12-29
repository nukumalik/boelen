//! Thin wrapper around the `uv` PyPI package resolver (`F3-07`).

use std::process::Command;

use thiserror::Error;

use crate::stub_gen::validate_package_name;

#[derive(Debug, Error)]
pub enum UvError {
    #[error("invalid package specifier: {0}")]
    InvalidPackage(String),
    #[error("failed to invoke `uv`: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("`uv` failed:\n{0}")]
    Failed(String),
}

/// Install `package` using `uv pip install -- <package>`.
pub fn uv_install(package: &str) -> Result<String, UvError> {
    validate_package_name(package).map_err(|e| UvError::InvalidPackage(e.to_string()))?;
    let output = Command::new("uv")
        .args(["pip", "install", "--", package])
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(UvError::Failed(format!("{stdout}{stderr}")));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_option_injection() {
        assert!(matches!(
            uv_install("--index-url=https://evil.example"),
            Err(UvError::InvalidPackage(_))
        ));
        assert!(matches!(
            uv_install("-e /tmp/evil"),
            Err(UvError::InvalidPackage(_))
        ));
    }
}
