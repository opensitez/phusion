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
pub(crate) struct CfmlParser;

/// Parse a CFML source string into a `Document` AST.
///
/// Phase 1: Pest PEG parse → CST
/// Phase 2: CST lowering → typed AST nodes
/// Phase 3: Validation pass (SQL injection check, etc.)
pub fn parse(
    source: &str,
    file_name: &str,
    diag: &mut DiagnosticCollector,
) -> Result<Document, TranspileError> {
    let pairs = CfmlParser::parse(Rule::document, source).map_err(|e| {
        let (line, col) = match e.line_col {
            pest::error::LineColLocation::Pos((l, c)) => (l as u32, c as u32),
            pest::error::LineColLocation::Span((l, c), _) => (l as u32, c as u32),
        };
        diag.error(codes::E001, file_name, line, col, &e.to_string());
        TranspileError::ParseError {
            file: file_name.to_string(),
            message: e.to_string(),
        }
    })?;

    // Phase 2: lower the document pair
    let doc_pair = pairs.into_iter().next().unwrap();
    let doc = lower_document(doc_pair, file_name, diag);

    Ok(doc)
}

fn lower_document(
    pair: pest::iterators::Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Document {
    let span = pair.as_span();
    let (sl, sc) = span.start_pos().line_col();
    let (el, ec) = span.end_pos().line_col();
    let loc = SourceLocation::new(file, sl as u32, sc as u32, el as u32, ec as u32);

    // document = SOI ~ (component_document | template_document) ~ EOI
    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::component_document => {
                let inner = child.into_inner().next().unwrap();
                let stmt = match inner.as_rule() {
                    Rule::cf_component => tag_parser::lower_tag(inner, file, diag),
                    Rule::stmt_component_decl => {
                        let l = SourceLocation::synthetic(file);
                        script_parser::lower_script_statement_list(
                            // Wrap in a fake list by calling the inner lowerer directly
                            inner.clone(), file, diag,
                        );
                        // lower_tag expects a cf_tag; handle component script form here
                        let sl = inner.as_span().start_pos().line_col();
                        let el = inner.as_span().end_pos().line_col();
                        let loc2 = SourceLocation::new(file, sl.0 as u32, sl.1 as u32, el.0 as u32, el.1 as u32);
                        // Use script_parser directly
                        let stmts = script_parser::lower_script_statement_list(
                            inner,
                            file,
                            diag,
                        );
                        stmts.into_iter().next().unwrap_or(Statement::ErrorNode {
                            message: "empty component".to_string(),
                            raw: String::new(),
                            loc: loc2,
                        })
                    }
                    _ => Statement::ErrorNode {
                        message: format!("unexpected component rule: {:?}", inner.as_rule()),
                        raw: inner.as_str().to_string(),
                        loc: loc.clone(),
                    },
                };
                return Document::Component {
                    decl: Box::new(stmt),
                    loc,
                };
            }
            Rule::template_document => {
                let nodes = lower_template_document(child, file, diag);
                return Document::Template { nodes, loc };
            }
            Rule::EOI => {}
            _ => {}
        }
    }

    Document::Template { nodes: Vec::new(), loc }
}

fn lower_template_document(
    pair: pest::iterators::Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Vec<TemplateNode> {
    pair.into_inner()
        .filter(|p| p.as_rule() == Rule::template_node)
        .map(|node| lower_template_node(node, file, diag))
        .collect()
}

fn lower_template_node(
    pair: pest::iterators::Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> TemplateNode {
    let span = pair.as_span();
    let (sl, sc) = span.start_pos().line_col();
    let (el, ec) = span.end_pos().line_col();
    let loc = SourceLocation::new(file, sl as u32, sc as u32, el as u32, ec as u32);

    let inner = pair.into_inner().next().unwrap();
    match inner.as_rule() {
        Rule::html_literal => TemplateNode::HtmlLiteral {
            text: inner.as_str().replace("##", "#"),
            loc,
        },
        Rule::cf_tag => {
            // cf_script inside cf_tag gets special treatment — unwrap to ScriptBlock
            let cf_inner = inner.clone().into_inner().next();
            if let Some(ref first) = cf_inner {
                if first.as_rule() == Rule::cf_script {
                    let stmts_pair = first.clone().into_inner()
                        .find(|p| p.as_rule() == Rule::script_statement_list);
                    let stmts = stmts_pair
                        .map(|p| script_parser::lower_script_statement_list(p, file, diag))
                        .unwrap_or_default();
                    return TemplateNode::ScriptBlock { stmts, loc };
                }
            }
            let stmt = tag_parser::lower_tag(inner, file, diag);
            TemplateNode::CfTag { stmt: Box::new(stmt), loc }
        }
        _ => TemplateNode::HtmlLiteral {
            text: inner.as_str().to_string(),
            loc,
        },
    }
}
