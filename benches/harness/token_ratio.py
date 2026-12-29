#!/usr/bin/env python3
"""Token efficiency ratio check (spec §11.5: <= 1.05x standard Python).

Compares exact `cl100k_base` token counts via `tiktoken` between a Boelen
source file and an equivalent standard Python implementation.
"""

from __future__ import annotations

import argparse
import pathlib
import sys

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
DEFAULT_BOELEN_FIXTURE = REPO_ROOT / "benches" / "fixtures" / "checkout_boelen.py"
DEFAULT_PYTHON_FIXTURE = REPO_ROOT / "benches" / "fixtures" / "checkout_python.py"
DEFAULT_MAX_RATIO = 1.05


def count_cl100k_tokens(text: str) -> int:
    import tiktoken  # type: ignore[import-not-found]

    enc = tiktoken.get_encoding("cl100k_base")
    return len(enc.encode(text))


def main() -> int:
    parser = argparse.ArgumentParser(
        description=(
            "Compare cl100k_base token counts between a Boelen file and an "
            "equivalent standard Python file."
        )
    )
    parser.add_argument(
        "boelen_file",
        nargs="?",
        type=pathlib.Path,
        default=DEFAULT_BOELEN_FIXTURE,
        help=f"Path to Boelen source file (default: {DEFAULT_BOELEN_FIXTURE.name})",
    )
    parser.add_argument(
        "python_file",
        nargs="?",
        type=pathlib.Path,
        default=DEFAULT_PYTHON_FIXTURE,
        help=f"Path to standard Python source file (default: {DEFAULT_PYTHON_FIXTURE.name})",
    )
    parser.add_argument(
        "--max-ratio",
        type=float,
        default=DEFAULT_MAX_RATIO,
        help=f"Maximum allowed Boelen/Python token ratio (default: {DEFAULT_MAX_RATIO})",
    )
    args = parser.parse_args()

    if args.boelen_file.resolve() == args.python_file.resolve():
        print(
            "FAIL: self-compare detected; boelen_file and python_file must be distinct files",
            file=sys.stderr,
        )
        return 2

    if not args.boelen_file.is_file():
        print(f"FAIL: boelen file not found: {args.boelen_file}", file=sys.stderr)
        return 2
    if not args.python_file.is_file():
        print(f"FAIL: python file not found: {args.python_file}", file=sys.stderr)
        return 2

    try:
        import tiktoken  # noqa: F401
    except ImportError:
        print(
            "SKIPPED: token_ratio (reason: `tiktoken` is not installed; "
            "run `pip install tiktoken` to enable exact cl100k_base measurement)"
        )
        return 0

    boelen_src = args.boelen_file.read_text(encoding="utf-8")
    python_src = args.python_file.read_text(encoding="utf-8")

    boelen_tokens = count_cl100k_tokens(boelen_src)
    python_tokens = count_cl100k_tokens(python_src)
    if python_tokens <= 0:
        print("FAIL: python fixture has 0 tokens", file=sys.stderr)
        return 2

    ratio = boelen_tokens / python_tokens
    status = "PASS" if ratio <= args.max_ratio else "FAIL"
    print(
        f"{status}: token_ratio={ratio:.4f}x "
        f"(boelen={boelen_tokens} tokens, python={python_tokens} tokens, "
        f"encoding=cl100k_base, target<={args.max_ratio:.2f}x)"
    )
    return 0 if status == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
