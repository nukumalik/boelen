"""Pure Python baseline kernel for Scenario 5."""

from __future__ import annotations

import array
from collections.abc import Sequence


def dot_product(xs: array.array[float] | memoryview | Sequence[float], ys: array.array[float] | memoryview | Sequence[float]) -> float:
    acc = 0.0
    n = len(xs)
    for i in range(n):
        acc += float(xs[i]) * float(ys[i])
    return acc
