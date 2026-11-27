use crate::ast::nodes::SourceLocation;
use serde::{Deserialize, Serialize};

// ─── Source Map Entry ─────────────────────────────────────────────────────────

/// Maps one PHP output line back to its CFML source location.
/// `cfm_line` and `cfm_col` are `None` for synthetic lines (e.g. `<?php`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceMapEntry {
    pub php_line: u32,
    pub cfm_file: Option<String>,
    pub cfm_line: Option<u32>,
    pub cfm_col: Option<u32>,
}

// ─── Source Map ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceMap {
    pub version: u32,
    pub source_file: String,
    pub mappings: Vec<SourceMapEntry>,
}

// ─── Builder ──────────────────────────────────────────────────────────────────

#[derive(Debug, Default)]
pub struct SourceMapBuilder {
    source_file: String,
    entries: Vec<SourceMapEntry>,
}

impl SourceMapBuilder {
    pub fn new(source_file: &str) -> Self {
        Self {
            source_file: source_file.to_string(),
            entries: Vec::new(),
        }
    }

    /// Record a mapping for the given PHP line number.
    /// Pass `None` for `loc` on synthetic lines (no CFML origin).
    pub fn record(&mut self, php_line: u32, loc: Option<&SourceLocation>) {
        self.entries.push(SourceMapEntry {
            php_line,
            cfm_file: loc.map(|l| l.file.clone()),
            cfm_line: loc.map(|l| l.start_line),
            cfm_col: loc.map(|l| l.start_col),
        });
    }

    pub fn build(self) -> SourceMap {
        SourceMap {
            version: 1,
            source_file: self.source_file,
            mappings: self.entries,
        }
    }
}

impl SourceMap {
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".to_string())
    }
}
