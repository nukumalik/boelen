//! Cross-process adaptive wake-up primitives for `MailboxRing` (ADR-01).
//!
//! Each hot atomic field in [`MailboxWakeHeader`] is isolated on its own 64-byte
//! cache line via [`CachePadded<T>`] to prevent false sharing between producer
//! (`boelen-http`) and consumer (`boelen-pybridge` / `runtime/py_worker/asgi_host.py`).

use std::io;
use std::sync::atomic::{AtomicU32, AtomicU64};
use std::time::Duration;

/// 64-byte cache-line padding wrapper to prevent false sharing.
#[repr(C, align(64))]
#[derive(Debug, Default)]
pub struct CachePadded<T>(pub T);

/// Atomic state of a `@py` worker consuming a `MailboxRing`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkerState {
    /// Worker is parked waiting on OS notifier / event loop.
    Sleeping = 0,
    /// Worker is actively draining / processing queued items.
    Running = 1,
    /// New items arrived while the worker was `Running`.
    Pending = 2,
}

impl WorkerState {
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Sleeping),
            1 => Some(Self::Running),
            2 => Some(Self::Pending),
            _ => None,
        }
    }
}

/// Cross-process synchronization header placed at the start of a `MailboxRing` SHM region.
///
/// Total size: 4 × 64 bytes = 256 bytes (each field on its own cache line).
#[repr(C)]
pub struct MailboxWakeHeader {
    pub state: CachePadded<AtomicU32>,
    pub prod_seq: CachePadded<AtomicU64>,
    pub cons_seq: CachePadded<AtomicU64>,
    pub wake_gen: CachePadded<AtomicU32>,
}

impl MailboxWakeHeader {
    pub const SIZE: usize = std::mem::size_of::<Self>();

    /// Initialize a freshly allocated zeroed header.
    pub fn init(&self) {
        use std::sync::atomic::Ordering;
        self.state
            .0
            .store(WorkerState::Sleeping as u32, Ordering::Release);
        self.prod_seq.0.store(0, Ordering::Release);
        self.cons_seq.0.store(0, Ordering::Release);
        self.wake_gen.0.store(0, Ordering::Release);
    }
}

const _: () = assert!(std::mem::size_of::<MailboxWakeHeader>() == 256);
const _: () = assert!(std::mem::align_of::<MailboxWakeHeader>() == 64);

/// Cross-platform idempotent, non-blocking worker wake-up notifier.
pub trait WakeNotifier: Send + Sync {
    /// Wake one sleeping worker. Must be idempotent and non-blocking.
    fn wake_one(&self, header: &MailboxWakeHeader) -> io::Result<()>;

    /// Raw file descriptor for direct integration with `asyncio.loop.add_reader` on Unix.
    #[cfg(unix)]
    fn as_raw_fd(&self) -> std::os::unix::io::RawFd;

    /// Wait for a wake-up signal up to `timeout` (for non-`asyncio` threads / Windows helper).
    fn wait(
        &self,
        header: &MailboxWakeHeader,
        expected_gen: u32,
        timeout: Duration,
    ) -> io::Result<()>;
}

/// Linux `eventfd(0, EFD_NONBLOCK | EFD_CLOEXEC)` notifier.
#[cfg(target_os = "linux")]
pub struct EventFdNotifier {
    fd: std::os::unix::io::RawFd,
}

#[cfg(target_os = "linux")]
impl EventFdNotifier {
    pub fn new() -> io::Result<Self> {
        let fd = unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self { fd })
    }
}

#[cfg(target_os = "linux")]
impl WakeNotifier for EventFdNotifier {
    fn wake_one(&self, _header: &MailboxWakeHeader) -> io::Result<()> {
        let val: u64 = 1;
        let n = unsafe { libc::write(self.fd, (&val as *const u64).cast(), 8) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::WouldBlock {
                return Ok(());
            }
            return Err(err);
        }
        Ok(())
    }

    fn as_raw_fd(&self) -> std::os::unix::io::RawFd {
        self.fd
    }

    fn wait(
        &self,
        header: &MailboxWakeHeader,
        expected_gen: u32,
        timeout: Duration,
    ) -> io::Result<()> {
        use std::sync::atomic::Ordering;
        if header.wake_gen.0.load(Ordering::Acquire) != expected_gen {
            return Ok(());
        }
        let mut pfd = libc::pollfd {
            fd: self.fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        let rc = unsafe { libc::poll(&mut pfd, 1, ms) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                return Ok(());
            }
            return Err(err);
        }
        if rc > 0 {
            let mut buf = 0u64;
            let _ = unsafe { libc::read(self.fd, (&mut buf as *mut u64).cast(), 8) };
        }
        Ok(())
    }
}

#[cfg(target_os = "linux")]
impl Drop for EventFdNotifier {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.fd);
        }
    }
}

/// Non-blocking POSIX pipe notifier (used on macOS and as a generic Unix fallback).
#[cfg(unix)]
pub struct PipeNotifier {
    read_fd: std::os::unix::io::RawFd,
    write_fd: std::os::unix::io::RawFd,
}

#[cfg(unix)]
impl PipeNotifier {
    pub fn new() -> io::Result<Self> {
        let mut fds = [0 as libc::c_int; 2];
        if unsafe { libc::pipe(fds.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        for fd in fds {
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
            if flags >= 0 {
                let _ = unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) };
            }
            let fd_flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            if fd_flags >= 0 {
                let _ = unsafe { libc::fcntl(fd, libc::F_SETFD, fd_flags | libc::FD_CLOEXEC) };
            }
        }
        Ok(Self {
            read_fd: fds[0],
            write_fd: fds[1],
        })
    }
}

#[cfg(unix)]
impl WakeNotifier for PipeNotifier {
    fn wake_one(&self, _header: &MailboxWakeHeader) -> io::Result<()> {
        let byte: u8 = 1;
        let n = unsafe { libc::write(self.write_fd, (&byte as *const u8).cast(), 1) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::WouldBlock {
                return Ok(());
            }
            return Err(err);
        }
        Ok(())
    }

    fn as_raw_fd(&self) -> std::os::unix::io::RawFd {
        self.read_fd
    }

    fn wait(
        &self,
        header: &MailboxWakeHeader,
        expected_gen: u32,
        timeout: Duration,
    ) -> io::Result<()> {
        use std::sync::atomic::Ordering;
        if header.wake_gen.0.load(Ordering::Acquire) != expected_gen {
            return Ok(());
        }
        let mut pfd = libc::pollfd {
            fd: self.read_fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
        let rc = unsafe { libc::poll(&mut pfd, 1, ms) };
        if rc < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                return Ok(());
            }
            return Err(err);
        }
        if rc > 0 {
            let mut buf = [0u8; 64];
            let _ = unsafe { libc::read(self.read_fd, buf.as_mut_ptr().cast(), buf.len()) };
        }
        Ok(())
    }
}

#[cfg(unix)]
impl Drop for PipeNotifier {
    fn drop(&mut self) {
        unsafe {
            libc::close(self.read_fd);
            libc::close(self.write_fd);
        }
    }
}

/// Windows auto-reset Named Event notifier (`CreateEventW` / `SetEvent` / `WaitForSingleObject`).
#[cfg(windows)]
pub struct NamedEventNotifier {
    handle: windows_sys::Win32::Foundation::HANDLE,
    name: String,
}

#[cfg(windows)]
unsafe impl Send for NamedEventNotifier {}
#[cfg(windows)]
unsafe impl Sync for NamedEventNotifier {}

#[cfg(windows)]
impl NamedEventNotifier {
    fn to_wide_event_name(name: &str) -> io::Result<Vec<u16>> {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;
        let bare = name.strip_prefix("Local\\").unwrap_or(name);
        if bare.is_empty()
            || bare.len() > 200
            || bare.contains('\\')
            || bare.contains('/')
            || bare.contains('\0')
            || name.starts_with("Global\\")
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid named event name: {name}"),
            ));
        }
        let prefixed = format!("Local\\{bare}");
        Ok(OsStr::new(&prefixed)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect())
    }

    /// Create or open a named auto-reset event under `Local\`.
    pub fn create(name: &str) -> io::Result<Self> {
        use windows_sys::Win32::System::Threading::CreateEventW;
        let wide = Self::to_wide_event_name(name)?;
        let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, wide.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            handle,
            name: name.to_string(),
        })
    }

    /// Open an existing named auto-reset event under `Local\`.
    pub fn open(name: &str) -> io::Result<Self> {
        use windows_sys::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW};
        const SYNCHRONIZE: u32 = 0x0010_0000;
        let wide = Self::to_wide_event_name(name)?;
        let handle = unsafe { OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZE, 0, wide.as_ptr()) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            handle,
            name: name.to_string(),
        })
    }

    /// Logical event name.
    pub fn name(&self) -> &str {
        &self.name
    }
}

#[cfg(windows)]
impl WakeNotifier for NamedEventNotifier {
    fn wake_one(&self, _header: &MailboxWakeHeader) -> io::Result<()> {
        use windows_sys::Win32::System::Threading::SetEvent;
        let ok = unsafe { SetEvent(self.handle) };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    fn wait(
        &self,
        header: &MailboxWakeHeader,
        expected_gen: u32,
        timeout: Duration,
    ) -> io::Result<()> {
        use std::sync::atomic::Ordering;
        use windows_sys::Win32::Foundation::{WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
        use windows_sys::Win32::System::Threading::WaitForSingleObject;

        if header.wake_gen.0.load(Ordering::Acquire) != expected_gen {
            return Ok(());
        }
        let ms = timeout.as_millis().min(u32::MAX as u128) as u32;
        let rc = unsafe { WaitForSingleObject(self.handle, ms) };
        match rc {
            WAIT_OBJECT_0 | WAIT_TIMEOUT => Ok(()),
            WAIT_FAILED => Err(io::Error::last_os_error()),
            other => Err(io::Error::other(format!(
                "WaitForSingleObject returned {other}"
            ))),
        }
    }
}

#[cfg(windows)]
impl Drop for NamedEventNotifier {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

/// Platform default notifier type.
#[cfg(target_os = "linux")]
pub type PlatformNotifier = EventFdNotifier;
#[cfg(all(unix, not(target_os = "linux")))]
pub type PlatformNotifier = PipeNotifier;
#[cfg(windows)]
pub type PlatformNotifier = NamedEventNotifier;

/// Construct a platform-native [`WakeNotifier`] bound to `shm_name`.
pub fn create_platform_notifier(shm_name: &str) -> io::Result<PlatformNotifier> {
    #[cfg(target_os = "linux")]
    {
        let _ = shm_name;
        EventFdNotifier::new()
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        let _ = shm_name;
        PipeNotifier::new()
    }
    #[cfg(windows)]
    {
        NamedEventNotifier::create(&format!("{shm_name}_wake"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn wake_header_is_cache_padded_256_bytes() {
        assert_eq!(std::mem::size_of::<MailboxWakeHeader>(), 256);
        assert_eq!(std::mem::align_of::<MailboxWakeHeader>(), 64);
        assert_eq!(std::mem::offset_of!(MailboxWakeHeader, state), 0);
        assert_eq!(std::mem::offset_of!(MailboxWakeHeader, prod_seq), 64);
        assert_eq!(std::mem::offset_of!(MailboxWakeHeader, cons_seq), 128);
        assert_eq!(std::mem::offset_of!(MailboxWakeHeader, wake_gen), 192);
    }

    #[test]
    fn platform_notifier_wake_and_wait_roundtrip() {
        let name = format!("boelen_wake_test_{}", std::process::id());
        let notifier = create_platform_notifier(&name).expect("create notifier");
        let header = MailboxWakeHeader {
            state: CachePadded(AtomicU32::new(WorkerState::Sleeping as u32)),
            prod_seq: CachePadded(AtomicU64::new(0)),
            cons_seq: CachePadded(AtomicU64::new(0)),
            wake_gen: CachePadded(AtomicU32::new(0)),
        };

        notifier.wake_one(&header).expect("wake_one");
        notifier
            .wait(&header, 0, Duration::from_millis(200))
            .expect("wait");

        // Generation mismatch returns immediately without blocking.
        header.wake_gen.0.store(1, Ordering::Release);
        notifier
            .wait(&header, 0, Duration::from_millis(200))
            .expect("wait gen mismatch");
    }
}
