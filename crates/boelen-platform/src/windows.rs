//! Windows implementation of [`OsPlatform`] and `ShmRegion`.

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::ptr::{self, NonNull};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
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
// Kernel sandboxing (Job Objects/Restricted Token) is not yet enforced at worker spawn.
// Report `None` honestly so `enforce` mode fails closed.
static SANDBOX: StubSandboxPolicy = StubSandboxPolicy {
    capability: SandboxCapability::None,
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

/// Validate and normalize a `Local\` shared memory name (disallow `Global\` and arbitrary backslashes).
fn to_wide_name(name: &str) -> Result<Vec<u16>, ShmError> {
    let bare = name.strip_prefix("Local\\").unwrap_or(name);
    if bare.is_empty()
        || bare.len() > 200
        || bare.contains('\\')
        || bare.contains('/')
        || bare.contains('\0')
        || name.starts_with("Global\\")
    {
        return Err(ShmError::InvalidName(name.to_string()));
    }
    let prefixed = format!("Local\\{bare}");
    Ok(OsStr::new(&prefixed)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect())
}

/// Owned wrapper for a Win32 owner-only security descriptor created from SDDL.
struct OwnerOnlySd {
    sd: PSECURITY_DESCRIPTOR,
}

impl OwnerOnlySd {
    fn new() -> Result<Self, ShmError> {
        // Protected DACL granting Generic All only to the Creator Owner (OW).
        let sddl: Vec<u16> = OsStr::new("D:P(A;;GA;;;OW)")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut sd: PSECURITY_DESCRIPTOR = ptr::null_mut();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                ptr::null_mut(),
            )
        };
        if ok == 0 || sd.is_null() {
            return Err(ShmError::Os {
                op: "ConvertStringSecurityDescriptorToSecurityDescriptorW",
                source: io::Error::last_os_error(),
            });
        }
        Ok(Self { sd })
    }

    fn as_security_attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.sd,
            bInheritHandle: 0,
        }
    }
}

impl Drop for OwnerOnlySd {
    fn drop(&mut self) {
        if !self.sd.is_null() {
            unsafe {
                LocalFree(self.sd);
            }
        }
    }
}

impl WindowsShm {
    pub(crate) fn create(name: &str, size: usize) -> Result<Self, ShmError> {
        let wide = to_wide_name(name)?;
        let owner_sd = OwnerOnlySd::new()?;
        let sa = owner_sd.as_security_attributes();

        let size_u64 = size as u64;
        let max_high = (size_u64 >> 32) as u32;
        let max_low = (size_u64 & 0xFFFF_FFFF) as u32;

        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                &sa,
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
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            unsafe { CloseHandle(handle) };
            return Err(ShmError::Os {
                op: "CreateFileMappingW",
                source: io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("shared memory `{name}` already exists"),
                ),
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
        let wide = to_wide_name(name)?;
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

    pub(crate) fn as_ptr(&self) -> *const u8 {
        self.ptr.as_ptr()
    }

    pub(crate) fn as_mut_ptr(&mut self) -> *mut u8 {
        self.ptr.as_ptr()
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
