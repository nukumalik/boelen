//! Unified Pythonic Traceback combining `@native` `.bsmap` frames & `@py` sidecar frames (`F3-06`).

use std::fmt::Write;

use crate::mailbox::unpack_trace_span;

/// Single frame in a unified traceback across `@native` <-> `@py`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PyFrame {
    pub file: String,
    pub line: usize,
    pub func: String,
    pub zone: &'static str,
}

/// Unified traceback stitched together via 8-byte `trace_span` causal tracing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifiedTraceback {
    pub trace_id: u64,
    pub caller_span: u16,
    pub frames: Vec<PyFrame>,
    pub exc_type: String,
    pub message: String,
}

impl UnifiedTraceback {
    pub fn from_trace_span(
        trace_span: u64,
        exc_type: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        let (trace_id, caller_span) = unpack_trace_span(trace_span);
        Self {
            trace_id,
            caller_span,
            frames: Vec::new(),
            exc_type: exc_type.into(),
            message: message.into(),
        }
    }

    pub fn push_frame(&mut self, frame: PyFrame) {
        self.frames.push(frame);
    }

    /// Format as a single unified Pythonic traceback string.
    pub fn format_pythonic(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "Traceback (most recent call last) [trace={:012x} span={}]:",
            self.trace_id, self.caller_span
        );
        for f in &self.frames {
            let _ = writeln!(
                out,
                "  File \"{}\", line {}, in {} [{}]",
                f.file, f.line, f.func, f.zone
            );
        }
        let _ = write!(out, "{}: {}", self.exc_type, self.message);
        out
    }

    /// Format as compact token-efficient AI-ready diagnostics.
    pub fn format_compact(&self) -> String {
        match self.frames.first() {
            Some(caller) => format!(
                "{}:{}:1 error[PY]: {}: {} | trace={:012x} zone={}",
                caller.file, caller.line, self.exc_type, self.message, self.trace_id, caller.zone
            ),
            None => format!(
                "error[PY]: {}: {} | trace={:012x}",
                self.exc_type, self.message, self.trace_id
            ),
        }
    }
}
