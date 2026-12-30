"""Build helper for the Cython S5 kernel."""

from __future__ import annotations

from setuptools import setup

try:
    from Cython.Build import cythonize  # type: ignore[import-not-found]
except ImportError as exc:
    raise SystemExit("Cython is not installed (pip install cython setuptools)") from exc

setup(
    name="kernel_cython",
    ext_modules=cythonize("kernel_cython.pyx", compiler_directives={"language_level": "3"}),
)
