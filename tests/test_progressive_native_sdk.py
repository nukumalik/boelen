"""Unit tests for Boelen Progressive `@native` Adoption Python SDK helpers."""

from __future__ import annotations

import array
import decimal
import sys
import unittest
import warnings
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "runtime" / "py_worker"))

from boelen.native import (  # noqa: E402
    I64_MAX,
    extract_double_buffer,
    native,
    source_digest,
)
from boelen.parity import assert_parity  # noqa: E402
from boelen.responses import BoelenJSONResponse  # noqa: E402


class TestProgressiveNativeSDK(unittest.TestCase):
    def test_boelen_json_response_compact_and_strict(self) -> None:
        resp = BoelenJSONResponse({"ok": True, "count": 3})
        self.assertEqual(resp.status_code, 200)
        self.assertEqual(resp.headers["content-type"], "application/json")
        self.assertEqual(resp.body, b'{"ok":true,"count":3}')
        self.assertIn(resp.backend, {"orjson", "stdlib"})

    def test_native_noop_outside_boelen(self) -> None:
        @native(in_process=True, on_overflow="fallback", release_gil=True)
        def add(a: int, b: int) -> int:
            return a + b

        self.assertEqual(add(2, 3), 5)
        self.assertTrue(getattr(add, "__boelen_native__"))

    def test_native_guards_bool_none_decimal_overflow_and_stale_hash(self) -> None:
        calls: list[str] = []

        def fake_c_impl(x: int, y: int) -> int:
            calls.append("native")
            return x + y

        @native(in_process=True, on_overflow="fallback", native_impl=fake_c_impl)
        def add_i64(x: int, y: int) -> int:
            calls.append("py")
            return x + y

        self.assertEqual(add_i64(10, 20), 30)
        self.assertEqual(calls, ["native"])

        calls.clear()
        self.assertEqual(add_i64(True, 1), 2)
        self.assertEqual(calls, ["py"])

        calls.clear()
        self.assertEqual(add_i64(decimal.Decimal("1.5"), decimal.Decimal("2.5")), decimal.Decimal("4.0"))
        self.assertEqual(calls, ["py"])

        calls.clear()
        self.assertEqual(add_i64(I64_MAX + 1, 1), I64_MAX + 2)
        self.assertEqual(calls, ["py"])

        # None triggers fallback rather than crashing C-ABI
        @native(in_process=True, on_overflow="fallback", native_impl=lambda x: -1)
        def echo_or_zero(x: int) -> int:
            return 0 if x is None else x

        self.assertEqual(echo_or_zero(None), 0)

        # Stale source hash triggers warning + fallback to @py
        @native(
            in_process=True,
            on_overflow="fallback",
            native_impl=lambda x: -999,
            expected_source_hash="0000000000000000",
        )
        def guarded(x: int) -> int:
            return x * 2

        with warnings.catch_warnings(record=True) as caught:
            warnings.simplefilter("always")
            self.assertEqual(guarded(7), 14)
        self.assertTrue(any("stale native binary" in str(w.message) for w in caught))
        self.assertEqual(len(source_digest(guarded)), 16)

    def test_extract_double_buffer_zero_copy_and_list(self) -> None:
        arr = array.array("d", [1.0, 2.0, 3.0])
        _, n, zero_copy = extract_double_buffer(arr)
        self.assertEqual(n, 3)
        self.assertTrue(zero_copy)

        mv = memoryview(arr)
        _, n2, zero_copy2 = extract_double_buffer(mv)
        self.assertEqual(n2, 3)
        self.assertTrue(zero_copy2)

        _, n3, zero_copy3 = extract_double_buffer([1.0, 2.0, 3.0])
        self.assertEqual(n3, 3)
        self.assertFalse(zero_copy3)

        with self.assertRaises(TypeError):
            extract_double_buffer([1.0, True, 3.0])

    def test_assert_parity_detects_mismatch_and_float_tol(self) -> None:
        diffs = assert_parity(
            lambda x: x + 1e-12,
            lambda x: x,
            [((1.0,), {})],
            rel_tol=1e-9,
        )
        self.assertEqual(diffs, [])

        bad = assert_parity(
            lambda x: True,
            lambda x: 1,
            [((0,), {})],
        )
        self.assertEqual(len(bad), 1)
        self.assertEqual(bad[0].reason, "value_mismatch")


if __name__ == "__main__":
    unittest.main()
