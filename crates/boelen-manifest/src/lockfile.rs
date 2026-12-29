//! Schema for `boelen.lock`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ManifestError;

/// Root representation of `boelen.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoelenLock {
    pub version: u32,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub packages: BTreeMap<String, LockedPackage>,
}

/// Locked dependency entry (PyPI via `uv` or native substitution).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockedPackage {
    pub version: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_sub: Option<bool>,
}

impl BoelenLock {
    pub fn from_toml(input: &str) -> Result<Self, ManifestError> {
        let parsed: Self = toml::from_str(input)?;
        if parsed.version != 1 {
            return Err(ManifestError::UnsupportedSchema(format!(
                "boelen.lock version {}",
                parsed.version
            )));
        }
        Ok(parsed)
    }

    pub fn to_toml(&self) -> Result<String, ManifestError> {
        Ok(toml::to_string_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boelen_lock_roundtrip() {
        let mut packages = BTreeMap::new();
        packages.insert(
            "pandas".to_string(),
            LockedPackage {
                version: "2.2.3".to_string(),
                source: "pypi".to_string(),
                sha256: Some("abc123".to_string()),
                native_sub: Some(false),
            },
        );
        let lock = BoelenLock {
            version: 1,
            packages,
        };
        let toml_str = lock.to_toml().expect("serialize");
        let reparsed = BoelenLock::from_toml(&toml_str).expect("parse");
        assert_eq!(lock, reparsed);
    }
}
