use serde::{Deserialize, Serialize};

// ─── Severity ─────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl std::fmt::Display for Severity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Severity::Error => write!(f, "ERROR"),
            Severity::Warning => write!(f, "WARNING"),
            Severity::Info => write!(f, "INFO"),
        }
    }
}

// ─── Diagnostic ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    pub severity: Severity,
    pub file: String,
    pub line: u32,
    pub col: u32,
    pub code: String,
    pub message: String,
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "[{}] {}:{}:{} ({}): {}",
            self.severity, self.file, self.line, self.col, self.code, self.message
        )
    }
}

// ─── Collector ────────────────────────────────────────────────────────────────

/// Error codes
pub mod codes {
    pub const E001: &str = "E001";
    pub const E002: &str = "E002";
    pub const E003: &str = "E003";
    pub const E004: &str = "E004";
    pub const E005: &str = "E005";
    pub const E006: &str = "E006";
    pub const W001: &str = "W001";
    pub const W002: &str = "W002";
    pub const W003: &str = "W003";
    pub const W004: &str = "W004";
    pub const I001: &str = "I001";
    pub const I002: &str = "I002";
}

#[derive(Debug, Default)]
pub struct DiagnosticCollector {
    items: Vec<Diagnostic>,
}

impl DiagnosticCollector {
    pub fn new() -> Self {
        Self::default()
    }

    fn push(&mut self, severity: Severity, code: &str, file: &str, line: u32, col: u32, msg: &str) {
        self.items.push(Diagnostic {
            severity,
            file: file.to_string(),
            line,
            col,
            code: code.to_string(),
            message: msg.to_string(),
        });
    }

    pub fn error(&mut self, code: &str, file: &str, line: u32, col: u32, msg: &str) {
        self.push(Severity::Error, code, file, line, col, msg);
    }

    pub fn warning(&mut self, code: &str, file: &str, line: u32, col: u32, msg: &str) {
        self.push(Severity::Warning, code, file, line, col, msg);
    }

    pub fn info(&mut self, code: &str, file: &str, line: u32, col: u32, msg: &str) {
        self.push(Severity::Info, code, file, line, col, msg);
    }

    pub fn has_errors(&self) -> bool {
        self.items.iter().any(|d| d.severity == Severity::Error)
    }

    pub fn has_warnings(&self) -> bool {
        self.items.iter().any(|d| d.severity == Severity::Warning)
    }

    pub fn items(&self) -> &[Diagnostic] {
        &self.items
    }

    /// CLI exit code.
    /// strict=false: 0=ok, 1=transpile/codegen errors, 2=parse failure, 3=IO (set externally)
    /// strict=true: warnings treated as errors
    pub fn exit_code(&self, strict: bool) -> i32 {
        let has_error = self.has_errors();
        let has_warn = self.has_warnings();
        if has_error {
            1
        } else if strict && has_warn {
            1
        } else {
            0
        }
    }

    pub fn error_count(&self) -> usize {
        self.items.iter().filter(|d| d.severity == Severity::Error).count()
    }

    pub fn warning_count(&self) -> usize {
        self.items.iter().filter(|d| d.severity == Severity::Warning).count()
    }

    pub fn info_count(&self) -> usize {
        self.items.iter().filter(|d| d.severity == Severity::Info).count()
    }

    /// Render diagnostics in human-readable text format.
    pub fn render_text(&self) -> String {
        let mut out = String::new();
        for d in &self.items {
            out.push_str(&format!("{}\n", d));
        }
        if !self.items.is_empty() {
            out.push_str(&format!(
                "{} error(s), {} warning(s), {} info(s)\n",
                self.error_count(),
                self.warning_count(),
                self.info_count()
            ));
        }
        out
    }

    /// Render diagnostics as a JSON array.
    pub fn render_json(&self) -> String {
        serde_json::to_string_pretty(&self.items).unwrap_or_else(|_| "[]".to_string())
    }

    /// Merge another collector's diagnostics into this one.
    pub fn merge(&mut self, other: DiagnosticCollector) {
        self.items.extend(other.items);
    }
}
