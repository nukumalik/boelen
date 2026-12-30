"""mypyc compute kernel for Scenario 5.

Compile with:
    mypyc kernel_mypyc.py
"""

from __future__ import annotations

import array


def dot_product_list(xs: list[float], ys: list[float]) -> float:
    acc: float = 0.0
    n: int = len(xs)
    i: int = 0
    while i < n:
        acc += xs[i] * ys[i]
        i += 1
    return acc


def dot_product_array(xs: array.array[float], ys: array.array[float]) -> float:
    acc: float = 0.0
    n: int = len(xs)
    i: int = 0
    while i < n:
        acc += xs[i] * ys[i]
        i += 1
    return acc
