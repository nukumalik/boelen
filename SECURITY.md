# Security Policy

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues.

Use **GitHub Private Vulnerability Reporting** (Security tab -> *Report a vulnerability*) so maintainers can investigate, coordinate a fix, and prepare an advisory privately.

When reporting an issue, please include:
- A clear description of the vulnerability and its impact
- Steps to reproduce or a minimal proof of concept
- Affected crate(s), CLI command, or ABI surface
- Your OS, architecture, and compiler/runtime versions

## Scope

Security-sensitive areas in Boelen include:
- Shared-memory (`SHM`) IPC bounds and frame parsing (`boelen-platform`, `boelen-pybridge`)
- Path traversal and filename validation in project loading and builds (`boelen-cli`, `boelen-pkg`)
- Sandbox enforcement gates and `.boelen/types.lock` validation (`boelen-manifest`, `boelen-platform`)
- C-ABI memory safety and ownership contracts (`boelen-rt`, `runtime/boelen_rt.h`)

## Supported Versions

Boelen is currently in pre-1.0 development (`0.1.x`). Security fixes are applied to the latest `main` branch.
