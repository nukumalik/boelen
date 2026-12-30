# cython: language_level=3, boundscheck=False, wraparound=False, cdivision=True
"""Cython compute kernel for Scenario 5 (with `nogil` typed memoryview path)."""

from __future__ import annotations

import array


def dot_product_buffer(double[::1] xs, double[::1] ys) -> float:
    cdef Py_ssize_t n = xs.shape[0]
    cdef Py_ssize_t i
    cdef double acc = 0.0
    with nogil:
        for i in range(n):
            acc += xs[i] * ys[i]
    return acc


def dot_product_list(list xs, list ys) -> float:
    cdef Py_ssize_t n = len(xs)
    cdef Py_ssize_t i
    cdef double acc = 0.0
    for i in range(n):
        acc += <double>xs[i] * <double>ys[i]
    return acc


def dot_product(xs, ys) -> float:
    if isinstance(xs, (array.array, memoryview)) and isinstance(ys, (array.array, memoryview)):
        return dot_product_buffer(xs, ys)
    return dot_product_list(list(xs), list(ys))
