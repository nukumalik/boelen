//! Dev-mode Type Profiler writing `.boelen/types.lock` (`mode = "observe"`, `F2-06`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use boelen_manifest::{LockMeta, LockMode, TYPES_LOCK_SCHEMA, Tier, TypeEntry, TypesLock};

/// Observation recorded for a single function/route invocation in `boelen dev`.
#[derive(Debug, Clone)]
pub struct ObservedCall {
    pub symbol: String,
    pub tier: Tier,
    pub args: BTreeMap<String, String>,
    pub return_type: Option<String>,
    pub kind: Option<String>,
    pub fields: BTreeMap<String, String>,
}

/// Thread-safe type profiler that persists observations to `.boelen/types.lock`.
#[derive(Debug, Clone)]
pub struct TypeProfiler {
    inner: Arc<Mutex<TypesLock>>,
}

impl TypeProfiler {
    pub fn new(compiler_version: impl Into<String>) -> Self {
        let lock = TypesLock {
            meta: LockMeta {
                schema: TYPES_LOCK_SCHEMA.to_string(),
                compiler: compiler_version.into(),
                mode: LockMode::Observe,
            },
            types: BTreeMap::new(),
            capabilities: BTreeMap::new(),
        };
        Self {
            inner: Arc::new(Mutex::new(lock)),
        }
    }

    pub fn record(&self, call: ObservedCall) {
        if let Ok(mut lock) = self.inner.lock() {
            lock.types.insert(
                call.symbol,
                TypeEntry {
                    tier: call.tier,
                    kind: call.kind,
                    args: call.args,
                    fields: call.fields,
                    return_type: call.return_type,
                    overflow_check: None,
                    reason: None,
                    batchable: None,
                },
            );
        }
    }

    pub fn snapshot(&self) -> TypesLock {
        self.inner.lock().expect("profiler lock").clone()
    }

    pub fn flush_to_file(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let toml_str = self.snapshot().to_toml().map_err(|e| e.to_string())?;
        fs::write(path, toml_str).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_and_serializes_observe_types_lock() {
        let profiler = TypeProfiler::new("0.1.0");
        let mut args = BTreeMap::new();
        args.insert("price".to_string(), "float".to_string());
        args.insert("qty".to_string(), "int".to_string());
        args.insert("discount_pct".to_string(), "float".to_string());
        profiler.record(ObservedCall {
            symbol: "app.checkout.calc_total".to_string(),
            tier: Tier::Native,
            args,
            return_type: Some("float".to_string()),
            kind: None,
            fields: BTreeMap::new(),
        });
        let snap = profiler.snapshot();
        assert_eq!(snap.meta.mode, LockMode::Observe);
        assert!(snap.types.contains_key("app.checkout.calc_total"));
        let encoded = snap.to_toml().expect("serialize");
        let reparsed = TypesLock::from_toml(&encoded).expect("reparse");
        assert_eq!(snap, reparsed);
    }
}
