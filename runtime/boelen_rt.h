#ifndef BOELEN_RT_H
#define BOELEN_RT_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Ownership contract for BoelenStr / BoelenBytes:
 *   - refcount == 0: borrowed immutable view; caller must NOT free or mutate `ptr`.
 *   - refcount > 0:  heap-allocated buffer owned cooperatively via retain/release.
 */
typedef struct {
    const char* ptr;
    size_t len;
    uint32_t refcount;
} BoelenStr;

typedef struct {
    uint8_t* ptr;
    size_t len;
    uint32_t refcount;
} BoelenBytes;

typedef struct {
    int64_t* data;
    size_t len;
    size_t cap;
} BoelenVecI64;

typedef struct {
    double* data;
    size_t len;
    size_t cap;
} BoelenVecF64;

typedef struct {
    bool is_some;
    int64_t value;
} BoelenOptI64;

typedef struct {
    bool is_some;
    double value;
} BoelenOptF64;

typedef struct {
    bool is_ok;
    int64_t ok;
    int64_t err_code;
} BoelenResultI64;

#ifdef BOELEN_RT_STANDALONE

static inline int64_t boelen_i64_add_checked(int64_t a, int64_t b, bool* overflowed) {
    int64_t res = 0;
    if (__builtin_add_overflow(a, b, &res)) {
        if (overflowed) *overflowed = true;
        return 0;
    }
    if (overflowed) *overflowed = false;
    return res;
}

static inline int64_t boelen_i64_sub_checked(int64_t a, int64_t b, bool* overflowed) {
    int64_t res = 0;
    if (__builtin_sub_overflow(a, b, &res)) {
        if (overflowed) *overflowed = true;
        return 0;
    }
    if (overflowed) *overflowed = false;
    return res;
}

static inline int64_t boelen_i64_mul_checked(int64_t a, int64_t b, bool* overflowed) {
    int64_t res = 0;
    if (__builtin_mul_overflow(a, b, &res)) {
        if (overflowed) *overflowed = true;
        return 0;
    }
    if (overflowed) *overflowed = false;
    return res;
}

static inline BoelenVecI64 boelen_vec_i64_new(void) {
    BoelenVecI64 v = { NULL, 0, 0 };
    return v;
}

static inline void boelen_vec_i64_push(BoelenVecI64* v, int64_t val) {
    if (!v) return;
    if (v->len == v->cap) {
        size_t new_cap = v->cap == 0 ? 8 : v->cap * 2;
        if (new_cap <= v->cap || new_cap > SIZE_MAX / sizeof(int64_t)) {
            abort();
        }
        int64_t* next = (int64_t*)realloc(v->data, new_cap * sizeof(int64_t));
        if (!next) {
            abort();
        }
        v->data = next;
        v->cap = new_cap;
    }
    v->data[v->len++] = val;
}

static inline void boelen_vec_i64_free(BoelenVecI64* v) {
    if (!v) return;
    free(v->data);
    v->data = NULL;
    v->len = 0;
    v->cap = 0;
}

static inline void boelen_print_bool(bool b) {
    printf("%s", b ? "True" : "False");
}

static inline void boelen_print_float(double x) {
    char buf[64];
    snprintf(buf, sizeof(buf), "%.15g", x);
    if (!strchr(buf, '.') && !strchr(buf, 'e') && !strchr(buf, 'E')) {
        printf("%s.0", buf);
    } else {
        printf("%s", buf);
    }
}

#else

int64_t boelen_i64_add_checked(int64_t a, int64_t b, bool* overflowed);
int64_t boelen_i64_sub_checked(int64_t a, int64_t b, bool* overflowed);
int64_t boelen_i64_mul_checked(int64_t a, int64_t b, bool* overflowed);
BoelenVecI64 boelen_vec_i64_new(void);
void boelen_vec_i64_push(BoelenVecI64* v, int64_t val);
void boelen_vec_i64_free(BoelenVecI64* v);
void boelen_print_bool(bool b);
void boelen_print_float(double x);

#endif

#ifdef __cplusplus
}
#endif

#endif /* BOELEN_RT_H */
