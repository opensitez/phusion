pub mod expr_gen;
pub mod fn_map;
pub mod php_writer;
pub mod scope_map;
pub mod tag_gen;
pub mod script_gen;

use crate::ast::nodes::*;
use crate::cli::Options;
use crate::diagnostics::DiagnosticCollector;
use crate::sourcemap::SourceMap;
use php_writer::PhpWriter;

/// Top-level code generation entry point.
/// Returns the PHP source string and an optional source map.
pub fn generate(
    doc: &Document,
    file_name: &str,
    opts: &Options,
    diag: &mut DiagnosticCollector,
) -> (String, Option<SourceMap>) {
    let mut w = PhpWriter::new(file_name, opts.source_map);

    // Emit PHP opening tag (synthetic line — no CFML source location)
    w.writeln("<?php", None);
    w.blank_line();

    match doc {
        Document::Template { nodes, .. } => {
            for node in nodes {
                emit_template_node(node, &mut w, file_name, diag);
            }
        }
        Document::Component { decl, .. } => {
            tag_gen::emit_statement(decl, &mut w, file_name, diag);
        }
    }

    w.finish()
}

fn emit_template_node(node: &TemplateNode, w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector) {
    match node {
        TemplateNode::HtmlLiteral { text, loc } => {
            let escaped = text.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
            w.writeln(&format!("echo \"{}\";", escaped), Some(loc));
        }
        TemplateNode::CfTag { stmt, .. } => {
            tag_gen::emit_statement(stmt, w, file, diag);
        }
        TemplateNode::ScriptBlock { stmts, .. } => {
            for s in stmts {
                script_gen::emit_statement(s, w, file, diag);
            }
        }
    }
}
