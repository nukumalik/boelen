//! Cross-platform shared memory region abstraction (`ShmRegion`).

use thiserror::Error;

/// Errors produced when creating, opening, or accessing a [`ShmRegion`].
#[derive(Debug, Error)]
pub enum ShmError {
    #[error("invalid shared memory name: {0}")]
    InvalidName(String),
    #[error("shared memory size must be greater than zero")]
    ZeroSize,
    #[error("shared memory access out of bounds (offset={offset}, len={len}, capacity={capacity})")]
    OutOfBounds {
        offset: usize,
        len: usize,
        capacity: usize,
    },
    #[error("OS error during {op}: {source}")]
    Os {
        op: &'static str,
        #[source]
        source: std::io::Error,
    },
}

/// Platform-specific backing handle for a mapped shared-memory region.
#[cfg(unix)]
pub(crate) type PlatformShmInner = crate::unix::UnixShm;
#[cfg(windows)]
pub(crate) type PlatformShmInner = crate::windows::WindowsShm;

/// Owned, mapped shared-memory region that automatically unmaps on [`Drop`].
pub struct ShmRegion {
    pub(crate) name: String,
    pub(crate) inner: PlatformShmInner,
}

impl ShmRegion {
    /// Allocate a new named shared-memory region of `size` bytes.
    pub fn create(name: &str, size: usize) -> Result<Self, ShmError> {
        if size == 0 {
            return Err(ShmError::ZeroSize);
        }
        if name.is_empty() || name.contains('\0') {
            return Err(ShmError::InvalidName(name.to_string()));
        }
        let inner = PlatformShmInner::create(name, size)?;
        Ok(Self {
            name: name.to_string(),
            inner,
        })
    }

    /// Open an existing named shared-memory region of `size` bytes.
    pub fn open(name: &str, size: usize) -> Result<Self, ShmError> {
        if size == 0 {
            return Err(ShmError::ZeroSize);
        }
        if name.is_empty() || name.contains('\0') {
            return Err(ShmError::InvalidName(name.to_string()));
        }
        let inner = PlatformShmInner::open(name, size)?;
        Ok(Self {
            name: name.to_string(),
            inner,
        })
    }

    /// Logical name of this shared-memory region.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Capacity of this shared-memory region in bytes.
    pub fn len(&self) -> usize {
        self.inner.len()
    }

    /// Returns `true` if the region has zero length.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Read bytes starting at `offset` into `dst`.
    pub fn read_at(&self, offset: usize, dst: &mut [u8]) -> Result<(), ShmError> {
        let end = offset.checked_add(dst.len()).ok_or(ShmError::OutOfBounds {
            offset,
            len: dst.len(),
            capacity: self.len(),
        })?;
        if end > self.len() {
            return Err(ShmError::OutOfBounds {
                offset,
                len: dst.len(),
                capacity: self.len(),
            });
        }
        let slice = self.inner.as_slice();
        dst.copy_from_slice(&slice[offset..end]);
        Ok(())
    }

    /// Write `src` bytes starting at `offset`.
    pub fn write_at(&mut self, offset: usize, src: &[u8]) -> Result<(), ShmError> {
        let end = offset.checked_add(src.len()).ok_or(ShmError::OutOfBounds {
            offset,
            len: src.len(),
            capacity: self.len(),
        })?;
        if end > self.len() {
            return Err(ShmError::OutOfBounds {
                offset,
                len: src.len(),
                capacity: self.len(),
            });
        }
        let slice = self.inner.as_mut_slice();
        slice[offset..end].copy_from_slice(src);
        Ok(())
    }
}
