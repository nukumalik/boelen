//! Time-Travel Epoch Replay (`.boelen/crashes/<id>.bcrash` with Secret redaction, `F4-03`).

use std::collections::BTreeMap;
use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

const BCRASH_HEADER: &str = "boelen-bcrash/v1";

/// Recorded epoch crash snapshot stored under `.boelen/crashes/<id>.bcrash`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashSnapshot {
    pub id: String,
    pub epoch_id: u64,
    pub error: String,
    pub fields: BTreeMap<String, String>,
}

const SECRET_KEYS: &[&str] = &[
    "secret",
    "password",
    "token",
    "api_key",
    "authorization",
    "cookie",
    "credential",
    "private_key",
    "bearer",
    "session",
    "dsn",
    "auth",
];

fn is_secret_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    SECRET_KEYS.iter().any(|s| lower.contains(s))
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

/// Validate a crash snapshot ID (strict ASCII allowlist, no traversal or reserved names).
pub fn validate_snapshot_id(id: &str) -> std::io::Result<()> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        || is_windows_reserved_name(id)
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!("invalid crash snapshot id: `{id}`"),
        ));
    }
    Ok(())
}

fn escape_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '=' => out.push_str("\\="),
            _ => out.push(c),
        }
    }
    out
}

fn unescape_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('=') => out.push('='),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn split_unescaped_eq(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'=' {
            return Some((&s[..i], &s[i + 1..]));
        }
        i += 1;
    }
    None
}

fn resolve_snapshot_path(crashes_dir: &Path, id: &str) -> std::io::Result<PathBuf> {
    validate_snapshot_id(id)?;
    let canon_dir = crashes_dir.canonicalize()?;
    let candidate = canon_dir.join(format!("{id}.bcrash"));
    let resolved = if candidate.exists() {
        candidate.canonicalize()?
    } else {
        candidate
    };
    if !resolved.starts_with(&canon_dir) {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            "snapshot path escapes crashes directory",
        ));
    }
    Ok(resolved)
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
        let path = resolve_snapshot_path(crashes_dir, &self.id)?;
        let mut out = format!(
            "{BCRASH_HEADER}\nid={}\nepoch_id={}\nerror={}\n",
            escape_value(&self.id),
            self.epoch_id,
            escape_value(&self.error)
        );
        for (k, v) in &self.fields {
            out.push_str(&format!("field:{}={}\n", escape_value(k), escape_value(v)));
        }
        fs::write(&path, out)?;
        Ok(path)
    }

    /// Load a `.bcrash` snapshot deterministically for `boelen replay <id>`.
    pub fn load(crashes_dir: &Path, id: &str) -> std::io::Result<Self> {
        let path = resolve_snapshot_path(crashes_dir, id)?;
        let raw = fs::read_to_string(path)?;
        let mut lines = raw.lines();
        match lines.next() {
            Some(header) if header == BCRASH_HEADER => {}
            _ => {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    format!("invalid .bcrash header (expected `{BCRASH_HEADER}`)"),
                ));
            }
        }
        let mut epoch_id = 0u64;
        let mut error = String::new();
        let mut fields = BTreeMap::new();
        for line in lines {
            if let Some(v) = line.strip_prefix("epoch_id=") {
                epoch_id = v.parse().map_err(|e| {
                    Error::new(ErrorKind::InvalidData, format!("invalid epoch_id: {e}"))
                })?;
            } else if let Some(v) = line.strip_prefix("error=") {
                error = unescape_value(v);
            } else if let Some(rest) = line.strip_prefix("field:")
                && let Some((k, v)) = split_unescaped_eq(rest)
            {
                fields.insert(unescape_value(k), unescape_value(v));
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
    fn redacts_secrets_escapes_newlines_and_replays_deterministically() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mut raw = BTreeMap::new();
        raw.insert("user".to_string(), "ali\nfield:injected=true".to_string());
        raw.insert("api_key".to_string(), "super-secret-123".to_string());
        raw.insert("session_cookie".to_string(), "abc=xyz".to_string());
        raw.insert("db_dsn".to_string(), "postgres://pw".to_string());
        let snap = CrashSnapshot::new_redacted("crash01", 99, "ZeroDivisionError\nboom", raw);
        let path = snap.save(tmp.path()).expect("save");
        let text = fs::read_to_string(&path).expect("read");
        assert!(!text.contains("super-secret-123"));
        assert!(!text.contains("abc=xyz"));
        assert!(!text.contains("postgres://pw"));
        assert!(text.contains("[REDACTED]"));

        let loaded = CrashSnapshot::load(tmp.path(), "crash01").expect("load");
        assert_eq!(loaded, snap);
        assert!(!loaded.fields.contains_key("injected"));
    }

    #[test]
    fn rejects_traversal_and_bad_header() {
        let tmp = tempfile::tempdir().expect("tempdir");
        assert!(CrashSnapshot::load(tmp.path(), "../escape").is_err());
        assert!(CrashSnapshot::load(tmp.path(), "CON").is_err());
        let bad = tmp.path().join("badhdr.bcrash");
        fs::write(&bad, "not-a-bcrash\nid=badhdr\n").expect("write");
        assert!(CrashSnapshot::load(tmp.path(), "badhdr").is_err());
    }
}
