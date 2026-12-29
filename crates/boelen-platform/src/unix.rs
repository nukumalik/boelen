//! Unix (Linux & macOS) implementation of [`OsPlatform`] and `ShmRegion`.

use std::ffi::CString;
use std::io;
use std::ptr::{self, NonNull};

use crate::sandbox::{SandboxCapability, SandboxPolicy, StubSandboxPolicy};
use crate::shm::{ShmError, ShmRegion};
use crate::supervisor::{StubSupervisor, WorkerSupervisor};
use crate::{OsPlatform, PlatformError};

pub struct UnixPlatform;

static SUPERVISOR: StubSupervisor = StubSupervisor;
// Kernel sandboxing (seccomp/Landlock/Seatbelt) is not yet enforced at worker spawn.
// Report `None` honestly so `enforce` mode fails closed.
static SANDBOX: StubSandboxPolicy = StubSandboxPolicy {
    capability: SandboxCapability::None,
};

impl OsPlatform for UnixPlatform {
    fn os_name(&self) -> &'static str {
        std::env::consts::OS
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

pub(crate) struct UnixShm {
    c_name: CString,
    ptr: NonNull<u8>,
    len: usize,
    owner: bool,
}

unsafe impl Send for UnixShm {}
unsafe impl Sync for UnixShm {}

fn to_posix_shm_name(name: &str) -> Result<CString, ShmError> {
    let bare = name.strip_prefix('/').unwrap_or(name);
    if bare.is_empty()
        || bare.len() > 200
        || bare.contains('/')
        || bare.contains('\0')
        || bare.contains("..")
    {
        return Err(ShmError::InvalidName(name.to_string()));
    }
    CString::new(format!("/{bare}")).map_err(|_| ShmError::InvalidName(name.to_string()))
}

impl UnixShm {
    pub(crate) fn create(name: &str, size: usize) -> Result<Self, ShmError> {
        let c_name = to_posix_shm_name(name)?;
        // Do NOT force-unlink on EEXIST: fail cleanly to avoid hijacking or disrupting
        // another live process's SHM segment.
        let fd = unsafe {
            libc::shm_open(
                c_name.as_ptr(),
                libc::O_CREAT | libc::O_RDWR | libc::O_EXCL,
                0o600,
            )
        };
        if fd < 0 {
            return Err(ShmError::Os {
                op: "shm_open",
                source: io::Error::last_os_error(),
            });
        }

        let trunc = unsafe { libc::ftruncate(fd, size as libc::off_t) };
        if trunc != 0 {
            let err = io::Error::last_os_error();
            unsafe {
                libc::close(fd);
                libc::shm_unlink(c_name.as_ptr());
            }
            return Err(ShmError::Os {
                op: "ftruncate",
                source: err,
            });
        }

        let mapped = unsafe {
            libc::mmap(
                ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        unsafe { libc::close(fd) };

        if mapped == libc::MAP_FAILED {
            let err = io::Error::last_os_error();
            unsafe { libc::shm_unlink(c_name.as_ptr()) };
            return Err(ShmError::Os {
                op: "mmap",
                source: err,
            });
        }

        let ptr = NonNull::new(mapped.cast::<u8>()).ok_or_else(|| ShmError::Os {
            op: "mmap",
            source: io::Error::other("mmap returned null"),
        })?;

        Ok(Self {
            c_name,
            ptr,
            len: size,
            owner: true,
        })
    }

    pub(crate) fn open(name: &str, size: usize) -> Result<Self, ShmError> {
        let c_name = to_posix_shm_name(name)?;
        let fd = unsafe { libc::shm_open(c_name.as_ptr(), libc::O_RDWR, 0o600) };
        if fd < 0 {
            return Err(ShmError::Os {
                op: "shm_open",
                source: io::Error::last_os_error(),
            });
        }

        // Verify backing object size before mmap to prevent SIGBUS on undersized segments.
        let mut st: libc::stat = unsafe { std::mem::zeroed() };
        if unsafe { libc::fstat(fd, &mut st) } != 0 {
            let err = io::Error::last_os_error();
            unsafe { libc::close(fd) };
            return Err(ShmError::Os {
                op: "fstat",
                source: err,
            });
        }
        if st.st_size < 0 || (st.st_size as usize) < size {
            unsafe { libc::close(fd) };
            return Err(ShmError::OutOfBounds {
                offset: 0,
                len: size,
                capacity: st.st_size.max(0) as usize,
            });
        }

        let mapped = unsafe {
            libc::mmap(
                ptr::null_mut(),
                size,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd,
                0,
            )
        };
        unsafe { libc::close(fd) };

        if mapped == libc::MAP_FAILED {
            return Err(ShmError::Os {
                op: "mmap",
                source: io::Error::last_os_error(),
            });
        }

        let ptr = NonNull::new(mapped.cast::<u8>()).ok_or_else(|| ShmError::Os {
            op: "mmap",
            source: io::Error::other("mmap returned null"),
        })?;

        Ok(Self {
            c_name,
            ptr,
            len: size,
            owner: false,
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

impl Drop for UnixShm {
    fn drop(&mut self) {
        unsafe {
            libc::munmap(self.ptr.as_ptr().cast(), self.len);
            if self.owner {
                libc::shm_unlink(self.c_name.as_ptr());
            }
        }
    }
}
