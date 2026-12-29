//! Thin wrapper around the `uv` PyPI package resolver (`F3-07`).

use std::process::Command;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum UvError {
    #[error("failed to invoke `uv`: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("`uv` failed:\n{0}")]
    Failed(String),
}

/// Install `package` using `uv pip install`.
pub fn uv_install(package: &str) -> Result<String, UvError> {
    let output = Command::new("uv")
        .args(["pip", "install", package])
        .output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(UvError::Failed(format!("{stdout}{stderr}")));
    }
    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}
