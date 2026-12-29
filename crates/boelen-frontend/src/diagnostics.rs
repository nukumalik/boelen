//! Compact AI-ready diagnostics formatter (`file:line:col error[E001]: msg | hint: ...`).

/// Diagnostic severity level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
        }
    }
}

/// Compact structured diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub file: String,
    pub line: usize,
    pub col: usize,
    pub message: String,
    pub hint: Option<String>,
}

impl Diagnostic {
    pub fn error(
        code: &'static str,
        file: impl Into<String>,
        line: usize,
        col: usize,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: Severity::Error,
            code,
            file: file.into(),
            line,
            col,
            message: message.into(),
            hint: None,
        }
    }

    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Format as a single compact token-efficient line.
    pub fn format_compact(&self) -> String {
        match &self.hint {
            Some(hint) => format!(
                "{}:{}:{} {}[{}]: {} | hint: {}",
                self.file,
                self.line,
                self.col,
                self.severity.as_str(),
                self.code,
                self.message,
                hint
            ),
            None => format!(
                "{}:{}:{} {}[{}]: {}",
                self.file,
                self.line,
                self.col,
                self.severity.as_str(),
                self.code,
                self.message
            ),
        }
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.format_compact())
    }
}
