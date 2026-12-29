//! Time-Travel Epoch Replay (`.boelen/crashes/<id>.bcrash` with Secret redaction, `F4-03`).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Recorded epoch crash snapshot stored under `.boelen/crashes/<id>.bcrash`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashSnapshot {
    pub id: String,
    pub epoch_id: u64,
    pub error: String,
    pub fields: BTreeMap<String, String>,
}

const SECRET_KEYS: &[&str] = &["secret", "password", "token", "api_key", "authorization"];

fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SECRET_KEYS.iter().any(|s| lower.contains(s))
}

impl CrashSnapshot {
    /// Construct a snapshot and auto-redact any `Secret`-like field names.
    pub fn new_redacted(
        id: impl Into<String>,
        epoch_id: u64,
        error: impl Into<String>,
        raw_fields: BTreeMap<String, String>,
    ) -> Self {
        let fields = raw_fields
            .into_iter()
            .map(|(k, v)| {
                if is_secret_key(&k) {
                    (k, "[REDACTED]".to_string())
                } else {
                    (k, v)
                }
            })
            .collect();
        Self {
            id: id.into(),
            epoch_id,
            error: error.into(),
            fields,
        }
    }

    /// Save snapshot to `<crashes_dir>/<id>.bcrash`.
    pub fn save(&self, crashes_dir: &Path) -> std::io::Result<PathBuf> {
        fs::create_dir_all(crashes_dir)?;
        let path = crashes_dir.join(format!("{}.bcrash", self.id));
        let mut out = format!(
            "boelen-bcrash/v1\nid={}\nepoch_id={}\nerror={}\n",
            self.id, self.epoch_id, self.error
        );
        for (k, v) in &self.fields {
            out.push_str(&format!("field:{k}={v}\n"));
        }
        fs::write(&path, out)?;
        Ok(path)
    }

    /// Load a `.bcrash` snapshot deterministically for `boelen replay <id>`.
    pub fn load(crashes_dir: &Path, id: &str) -> std::io::Result<Self> {
        let path = crashes_dir.join(format!("{id}.bcrash"));
        let raw = fs::read_to_string(path)?;
        let mut epoch_id = 0u64;
        let mut error = String::new();
        let mut fields = BTreeMap::new();
        for line in raw.lines() {
            if let Some(v) = line.strip_prefix("epoch_id=") {
                epoch_id = v.parse().unwrap_or(0);
            } else if let Some(v) = line.strip_prefix("error=") {
                error = v.to_string();
            } else if let Some(rest) = line.strip_prefix("field:")
                && let Some((k, v)) = rest.split_once('=')
            {
                fields.insert(k.to_string(), v.to_string());
            }
        }
        Ok(Self {
            id: id.to_string(),
            epoch_id,
            error,
            fields,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_secrets_and_replays_deterministically() {
        let tmp = std::env::temp_dir().join(format!("boelen_replay_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let mut raw = BTreeMap::new();
        raw.insert("user".to_string(), "ali".to_string());
        raw.insert("api_key".to_string(), "super-secret-123".to_string());
        let snap = CrashSnapshot::new_redacted("crash01", 99, "ZeroDivisionError", raw);
        let path = snap.save(&tmp).expect("save");
        let text = fs::read_to_string(&path).expect("read");
        assert!(!text.contains("super-secret-123"));
        assert!(text.contains("[REDACTED]"));

        let loaded = CrashSnapshot::load(&tmp, "crash01").expect("load");
        assert_eq!(loaded, snap);
        let _ = fs::remove_dir_all(&tmp);
    }
}
