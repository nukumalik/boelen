# Local Toolchain Setup (Windows / Linux / macOS)

This document records the local toolchain prerequisites for developing **Boelen v0.1** (task `F0-02`).

## Core Prerequisites

1. **Rust** (`rustc` + `cargo`, latest stable — edition `2024`)
2. **Python** (CPython 3.11–3.15 for the `@py` sidecar and conformance tests)
3. **At least one C11 compiler**: `clang`, `gcc`, `cl.exe`, or `zig` (`zig cc`)
4. **`uv`** (PyPI package resolver for `boelen add`)

## Development Machine Baseline (Windows)

Verified locally on this workstation:

| Tool | Status | Detected Version |
| :--- | :--- | :--- |
| `git` | Installed | `2.56.1` |
| `rustc` / `cargo` | Installed | `1.100.1` |
| `python` | Installed | `3.15.3` |
| `uv` | Installed | `0.14.0` |
| `zig` | Installed | `0.17.1` |
| `gcc` (MinGW-W64 UCRT) | Installed | `16.2.0` |

## Installation Commands (If Missing)

### Windows (winget)

```powershell
winget install astral-sh.uv
winget install zig.zig
# Optional:
# winget install LLVM.LLVM
```

### Linux (Debian/Ubuntu)

```bash
sudo apt-get update && sudo apt-get install -y clang pkg-config
curl -LsSf https://astral.sh/uv/install.sh | sh
```

### macOS (Homebrew)

```bash
xcode-select --install
brew install uv zig
```

## Verification

```powershell
rustc --version
cargo --version
python --version
uv --version
zig version
# or: gcc --version / clang --version
```

Once the Cargo workspace is ready, run:

```powershell
cargo run -p boelen-cli -- doctor
```
