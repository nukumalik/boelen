//! In-process C-ABI shared-library wrapper emitter (Progressive `@native` Adoption, Tahap B).
//!
//! Generates C11 code that:
//! - Exports `boelen_source_hash_<fn>()` for stale binary detection.
//! - Uses checked `i64` arithmetic returning `BOELEN_CABI_OVERFLOW` (`1`) on overflow.
//! - Operates directly on contiguous `double*` / `int64_t*` buffers (Python Buffer Protocol
//!   `array('d')` / `memoryview` zero-copy via `ctypes`).

use std::fmt::Write as _;

/// Compute a stable FNV-1a 64-bit hex digest of normalized source text for source-hash guard.
pub fn fn_source_hash(source: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in source.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Specification for an exported in-process C-ABI wrapper function.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CAbiExportSpec {
    pub fn_name: String,
    pub source_hash: String,
}

/// Emit a portable C11 shared-library source file with checked `i64` helpers and a
/// `boelen_source_hash_<fn>` metadata symbol for runtime staleness verification.
pub fn emit_shared_lib_header(exports: &[CAbiExportSpec]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "#include <stdint.h>");
    let _ = writeln!(out, "#include <stddef.h>");
    let _ = writeln!(out);
    let _ = writeln!(out, "#if defined(_WIN32)");
    let _ = writeln!(out, "#define BOELEN_EXPORT __declspec(dllexport)");
    let _ = writeln!(out, "#else");
    let _ = writeln!(
        out,
        "#define BOELEN_EXPORT __attribute__((visibility(\"default\")))"
    );
    let _ = writeln!(out, "#endif");
    let _ = writeln!(out);
    let _ = writeln!(out, "#define BOELEN_CABI_OK 0");
    let _ = writeln!(out, "#define BOELEN_CABI_OVERFLOW 1");
    let _ = writeln!(out, "#define BOELEN_CABI_TYPE_ERROR 2");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "static inline int boelen_checked_add_i64(int64_t a, int64_t b, int64_t* out) {{"
    );
    let _ = writeln!(out, "#if defined(__GNUC__) || defined(__clang__)");
    let _ = writeln!(
        out,
        "    return __builtin_add_overflow(a, b, out) ? BOELEN_CABI_OVERFLOW : BOELEN_CABI_OK;"
    );
    let _ = writeln!(out, "#else");
    let _ = writeln!(
        out,
        "    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b)) return BOELEN_CABI_OVERFLOW;"
    );
    let _ = writeln!(out, "    *out = a + b; return BOELEN_CABI_OK;");
    let _ = writeln!(out, "#endif");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "static inline int boelen_checked_mul_i64(int64_t a, int64_t b, int64_t* out) {{"
    );
    let _ = writeln!(out, "#if defined(__GNUC__) || defined(__clang__)");
    let _ = writeln!(
        out,
        "    return __builtin_mul_overflow(a, b, out) ? BOELEN_CABI_OVERFLOW : BOELEN_CABI_OK;"
    );
    let _ = writeln!(out, "#else");
    let _ = writeln!(
        out,
        "    if (a == 0 || b == 0) {{ *out = 0; return BOELEN_CABI_OK; }}"
    );
    let _ = writeln!(
        out,
        "    if (a == -1 && b == INT64_MIN) return BOELEN_CABI_OVERFLOW;"
    );
    let _ = writeln!(
        out,
        "    if (b == -1 && a == INT64_MIN) return BOELEN_CABI_OVERFLOW;"
    );
    let _ = writeln!(out, "    int64_t r = a * b;");
    let _ = writeln!(out, "    if (r / a != b) return BOELEN_CABI_OVERFLOW;");
    let _ = writeln!(out, "    *out = r; return BOELEN_CABI_OK;");
    let _ = writeln!(out, "#endif");
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);

    for exp in exports {
        let _ = writeln!(
            out,
            "BOELEN_EXPORT const char* boelen_source_hash_{}(void) {{ return \"{}\"; }}",
            exp.fn_name, exp.source_hash
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_export_macros_checked_math_and_source_hash() {
        let hash = fn_source_hash("def score(x): return x + 1");
        assert_eq!(hash.len(), 16);
        let c = emit_shared_lib_header(&[CAbiExportSpec {
            fn_name: "score".into(),
            source_hash: hash.clone(),
        }]);
        assert!(c.contains("BOELEN_EXPORT"));
        assert!(c.contains("boelen_checked_add_i64"));
        assert!(c.contains("boelen_checked_mul_i64"));
        assert!(c.contains(&format!(
            "boelen_source_hash_score(void) {{ return \"{hash}\"; }}"
        )));
    }
}
