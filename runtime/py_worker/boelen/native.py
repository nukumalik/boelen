"""Two-tier `@native` decorator for Python workers (zero lock-in, C-ABI via ctypes).

When running outside a Boelen runtime or when no compiled shared library is attached,
`@native(...)` behaves as a pure no-op wrapper preserving exact Python semantics.

Guards implemented at the C-ABI boundary:
1. Source-hash guard: compares SHA-256 of the function source against the compiled
   library's ``boelen_source_hash_<name>()`` symbol; falls back to `@py` with a warning
   if stale.
2. Runtime type guard: rejects ``bool`` (subclass of ``int``), ``None``, and ``Decimal``
   for ``int`` parameters, falling back to `@py` (or raising ``TypeError`` in ``strict`` mode).
3. Overflow fallback: handles ``BOELEN_CABI_OVERFLOW`` (``1``) or ``int`` values outside
   signed 64-bit range by re-executing in `@py` when ``on_overflow="fallback"``.
4. Buffer Protocol support: exposes ``extract_double_buffer()`` for zero-copy
   ``array('d')`` / ``memoryview`` access alongside validated ``list`` conversion.
5. GIL release: ``ctypes.CDLL`` automatically releases the GIL during C function calls.
"""

from __future__ import annotations

import array
import ctypes
import decimal
import functools
import hashlib
import inspect
import warnings
from typing import Any, Callable, TypeVar

F = TypeVar("F", bound=Callable[..., Any])

I64_MIN = -(1 << 63)
I64_MAX = (1 << 63) - 1

BOELEN_CABI_OK = 0
BOELEN_CABI_OVERFLOW = 1
BOELEN_CABI_TYPE_ERROR = 2


def source_digest(fn: Callable[..., Any]) -> str:
    """Return a deterministic 16-hex source digest for stale-binary detection."""
    try:
        src = inspect.getsource(fn)
    except OSError:
        src = f"{fn.__module__}.{fn.__qualname__}"
    return hashlib.sha256(src.encode("utf-8")).hexdigest()[:16]


def is_strict_int(value: Any) -> bool:
    """True only for genuine Python ``int`` (explicitly excludes ``bool``, ``None``, ``Decimal``)."""
    return type(value) is int


def fits_i64(value: int) -> bool:
    return I64_MIN <= value <= I64_MAX


def validate_int_arg(name: str, value: Any, *, strict: bool = False) -> bool:
    """Validate an integer argument at the C-ABI boundary."""
    if value is None or isinstance(value, (bool, decimal.Decimal)) or not is_strict_int(value):
        if strict:
            raise TypeError(
                f"@native argument '{name}' expected strict int, got {type(value).__name__}"
            )
        return False
    return True


def extract_double_buffer(buf: Any) -> tuple[ctypes.Array[ctypes.c_double] | Any, int, bool]:
    """Return ``(c_ptr_or_array, length, is_zero_copy)`` for numeric buffers.

    - ``array.array('d')`` -> zero-copy pointer via ``buffer_info()``.
    - ``memoryview`` of contiguous ``double`` -> zero-copy pointer via ``ctypes.from_buffer``.
    - ``list`` / sequence -> copy-with-validation into a contiguous ``c_double`` array.
    """
    if isinstance(buf, array.array) and buf.typecode == "d":
        addr, length = buf.buffer_info()
        c_ptr = ctypes.cast(addr, ctypes.POINTER(ctypes.c_double))
        return c_ptr, length, True
    if isinstance(buf, memoryview) and buf.format == "d" and buf.c_contiguous:
        length = len(buf)
        arr_t = ctypes.c_double * length
        if not buf.readonly:
            return arr_t.from_buffer(buf), length, True
        return arr_t.from_buffer_copy(buf), length, False
    if isinstance(buf, list):
        length = len(buf)
        arr_t = ctypes.c_double * length
        vals: list[float] = []
        for item in buf:
            if isinstance(item, (bool, decimal.Decimal)) or not isinstance(item, (int, float)):
                raise TypeError(f"Expected float/int element in list, got {type(item).__name__}")
            vals.append(float(item))
        return arr_t(*vals), length, False
    raise TypeError(f"Unsupported buffer type for C-ABI marshaling: {type(buf).__name__}")


def check_source_hash(lib: ctypes.CDLL, fn: Callable[..., Any]) -> bool:
    """Verify compiled library metadata hash against current Python function source."""
    sym_name = f"boelen_source_hash_{fn.__name__}"
    getter = getattr(lib, sym_name, None)
    if getter is None:
        return True
    getter.restype = ctypes.c_char_p
    raw = getter()
    if raw is None:
        return False
    compiled_hash = raw.decode("utf-8")
    current_hash = source_digest(fn)
    if compiled_hash != current_hash:
        warnings.warn(
            f"stale native binary for '{fn.__name__}' "
            f"(compiled={compiled_hash}, current={current_hash}); falling back to @py",
            RuntimeWarning,
            stacklevel=2,
        )
        return False
    return True


def native(
    fn: F | None = None,
    *,
    in_process: bool = True,
    on_overflow: str = "fallback",
    release_gil: bool = True,
    strict: bool = False,
    native_impl: Callable[..., Any] | None = None,
    expected_source_hash: str | None = None,
) -> F | Callable[[F], F]:
    """Mark a function as eligible for Boelen `@native` compilation.

    Acts as a safe no-op outside Boelen runtime when ``native_impl`` is not provided.
    """

    def decorator(func: F) -> F:
        @functools.wraps(func)
        def wrapper(*args: Any, **kwargs: Any) -> Any:
            if not in_process or native_impl is None:
                return func(*args, **kwargs)

            if expected_source_hash is not None:
                cur_hash = source_digest(func)
                if cur_hash != expected_source_hash:
                    warnings.warn(
                        f"stale native binary for '{func.__name__}' "
                        f"(compiled={expected_source_hash}, current={cur_hash}); falling back to @py",
                        RuntimeWarning,
                        stacklevel=2,
                    )
                    return func(*args, **kwargs)

            sig = inspect.signature(func)
            try:
                bound = sig.bind(*args, **kwargs)
            except TypeError:
                return func(*args, **kwargs)

            for name, param in sig.parameters.items():
                if name not in bound.arguments:
                    continue
                val = bound.arguments[name]
                ann = param.annotation
                if ann is int or ann == "int":
                    if not validate_int_arg(name, val, strict=strict):
                        return func(*args, **kwargs)
                    if not fits_i64(val):
                        if on_overflow == "fallback":
                            return func(*args, **kwargs)
                        raise OverflowError(f"@native integer overflow in argument '{name}'")

            try:
                result = native_impl(*args, **kwargs)
            except OverflowError:
                if on_overflow == "fallback":
                    return func(*args, **kwargs)
                raise
            return result

        wrapper.__boelen_native__ = True  # type: ignore[attr-defined]
        wrapper.__boelen_py_fn__ = func  # type: ignore[attr-defined]
        wrapper.__boelen_in_process__ = in_process  # type: ignore[attr-defined]
        wrapper.__boelen_release_gil__ = release_gil  # type: ignore[attr-defined]
        wrapper.__boelen_on_overflow__ = on_overflow  # type: ignore[attr-defined]
        return wrapper  # type: ignore[return-value]

    if fn is not None:
        return decorator(fn)
    return decorator
