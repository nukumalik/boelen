//! Compact `.bsmap` source map generator (`boelen-bsmap/v1`, `F1-08`).

use std::fmt::Write;

/// Mapping between one generated C line and one original `.py` line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMapEntry {
    pub c_line: usize,
    pub py_line: usize,
}

/// Compact line-level source map for a generated C11 file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMap {
    pub py_file: String,
    pub entries: Vec<SourceMapEntry>,
}

impl SourceMap {
    pub fn new(py_file: impl Into<String>) -> Self {
        Self {
            py_file: py_file.into(),
            entries: Vec::new(),
        }
    }

    pub fn record(&mut self, c_line: usize, py_line: usize) {
        self.entries.push(SourceMapEntry { c_line, py_line });
    }

    /// Serialize into compact token-efficient `.bsmap` text format.
    pub fn encode(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "boelen-bsmap/v1 {}", self.py_file);
        for e in &self.entries {
            let _ = writeln!(out, "{}->{}", e.c_line, e.py_line);
        }
        out
    }
}
