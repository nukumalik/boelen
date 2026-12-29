//! Unified Pythonic Traceback stitching across `@native` `.bsmap` & `@py` sidecar (`F3-06`).

use boelen_rt::{PyFrame, UnifiedTraceback};

/// Stitch a `@native` caller frame and a `@py` worker frame using 8-byte `trace_span`.
pub fn stitch_unified_traceback(
    trace_span: u64,
    native_frame: PyFrame,
    py_frame: PyFrame,
    exc_type: &str,
    message: &str,
) -> UnifiedTraceback {
    let mut tb = UnifiedTraceback::from_trace_span(trace_span, exc_type, message);
    tb.push_frame(native_frame);
    tb.push_frame(py_frame);
    tb
}

#[cfg(test)]
mod tests {
    use super::*;
    use boelen_rt::pack_trace_span;

    #[test]
    fn unified_traceback() {
        let span = pack_trace_span(0xABCDEF123456, 7);
        let tb = stitch_unified_traceback(
            span,
            PyFrame {
                file: "app/main.py".to_string(),
                line: 18,
                func: "checkout".to_string(),
                zone: "@native",
            },
            PyFrame {
                file: "app/ml.py".to_string(),
                line: 42,
                func: "analyze_trend".to_string(),
                zone: "@py",
            },
            "ValueError",
            "empty dataframe",
        );
        let rendered = tb.format_pythonic();
        assert!(rendered.contains("app/main.py\", line 18, in checkout [@native]"));
        assert!(rendered.contains("app/ml.py\", line 42, in analyze_trend [@py]"));
        assert!(rendered.contains("ValueError: empty dataframe"));
        let compact = tb.format_compact();
        assert!(compact.starts_with("app/main.py:18:1 error[PY]: ValueError: empty dataframe"));
    }
}
