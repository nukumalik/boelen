//! Content-addressed global store (`~/.boelen/store/`) with instant hardlinks (`F3-07`).

use std::fs;
use std::path::{Path, PathBuf};

/// Compute a deterministic 64-bit FNV-1a hex digest for content addressing.
pub fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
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

    /// Cache `content` under its content hash and return `(hash, path)`.
    pub fn put_bytes(&self, filename: &str, content: &[u8]) -> std::io::Result<(String, PathBuf)> {
        let hash = fnv1a_hex(content);
        let dir = self.root.join(&hash);
        fs::create_dir_all(&dir)?;
        let path = dir.join(filename);
        if !path.exists() {
            fs::write(&path, content)?;
        }
        Ok((hash, path))
    }

    /// Hardlink a cached artifact into `dst` (falling back to copy across filesystems).
    pub fn link_into(&self, hash: &str, filename: &str, dst: &Path) -> std::io::Result<()> {
        let src = self.root.join(hash).join(filename);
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
        let tmp = std::env::temp_dir().join(format!("boelen_store_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let store = GlobalStore::new(tmp.join("store"));
        let (hash, cached) = store
            .put_bytes("pandas.pyi", b"def read_csv(path: str) -> object: ...\n")
            .expect("put_bytes");
        assert!(cached.exists());

        let dst = tmp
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
        let _ = fs::remove_dir_all(&tmp);
    }
}
