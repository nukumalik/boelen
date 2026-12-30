"""Boelen Hybrid (Strangler-Fig) fixture for Scenario 2 (`0% -> 20% -> 50% -> 80%`).

Traffic routing ratio is controlled by `NATIVE_TRAFFIC_RATIO` in
`benches/workloads/s2_mixed_amdahl.js` (NOT by number of route definitions).
"""

from __future__ import annotations

import sys
from pathlib import Path

# Reuse identical runtime SDK helpers when available.
REPO_ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(REPO_ROOT / "runtime" / "py_worker"))

from boelen.native import native  # type: ignore[import-not-found]


@native(in_process=True, release_gil=True)
def calc_total(price: float, qty: int, discount_pct: float) -> float:
    return price * qty * (1.0 - discount_pct / 100.0)


def py_hello_payload() -> dict[str, str]:
    return {"tier": "py", "message": "hello"}


def native_hello_payload() -> dict[str, str]:
    return {"tier": "native", "message": "hello"}
