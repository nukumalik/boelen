"""Approximate token efficiency ratio check (spec §11.5: <= 1.05x standard Python)."""

import argparse
import pathlib
import sys


def approx_tokens(text: str) -> int:
    return len(text.encode("utf-8")) // 4 + 1


def measure_ratio(boelen_src: str, python_src: str) -> float:
    return approx_tokens(boelen_src) / max(1, approx_tokens(python_src))


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Compare approximate token counts between a Boelen file and a Python file."
    )
    parser.add_argument("boelen_file", type=pathlib.Path)
    parser.add_argument("python_file", type=pathlib.Path)
    args = parser.parse_args()

    boelen_src = args.boelen_file.read_text(encoding="utf-8")
    python_src = args.python_file.read_text(encoding="utf-8")
    ratio = measure_ratio(boelen_src, python_src)
    print(f"token_ratio={ratio:.3f} (approx len/4 heuristic, not cl100k_base)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
