//! Content-addressed global store (`~/.boelen/store/`) with instant hardlinks (`F3-07`).

use std::fs;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

/// Compute a lowercase SHA-256 hex digest for content addressing and integrity verification.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Returns `true` if `name` matches a Windows reserved device name (case-insensitive, ignoring extension).
pub fn is_windows_reserved_name(name: &str) -> bool {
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

/// Validate a single safe filename component (no separators, traversal, ADS, drive prefix, or reserved names).
pub fn validate_safe_filename(filename: &str) -> std::io::Result<()> {
    if filename.is_empty()
        || filename == "."
        || filename == ".."
        || filename.contains('/')
        || filename.contains('\\')
        || filename.contains(':')
        || filename.ends_with('.')
        || filename.ends_with(' ')
        || filename.chars().any(|c| c.is_control())
        || is_windows_reserved_name(filename)
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!("invalid or unsafe filename: `{filename}`"),
        ));
    }
    Ok(())
}

/// Validate a 64-character lowercase hexadecimal SHA-256 hash.
pub fn validate_sha256_hex(hash: &str) -> std::io::Result<()> {
    if hash.len() != 64
        || !hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!("invalid SHA-256 hash: `{hash}`"),
        ));
    }
    Ok(())
}

fn ensure_within_root(root: &Path, candidate: &Path) -> std::io::Result<PathBuf> {
    let canon_root = root.canonicalize()?;
    let canon_candidate = if candidate.exists() {
        candidate.canonicalize()?
    } else {
        let parent = candidate
            .parent()
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "path has no parent directory"))?;
        let file_name = candidate
            .file_name()
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "path has no file name"))?;
        parent.canonicalize()?.join(file_name)
    };
    if !canon_candidate.starts_with(&canon_root) {
        return Err(Error::new(
            ErrorKind::PermissionDenied,
            format!(
                "path escape detected: `{}` is outside `{}`",
                candidate.display(),
                root.display()
            ),
        ));
    }
    Ok(canon_candidate)
}

/// Content-addressed package artifact store backed by `std::fs::hard_link`.
#[derive(Debug, Clone)]
pub struct GlobalStore {
    root: PathBuf,
}

impl GlobalStore {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// Default per-user store (`~/.boelen/store` or `%USERPROFILE%\.boelen\store`).
    pub fn default_user_store() -> PathBuf {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        home.join(".boelen").join("store")
    }

    /// Cache `content` under its SHA-256 content hash and return `(hash, path)`.
    pub fn put_bytes(&self, filename: &str, content: &[u8]) -> std::io::Result<(String, PathBuf)> {
        validate_safe_filename(filename)?;
        let hash = sha256_hex(content);
        let dir = self.root.join(&hash);
        fs::create_dir_all(&dir)?;
        let path = ensure_within_root(&self.root, &dir.join(filename))?;
        if !path.exists() {
            fs::write(&path, content)?;
        }
        Ok((hash, path))
    }

    /// Hardlink a cached artifact into `dst` (falling back to copy across filesystems).
    pub fn link_into(&self, hash: &str, filename: &str, dst: &Path) -> std::io::Result<()> {
        validate_sha256_hex(hash)?;
        validate_safe_filename(filename)?;
        let src = ensure_within_root(&self.root, &self.root.join(hash).join(filename))?;
        if let Some(parent) = dst.parent() {
            fs::create_dir_all(parent)?;
        }
        if dst.exists() {
            fs::remove_file(dst)?;
        }
        if fs::hard_link(&src, dst).is_err() {
            fs::copy(&src, dst)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_caches_and_hardlinks() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = GlobalStore::new(tmp.path().join("store"));
        let (hash, cached) = store
            .put_bytes("pandas.pyi", b"def read_csv(path: str) -> object: ...\n")
            .expect("put_bytes");
        assert_eq!(hash.len(), 64);
        assert!(cached.exists());

        let dst = tmp
            .path()
            .join("project")
            .join(".boelen")
            .join("stubs")
            .join("pandas.pyi");
        store
            .link_into(&hash, "pandas.pyi", &dst)
            .expect("link_into");
        assert_eq!(
            fs::read_to_string(&dst).expect("read linked"),
            "def read_csv(path: str) -> object: ...\n"
        );
    }

    #[test]
    fn rejects_traversal_and_reserved_names() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let store = GlobalStore::new(tmp.path().join("store"));
        for bad in [
            "../evil.pyi",
            "a/b.pyi",
            "a\\b.pyi",
            "C:evil.pyi",
            "CON.pyi",
            "nul",
            "",
        ] {
            assert!(
                store.put_bytes(bad, b"x").is_err(),
                "expected err for {bad}"
            );
        }
        assert!(store.link_into("../bad", "a.pyi", tmp.path()).is_err());
    }
}
