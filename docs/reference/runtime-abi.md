# C11 Runtime ABI Reference (`runtime/boelen_rt.h`)

Scope: C11 header emitted into `.boelen/build/boelen_rt.h` by `boelen build` and linked against generated C11 code (either standalone via `-DBOELEN_RT_STANDALONE` or via external declarations).

## Data Types

All structs are declared inside `extern "C"` blocks when compiled as C++.

| Struct | Fields | Purpose |
| :--- | :--- | :--- |
| `BoelenStr` | `const char* ptr; size_t len; uint32_t refcount;` | Reference-counted string header. |
| `BoelenBytes` | `uint8_t* ptr; size_t len; uint32_t refcount;` | Reference-counted byte buffer header. |
| `BoelenVecI64` | `int64_t* data; size_t len; size_t cap;` | Growable array of `int64_t`. |
| `BoelenVecF64` | `double* data; size_t len; size_t cap;` | Growable array of `double`. |
| `BoelenOptI64` | `bool is_some; int64_t value;` | Optional `int64_t`. |
| `BoelenOptF64` | `bool is_some; double value;` | Optional `double`. |
| `BoelenResultI64` | `bool is_ok; int64_t ok; int64_t err_code;` | Result carrying `int64_t` or error code. |

## Functions

### Arithmetic (Checked `i64`)

```c
int64_t boelen_i64_add_checked(int64_t a, int64_t b, bool* overflowed);
int64_t boelen_i64_sub_checked(int64_t a, int64_t b, bool* overflowed);
int64_t boelen_i64_mul_checked(int64_t a, int64_t b, bool* overflowed);
```

- Sets `*overflowed = true` (when non-null) and returns `0` on signed 64-bit overflow.
- In `BOELEN_RT_STANDALONE` mode, implemented using `__builtin_{add,sub,mul}_overflow`.
- In Rust (`crates/boelen-rt/src/ffi.rs`), exported with `#[unsafe(no_mangle)] extern "C"`.

### `BoelenVecI64` Operations

```c
BoelenVecI64 boelen_vec_i64_new(void);
void boelen_vec_i64_push(BoelenVecI64* v, int64_t val);
void boelen_vec_i64_free(BoelenVecI64* v);
```

- `boelen_vec_i64_push` grows capacity starting at `8` and doubling on reallocation.
- `boelen_vec_i64_free` releases `data` and zeroes `data`, `len`, and `cap`.

### Standalone-Only Print Helpers (`#ifdef BOELEN_RT_STANDALONE`)

```c
static inline void boelen_print_bool(bool b);
static inline void boelen_print_float(double x);
```

- `boelen_print_bool` prints `True` or `False`.
- `boelen_print_float` formats with `%.15g` and appends `.0` if no decimal point or exponent is present.

> [!NOTE]
> `boelen-codegen-c::toolchain::compile_c_to_binary` currently compiles with `-DBOELEN_RT_STANDALONE`, so generated binaries use the inline C implementations rather than linking `libboelen_rt.a`. `boelen_print_bool` and `boelen_print_float` are not exported from `boelen-rt/src/ffi.rs`.

## Related Documentation

- [`boelen-rt` Crate Reference](./crates/boelen-rt.md)
- [`boelen-codegen-c` Crate Reference](./crates/boelen-codegen-c.md)
