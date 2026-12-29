#!/usr/bin/env python3
"""Deterministic release binary size check for Boelen `@native` apps (spec §11.5).

Verifies that a stripped `--release` `@native` binary built with `boelen build --release`
is strictly smaller than 20 MB, and also reports the size of the `boelen` CLI binary.
"""

from __future__ import annotations

import argparse
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

LIMIT_BYTES = 20 * 1024 * 1024  # 20 MB
REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]


def find_c11_compiler() -> str | None:
    for name in ("clang", "gcc", "zig"):
        path = shutil.which(name)
        if path:
            return path
    return None


def fmt_mb(num_bytes: int) -> str:
    return f"{num_bytes / (1024.0 * 1024.0):.2f} MB"


def maybe_strip(binary: pathlib.Path) -> tuple[bool, str]:
    strip_tool = shutil.which("strip")
    if not strip_tool:
        return False, "strip not available"
    res = subprocess.run(
        [strip_tool, str(binary)],
        capture_output=True,
        text=True,
        check=False,
    )
    if res.returncode == 0:
        return True, f"stripped with {strip_tool}"
    return False, f"strip failed: {res.stderr.strip()}"


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Verify Boelen @native --release stripped binary size is < 20 MB."
    )
    parser.add_argument(
        "--max-mb",
        type=float,
        default=20.0,
        help="Maximum allowed @native binary size in MB (default: 20.0)",
    )
    args = parser.parse_args()
    max_bytes = int(args.max_mb * 1024 * 1024)

    compiler = find_c11_compiler()
    if not compiler:
        print(
            "SKIPPED: binary_size (reason: no C11 compiler found on PATH "
            "[checked: clang, gcc, zig]; required to build @native binary)"
        )
        return 0

    exe_suffix = ".exe" if os.name == "nt" else ""
    boelen_cli = REPO_ROOT / "target" / "release" / f"boelen{exe_suffix}"
    if not boelen_cli.is_file():
        print("Building boelen CLI (--release)...")
        build_cli = subprocess.run(
            ["cargo", "build", "--release", "-p", "boelen-cli"],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        if build_cli.returncode != 0:
            print(f"FAIL: cargo build --release failed:\n{build_cli.stderr}", file=sys.stderr)
            return 1

    cli_size = boelen_cli.stat().st_size
    print(f"INFO: boelen CLI (--release) size = {fmt_mb(cli_size)} ({cli_size} bytes)")

    with tempfile.TemporaryDirectory(prefix="boelen_binsize_") as tmp:
        tmp_path = pathlib.Path(tmp)
        proj_name = "binsize_app"
        init_res = subprocess.run(
            [str(boelen_cli), "init", proj_name],
            cwd=tmp_path,
            capture_output=True,
            text=True,
            check=False,
        )
        if init_res.returncode != 0:
            print(f"FAIL: boelen init failed:\n{init_res.stderr}", file=sys.stderr)
            return 1

        proj_dir = tmp_path / proj_name
        build_res = subprocess.run(
            [str(boelen_cli), "build", "--release"],
            cwd=proj_dir,
            capture_output=True,
            text=True,
            check=False,
        )
        if build_res.returncode != 0:
            print(
                f"FAIL: boelen build --release failed:\n{build_res.stderr}",
                file=sys.stderr,
            )
            return 1

        app_bin = proj_dir / "dist" / f"{proj_name}{exe_suffix}"
        if not app_bin.is_file():
            app_bin = proj_dir / "dist" / "core" / f"{proj_name}{exe_suffix}"
        if not app_bin.is_file():
            print(f"FAIL: expected @native binary not found under {proj_dir / 'dist'}", file=sys.stderr)
            return 1

        raw_size = app_bin.stat().st_size
        stripped, strip_note = maybe_strip(app_bin)
        final_size = app_bin.stat().st_size
        status = "PASS" if final_size < max_bytes else "FAIL"
        print(
            f"{status}: native_binary_size={fmt_mb(final_size)} "
            f"({final_size} bytes, raw={fmt_mb(raw_size)}, "
            f"stripped={stripped}, note={strip_note}, "
            f"compiler={compiler}, target<{args.max_mb:.2f} MB)"
        )
        return 0 if status == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
