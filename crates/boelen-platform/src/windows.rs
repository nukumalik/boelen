//! Windows implementation of [`OsPlatform`] and `ShmRegion`.

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{self, NonNull};
use std::slice;

use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};

use crate::sandbox::{SandboxCapability, SandboxPolicy, StubSandboxPolicy};
use crate::shm::{ShmError, ShmRegion};
use crate::supervisor::{StubSupervisor, WorkerSupervisor};
use crate::{OsPlatform, PlatformError};

pub struct WindowsPlatform;

static SUPERVISOR: StubSupervisor = StubSupervisor;
static SANDBOX: StubSandboxPolicy = StubSandboxPolicy {
    capability: SandboxCapability::Partial,
};

impl OsPlatform for WindowsPlatform {
    fn os_name(&self) -> &'static str {
        "windows"
    }

    fn create_shm(&self, name: &str, size: usize) -> Result<ShmRegion, PlatformError> {
        Ok(ShmRegion::create(name, size)?)
    }

    fn open_shm(&self, name: &str, size: usize) -> Result<ShmRegion, PlatformError> {
        Ok(ShmRegion::open(name, size)?)
    }

    fn sandbox_capability(&self) -> SandboxCapability {
        SANDBOX.capability()
    }

    fn supervisor(&self) -> &dyn WorkerSupervisor {
        &SUPERVISOR
    }

    fn sandbox(&self) -> &dyn SandboxPolicy {
        &SANDBOX
    }
}

pub(crate) struct WindowsShm {
    handle: HANDLE,
    ptr: NonNull<u8>,
    len: usize,
}

unsafe impl Send for WindowsShm {}
unsafe impl Sync for WindowsShm {}

fn to_wide_name(name: &str) -> Vec<u16> {
    let prefixed = if name.starts_with("Local\\") || name.starts_with("Global\\") {
        name.to_string()
    } else {
        format!("Local\\{name}")
    };
    OsStr::new(&prefixed)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

impl WindowsShm {
    pub(crate) fn create(name: &str, size: usize) -> Result<Self, ShmError> {
        let wide = to_wide_name(name);
        let size_u64 = size as u64;
        let max_high = (size_u64 >> 32) as u32;
        let max_low = (size_u64 & 0xFFFF_FFFF) as u32;

        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                ptr::null(),
                PAGE_READWRITE,
                max_high,
                max_low,
                wide.as_ptr(),
            )
        };
        if handle.is_null() {
            return Err(ShmError::Os {
                op: "CreateFileMappingW",
                source: io::Error::last_os_error(),
            });
        }

        let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, size) };
        let Some(ptr) = NonNull::new(view.Value.cast::<u8>()) else {
            let err = io::Error::last_os_error();
            unsafe { CloseHandle(handle) };
            return Err(ShmError::Os {
                op: "MapViewOfFile",
                source: err,
            });
        };

        Ok(Self {
            handle,
            ptr,
            len: size,
        })
    }

    pub(crate) fn open(name: &str, size: usize) -> Result<Self, ShmError> {
        let wide = to_wide_name(name);
        let handle = unsafe { OpenFileMappingW(FILE_MAP_ALL_ACCESS, 0, wide.as_ptr()) };
        if handle.is_null() {
            return Err(ShmError::Os {
                op: "OpenFileMappingW",
                source: io::Error::last_os_error(),
            });
        }

        let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, size) };
        let Some(ptr) = NonNull::new(view.Value.cast::<u8>()) else {
            let err = io::Error::last_os_error();
            unsafe { CloseHandle(handle) };
            return Err(ShmError::Os {
                op: "MapViewOfFile",
                source: err,
            });
        };

        Ok(Self {
            handle,
            ptr,
            len: size,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn as_slice(&self) -> &[u8] {
        unsafe { slice::from_raw_parts(self.ptr.as_ptr(), self.len) }
    }

    pub(crate) fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { slice::from_raw_parts_mut(self.ptr.as_ptr(), self.len) }
    }
}

impl Drop for WindowsShm {
    fn drop(&mut self) {
        unsafe {
            let view = MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.ptr.as_ptr().cast(),
            };
            UnmapViewOfFile(view);
            CloseHandle(self.handle);
        }
    }
}
