//! Schema for `boelen.toml` (minimal & extensible).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ManifestError;

/// Root representation of `boelen.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoelenConfig {
    pub project: ProjectMeta,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<SurfaceConfig>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build: Option<BuildConfig>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dependencies: BTreeMap<String, DependencySpec>,
}

/// `[project]` metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMeta {
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Optional `[surface]` configuration (`http-surface`, `cli-surface`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SurfaceConfig {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
}

/// Optional `[build]` configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split_cell: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opt_level: Option<String>,
}

/// Dependency declaration supporting shorthand `"1.2.3"` or detailed table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DependencySpec {
    Version(String),
    Detailed {
        version: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<String>,
    },
}

impl BoelenConfig {
    pub fn from_toml(input: &str) -> Result<Self, ManifestError> {
        Ok(toml::from_str(input)?)
    }

    pub fn to_toml(&self) -> Result<String, ManifestError> {
        Ok(toml::to_string_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boelen_toml_roundtrip() {
        let raw = r#"
[project]
name = "checkout-api"
version = "0.1.0"
entry = "app/main.py"

[surface]
kind = "http-surface"
host = "127.0.0.1"
port = 8000

[build]
split_cell = true

[dependencies]
pandas = "^2.2"
serde_json = { version = "1.0", source = "native" }
"#;
        let parsed = BoelenConfig::from_toml(raw).expect("parse boelen.toml");
        assert_eq!(parsed.project.name, "checkout-api");
        assert_eq!(parsed.dependencies.len(), 2);

        let serialized = parsed.to_toml().expect("serialize boelen.toml");
        let reparsed = BoelenConfig::from_toml(&serialized).expect("reparse boelen.toml");
        assert_eq!(parsed, reparsed);
    }
}
