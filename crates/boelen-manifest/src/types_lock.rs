//! Strict schema for `.boelen/types.lock` (`boelen-lock/v1`, spec §10.6).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::ManifestError;

/// Current schema version string for `.boelen/types.lock`.
pub const TYPES_LOCK_SCHEMA: &str = "boelen-lock/v1";

/// Root representation of `.boelen/types.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypesLock {
    pub meta: LockMeta,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub types: BTreeMap<String, TypeEntry>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub capabilities: BTreeMap<String, CapabilityEntry>,
}

/// `[meta]` header of `.boelen/types.lock`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockMeta {
    pub schema: String,
    pub compiler: String,
    pub mode: LockMode,
}

/// Enforcement mode for `.boelen/types.lock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LockMode {
    Observe,
    Enforce,
}

/// Execution tier recorded per symbol in `[types.*]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    Native,
    Py,
}

/// Entry under `[types."<symbol>"]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TypeEntry {
    pub tier: Tier,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub args: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, String>,
    #[serde(rename = "return", default, skip_serializing_if = "Option::is_none")]
    pub return_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overflow_check: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batchable: Option<bool>,
}

/// Entry under `[capabilities."<package>"]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CapabilityEntry {
    pub net: bool,
    pub fs_read: Vec<String>,
    pub fs_write: bool,
    pub env: Vec<String>,
    pub exec: bool,
    pub max_mem_mb: u64,
    pub timeout_ms: u64,
    pub stub_sha256: String,
}

impl TypesLock {
    /// Parse `.boelen/types.lock` and validate `meta.schema`.
    pub fn from_toml(input: &str) -> Result<Self, ManifestError> {
        let parsed: Self = toml::from_str(input)?;
        if parsed.meta.schema != TYPES_LOCK_SCHEMA {
            return Err(ManifestError::UnsupportedSchema(parsed.meta.schema));
        }
        Ok(parsed)
    }

    /// Serialize `.boelen/types.lock` as pretty TOML.
    pub fn to_toml(&self) -> Result<String, ManifestError> {
        Ok(toml::to_string_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC_SAMPLE: &str = r#"
[meta]
schema = "boelen-lock/v1"
compiler = "0.1.0"
mode = "enforce"

[types."app.checkout.calc_total"]
tier = "native"
args = { price = "float", qty = "int[0..1_000_000]", discount_pct = "float" }
return = "float"
overflow_check = false

[types."app.checkout.checkout_response"]
tier = "native"
kind = "auto_struct"
fields = { total = "float" }

[types."app.ml.analyze_trend"]
tier = "py"
reason = "pypi:pandas"
batchable = true

[capabilities."pandas"]
net = false
fs_read = ["./data"]
fs_write = false
env = []
exec = false
max_mem_mb = 256
timeout_ms = 5000
stub_sha256 = "e3b0c44298fc1c14"
"#;

    #[test]
    fn types_lock_spec_sample_roundtrip() {
        let lock = TypesLock::from_toml(SPEC_SAMPLE).expect("parse spec §10.6 sample");
        assert_eq!(lock.meta.schema, TYPES_LOCK_SCHEMA);
        assert_eq!(lock.meta.mode, LockMode::Enforce);
        assert_eq!(lock.types.len(), 3);
        assert_eq!(lock.capabilities.len(), 1);

        let checkout_fn = &lock.types["app.checkout.calc_total"];
        assert_eq!(checkout_fn.tier, Tier::Native);
        assert_eq!(checkout_fn.overflow_check, Some(false));

        let resp = &lock.types["app.checkout.checkout_response"];
        assert_eq!(resp.kind.as_deref(), Some("auto_struct"));

        let ml = &lock.types["app.ml.analyze_trend"];
        assert_eq!(ml.tier, Tier::Py);
        assert_eq!(ml.batchable, Some(true));

        let pandas = &lock.capabilities["pandas"];
        assert!(!pandas.net);
        assert_eq!(pandas.fs_read, vec!["./data".to_string()]);
        assert_eq!(pandas.max_mem_mb, 256);

        let out = lock.to_toml().expect("serialize types.lock");
        let reparsed = TypesLock::from_toml(&out).expect("reparse types.lock");
        assert_eq!(lock, reparsed);
    }

    #[test]
    fn types_lock_rejects_unknown_schema() {
        let bad = r#"
[meta]
schema = "boelen-lock/v99"
compiler = "0.1.0"
mode = "observe"
"#;
        let err = TypesLock::from_toml(bad).unwrap_err();
        assert!(matches!(err, ManifestError::UnsupportedSchema(_)));
    }
}
