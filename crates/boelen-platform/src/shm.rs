//! Cross-platform shared memory region abstraction (`ShmRegion`).
//!
//! Uses raw pointers (`NonNull<u8>`) with volatile byte copies and atomic load/store
//! helpers rather than creating `&[u8]` / `&mut [u8]` references over cross-process
//! `MAP_SHARED` memory, avoiding Rust aliasing/data-race UB.

use std::ptr;
use std::sync::atomic::{AtomicU32, Ordering};

use thiserror::Error;

/// Errors produced when creating, opening, or accessing a [`ShmRegion`].
#[derive(Debug, Error)]
pub enum ShmError {
    #[error("invalid shared memory name: {0}")]
    InvalidName(String),
    #[error("shared memory size must be greater than zero")]
    ZeroSize,
    #[error("shared memory alignment error at offset {offset} (requires {align}-byte alignment)")]
    Unaligned { offset: usize, align: usize },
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

    fn check_bounds(&self, offset: usize, len: usize) -> Result<usize, ShmError> {
        let end = offset.checked_add(len).ok_or(ShmError::OutOfBounds {
            offset,
            len,
            capacity: self.len(),
        })?;
        if end > self.len() {
            return Err(ShmError::OutOfBounds {
                offset,
                len,
                capacity: self.len(),
            });
        }
        Ok(end)
    }

    /// Copy bytes starting at `offset` into `dst` using raw pointers (no `&[u8]` over SHM).
    pub fn read_at(&self, offset: usize, dst: &mut [u8]) -> Result<(), ShmError> {
        self.check_bounds(offset, dst.len())?;
        // SAFETY: bounds checked above; raw pointer copy avoids creating a Rust slice
        // reference over cross-process shared memory.
        unsafe {
            let src = self.inner.as_ptr().add(offset);
            ptr::copy_nonoverlapping(src, dst.as_mut_ptr(), dst.len());
        }
        Ok(())
    }

    /// Copy `src` bytes starting at `offset` using raw pointers (no `&mut [u8]` over SHM).
    pub fn write_at(&mut self, offset: usize, src: &[u8]) -> Result<(), ShmError> {
        self.check_bounds(offset, src.len())?;
        // SAFETY: bounds checked above; raw pointer copy avoids creating a Rust mutable
        // slice reference over cross-process shared memory.
        unsafe {
            let dst = self.inner.as_mut_ptr().add(offset);
            ptr::copy_nonoverlapping(src.as_ptr(), dst, src.len());
        }
        Ok(())
    }

    /// Raw read pointer to the start of the mapped SHM region.
    pub fn as_raw_ptr(&self) -> *const u8 {
        self.inner.as_ptr()
    }

    /// Raw write pointer to the start of the mapped SHM region.
    pub fn as_raw_mut_ptr(&mut self) -> *mut u8 {
        self.inner.as_mut_ptr()
    }

    /// Atomically load a 4-byte-aligned `u32` at `offset` with `Acquire` ordering.
    pub fn load_u32_acquire(&self, offset: usize) -> Result<u32, ShmError> {
        self.check_bounds(offset, 4)?;
        if !offset.is_multiple_of(4) {
            return Err(ShmError::Unaligned { offset, align: 4 });
        }
        // SAFETY: bounds and 4-byte alignment verified; mmap/MapViewOfFile base is page-aligned.
        let val = unsafe {
            let p = self.inner.as_ptr().add(offset).cast::<AtomicU32>();
            (*p).load(Ordering::Acquire)
        };
        Ok(val)
    }

    /// Atomically store a 4-byte-aligned `u32` at `offset` with `Release` ordering.
    pub fn store_u32_release(&mut self, offset: usize, val: u32) -> Result<(), ShmError> {
        self.check_bounds(offset, 4)?;
        if !offset.is_multiple_of(4) {
            return Err(ShmError::Unaligned { offset, align: 4 });
        }
        // SAFETY: bounds and 4-byte alignment verified; mmap/MapViewOfFile base is page-aligned.
        unsafe {
            let p = self.inner.as_mut_ptr().add(offset).cast::<AtomicU32>();
            (*p).store(val, Ordering::Release);
        }
        Ok(())
    }
}
