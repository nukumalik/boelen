/*
 * Boelen `@native(in_process=True, release_gil=True)` C11 compute kernel (S5).
 *
 * Called via `ctypes.CDLL` (which automatically releases the Python GIL during C calls)
 * and `boelen.native.extract_double_buffer()` (zero-copy for `array('d')`/`memoryview`,
 * validated copy for `list[float]`).
 */

#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32)
#define BOELEN_EXPORT __declspec(dllexport)
#else
#define BOELEN_EXPORT __attribute__((visibility("default")))
#endif

BOELEN_EXPORT double boelen_dot_f64(const double* xs, const double* ys, int64_t n) {
    double acc0 = 0.0;
    double acc1 = 0.0;
    double acc2 = 0.0;
    double acc3 = 0.0;
    int64_t i = 0;

    for (; i + 3 < n; i += 4) {
        acc0 += xs[i] * ys[i];
        acc1 += xs[i + 1] * ys[i + 1];
        acc2 += xs[i + 2] * ys[i + 2];
        acc3 += xs[i + 3] * ys[i + 3];
    }
    double acc = (acc0 + acc1) + (acc2 + acc3);
    for (; i < n; i++) {
        acc += xs[i] * ys[i];
    }
    return acc;
}
