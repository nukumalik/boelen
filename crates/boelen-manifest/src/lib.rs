//! Parsers and serializers for `boelen.toml`, `boelen.lock`, and `.boelen/types.lock`.

pub mod config;
pub mod lockfile;
pub mod types_lock;

pub use config::{BoelenConfig, BuildConfig, DependencySpec, ProjectMeta, SurfaceConfig};
pub use lockfile::{BoelenLock, LockedPackage};
pub use types_lock::{
    CapabilityEntry, LockMeta, LockMode, TYPES_LOCK_SCHEMA, Tier, TypeEntry, TypesLock,
};

use thiserror::Error;

/// Unified error type for manifest and lockfile operations.
#[derive(Debug, Error)]
pub enum ManifestError {
    #[error("failed to parse TOML: {0}")]
    TomlDe(#[from] toml::de::Error),
    #[error("failed to serialize TOML: {0}")]
    TomlSer(#[from] toml::ser::Error),
    #[error("unsupported types.lock schema `{0}` (expected `{TYPES_LOCK_SCHEMA}`)")]
    UnsupportedSchema(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
