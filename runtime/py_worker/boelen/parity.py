"""CI parity checker & pytest plugin (`pytest --boelen-parity`).

Compares `@py` reference output against `@native` output for return values,
types, and exceptions (with explicit ``rel_tol`` support for floating-point values).
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Any, Callable


@dataclass(frozen=True)
class ParityDiff:
    fn_name: str
    args_repr: str
    reason: str
    py_value: Any
    native_value: Any


def values_equal(py_val: Any, native_val: Any, *, rel_tol: float = 1e-9, abs_tol: float = 0.0) -> bool:
    """Compare `@py` and `@native` values strictly (including bool vs int distinction)."""
    if type(py_val) is bool or type(native_val) is bool:
        return type(py_val) is type(native_val) and py_val == native_val
    if isinstance(py_val, float) or isinstance(native_val, float):
        if isinstance(py_val, (int, float)) and isinstance(native_val, (int, float)):
            if math.isnan(py_val) and math.isnan(native_val):
                return True
            return math.isclose(float(py_val), float(native_val), rel_tol=rel_tol, abs_tol=abs_tol)
        return False
    if type(py_val) is not type(native_val):
        return False
    if isinstance(py_val, (list, tuple)):
        return len(py_val) == len(native_val) and all(
            values_equal(a, b, rel_tol=rel_tol, abs_tol=abs_tol)
            for a, b in zip(py_val, native_val)
        )
    if isinstance(py_val, dict):
        return py_val.keys() == native_val.keys() and all(
            values_equal(py_val[k], native_val[k], rel_tol=rel_tol, abs_tol=abs_tol)
            for k in py_val
        )
    return py_val == native_val


def assert_parity(
    py_fn: Callable[..., Any],
    native_fn: Callable[..., Any],
    cases: list[tuple[tuple[Any, ...], dict[str, Any]]],
    *,
    rel_tol: float = 1e-9,
    abs_tol: float = 0.0,
) -> list[ParityDiff]:
    """Run ``cases`` against both ``py_fn`` and ``native_fn`` and return any diffs."""
    diffs: list[ParityDiff] = []
    for args, kwargs in cases:
        py_exc: BaseException | None = None
        nat_exc: BaseException | None = None
        py_val: Any = None
        nat_val: Any = None

        try:
            py_val = py_fn(*args, **kwargs)
        except BaseException as exc:  # noqa: BLE001
            py_exc = exc

        try:
            nat_val = native_fn(*args, **kwargs)
        except BaseException as exc:  # noqa: BLE001
            nat_exc = exc

        if py_exc is not None or nat_exc is not None:
            if type(py_exc) is not type(nat_exc):
                diffs.append(
                    ParityDiff(
                        fn_name=py_fn.__name__,
                        args_repr=f"args={args!r}, kwargs={kwargs!r}",
                        reason="exception_mismatch",
                        py_value=repr(py_exc),
                        native_value=repr(nat_exc),
                    )
                )
            continue

        if not values_equal(py_val, nat_val, rel_tol=rel_tol, abs_tol=abs_tol):
            diffs.append(
                ParityDiff(
                    fn_name=py_fn.__name__,
                    args_repr=f"args={args!r}, kwargs={kwargs!r}",
                    reason="value_mismatch",
                    py_value=py_val,
                    native_value=nat_val,
                )
            )
    return diffs


# --- pytest plugin hooks (`pytest --boelen-parity`) ---


def pytest_addoption(parser: Any) -> None:
    group = parser.getgroup("boelen-parity")
    group.addoption(
        "--boelen-parity",
        action="store_true",
        default=False,
        help="Verify semantic parity between @py and @native functions.",
    )
    group.addoption(
        "--boelen-parity-rel-tol",
        action="store",
        type=float,
        default=1e-9,
        help="Relative tolerance for float parity comparisons (default: 1e-9).",
    )


def pytest_configure(config: Any) -> None:
    if config.getoption("--boelen-parity", default=False):
        config.addinivalue_line(
            "markers", "boelen_parity: compare @py vs @native outputs in CI"
        )
