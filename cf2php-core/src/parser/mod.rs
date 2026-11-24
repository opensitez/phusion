pub mod expr_parser;
pub mod tag_parser;
pub mod script_parser;

use pest::Parser;
use pest_derive::Parser;

use crate::ast::nodes::*;
use crate::diagnostics::{codes, DiagnosticCollector};
use crate::error::TranspileError;

#[derive(Parser)]
#[grammar = "cfml.pest"]
struct CfmlParser;

/// Parse a CFML source string into a `Document` AST.
/// Parse errors are recorded in `diag` and an empty Template document is returned.
pub fn parse(
    source: &str,
    file_name: &str,
    diag: &mut DiagnosticCollector,
) -> Result<Document, TranspileError> {
    match CfmlParser::parse(Rule::document, source) {
        Ok(pairs) => {
            // Phase 2: lower CST → AST
            // Full implementation in Task 13 & 14 — return a stub for now
            let _ = pairs;
            Ok(Document::Template {
                nodes: Vec::new(),
                loc: SourceLocation::synthetic(file_name),
            })
        }
        Err(e) => {
            let (line, col) = match e.line_col {
                pest::error::LineColLocation::Pos((l, c)) => (l as u32, c as u32),
                pest::error::LineColLocation::Span((l, c), _) => (l as u32, c as u32),
            };
            diag.error(codes::E001, file_name, line, col, &e.to_string());
            Err(TranspileError::ParseError {
                file: file_name.to_string(),
                message: e.to_string(),
            })
        }
    }
}
