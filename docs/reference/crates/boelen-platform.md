# `boelen-platform`

Cross-platform OS abstraction layer (`OsPlatform`) isolating direct POSIX and Windows syscalls for shared memory, worker supervision, and sandbox policies.

- **Crate path:** `crates/boelen-platform/`
- **Dependencies:** `thiserror`; Unix: `libc`; Windows: `windows-sys`

## Modules

| Module | Purpose |
| :--- | :--- |
| `src/lib.rs` | `OsPlatform` trait, `PlatformError`, `current_platform()`, re-exports |
| `src/shm.rs` | `ShmError` and bounds-checked `ShmRegion` wrapper |
| `src/supervisor.rs` | `WorkerHandle`, `WorkerStatus`, `SupervisorError`, `WorkerSupervisor` trait, `StubSupervisor` |
| `src/sandbox/mod.rs` | `SandboxCapability`, `SandboxConfig`, `SandboxAction`, `SandboxPolicy` trait, `StubSandboxPolicy` |
| `src/sandbox/linux.rs` | `describe_profile` metadata formatter for Linux `seccomp` + Landlock |
| `src/sandbox/macos.rs` | `describe_profile` metadata formatter for macOS Seatbelt |
| `src/sandbox/windows.rs` | `describe_profile` metadata formatter for Windows Job Objects + Restricted Token |
| `src/unix.rs` | `UnixPlatform` and `UnixShm` (`shm_open`/`ftruncate`/`mmap`/`munmap`/`shm_unlink`) |
| `src/windows.rs` | `WindowsPlatform` and `WindowsShm` (`CreateFileMappingW`/`OpenFileMappingW`/`MapViewOfFile`) |

## Key Public API

- `current_platform() -> &'static dyn OsPlatform`
- `OsPlatform`: `os_name`, `create_shm`, `open_shm`, `sandbox_capability`, `supervisor`, `sandbox`
- `ShmRegion`: `create(name, size)`, `open(name, size)`, `name`, `len`, `is_empty`, `read_at(offset, dst)`, `write_at(offset, src)`
- `WorkerSupervisor`: `status(handle)`, `kill(handle)`
- `SandboxPolicy`: `capability`, `validate(config)`, `check_action(config, action)`
- `sandbox::{linux, macos, windows}::describe_profile(config) -> String`

## Current Limitations & OS Caveats

- `ShmRegion` is **implemented** on both Unix and Windows with bounds checking and `Drop` cleanup.
  - On Unix, `UnixShm::create` prefixes `/` if missing, unlinks and retries on `EEXIST`, and calls `shm_unlink` on `Drop` only when `owner: true`.
  - On Windows, `WindowsShm` prefixes `Local\` unless `Local\` or `Global\` is already present; `OpenFileMappingW` relies on the caller supplying the exact backing size.
- `WorkerSupervisor` uses `StubSupervisor` on all platforms (`status` and `kill` return `Err(SupervisorError::NotImplemented)`).
- `SandboxPolicy` uses `StubSandboxPolicy` (`validate` returns `Ok(())`). `check_action` enforces in-process checks for `Eval`, `NetworkConnect`, `FsWrite`, and `Exec`, but does not check `fs_read`.
- Kernel-level enforcement (`seccomp`/Landlock, Seatbelt, Job Objects/Restricted Token) is not implemented yet; `sandbox/{linux,macos,windows}.rs` only format descriptive profile strings.
