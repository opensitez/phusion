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

/// Parse a standalone CFML expression string (e.g. a `condition` attribute body).
pub fn parse_expression_str(source: &str, file: &str) -> Option<Expression> {
    let pairs = CfmlParser::parse(Rule::expression, source.trim()).ok()?;
    let pair = pairs.into_iter().next()?;
    Some(expr_parser::lower_expr(pair, file))
}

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
                        script_parser::lower_stmt_component_decl_pair(inner, file, diag)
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
        Rule::cf_custom_tag => {
            let name = inner
                .as_str()
                .trim_start_matches('<')
                .trim_start_matches('/')
                .split(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .next()
                .unwrap_or("custom")
                .to_lowercase();
            diag.error(
                codes::E002,
                file,
                loc.start_line,
                loc.start_col,
                &format!("Unsupported tag: <{}>", name),
            );
            TemplateNode::CfTag {
                stmt: Box::new(Statement::UnsupportedTag {
                    name,
                    raw: inner.as_str().to_string(),
                    loc: loc.clone(),
                }),
                loc,
            }
        }
        _ => TemplateNode::HtmlLiteral {
            text: inner.as_str().to_string(),
            loc,
        },
    }
}


#[cfg(test)]
mod grammar_smoke {
    use super::*;
    use pest::Parser;

    #[test]
    fn switch_parses_as_cf_switch() {
        let src = r#"<cfswitch expression="x">
  <cfcase value="1"><cfset y = 1></cfcase>
</cfswitch>"#;
        let mut pairs = CfmlParser::parse(Rule::document, src).expect("parse");
        let doc = pairs.next().unwrap();
        let mut found = None;
        fn walk(pair: pest::iterators::Pair<Rule>, found: &mut Option<Rule>) {
            if pair.as_rule() == Rule::cf_switch || pair.as_rule() == Rule::cf_unknown_tag {
                *found = Some(pair.as_rule());
                return;
            }
            for c in pair.into_inner() {
                walk(c, found);
                if found.is_some() { return; }
            }
        }
        walk(doc, &mut found);
        assert_eq!(found, Some(Rule::cf_switch), "expected cf_switch, got {:?}", found);
    }

    #[test]
    fn savecontent_parses() {
        let src = r#"<cfsavecontent variable="c">hi</cfsavecontent>"#;
        let mut pairs = CfmlParser::parse(Rule::document, src).expect("parse");
        let doc = pairs.next().unwrap();
        let mut found = None;
        fn walk(pair: pest::iterators::Pair<Rule>, found: &mut Option<Rule>) {
            if matches!(pair.as_rule(), Rule::cf_savecontent | Rule::cf_unknown_tag) {
                *found = Some(pair.as_rule());
                return;
            }
            for c in pair.into_inner() {
                walk(c, found);
                if found.is_some() { return; }
            }
        }
        walk(doc, &mut found);
        assert_eq!(found, Some(Rule::cf_savecontent), "got {:?}", found);
    }

    #[test]
    fn database_tags_parse() {
        let samples = [
            (
                Rule::cf_query,
                r#"<cfquery name="q" datasource="ds" dbtype="query" maxrows="10" result="r">SELECT 1</cfquery>"#,
            ),
            (
                Rule::cf_storedproc,
                r#"<cfstoredproc procedure="p" datasource="ds"><cfprocparam type="in" cfsqltype="cf_sql_integer" value="1"><cfprocresult name="rs"></cfstoredproc>"#,
            ),
            (
                Rule::cf_dbinfo,
                r#"<cfdbinfo name="t" type="tables" datasource="ds">"#,
            ),
            (
                Rule::cf_insert,
                r#"<cfinsert datasource="ds" tablename="users" formfields="id,name">"#,
            ),
            (
                Rule::cf_update,
                r#"<cfupdate datasource="ds" tablename="users" formfields="id,name">"#,
            ),
            (
                Rule::cf_transaction,
                r#"<cftransaction action="begin" isolation="serializable"><cfset x=1></cftransaction>"#,
            ),
        ];
        for (want, src) in samples {
            let mut pairs = CfmlParser::parse(Rule::document, src).unwrap_or_else(|e| {
                panic!("parse failed for {src}: {e}");
            });
            let doc = pairs.next().unwrap();
            let mut found = None;
            fn walk(pair: pest::iterators::Pair<Rule>, want: Rule, found: &mut Option<Rule>) {
                if pair.as_rule() == want || pair.as_rule() == Rule::cf_unknown_tag {
                    *found = Some(pair.as_rule());
                    return;
                }
                for c in pair.into_inner() {
                    walk(c, want, found);
                    if found.is_some() {
                        return;
                    }
                }
            }
            walk(doc, want, &mut found);
            assert_eq!(found, Some(want), "src={src}");
        }
    }

    #[test]
    fn script_database_tags_parse() {
        let src = r#"
        <cfscript>
          query name="q" datasource="ds" { SELECT 1 }
          dbinfo name="t" type="tables" datasource="ds";
          insert datasource="ds" tablename="users" formfields="id,name";
          update datasource="ds" tablename="users" formfields="id,name";
          storedproc procedure="p" datasource="ds" {
            procparam type="in" cfsqltype="cf_sql_integer" value="1";
            procresult name="rs";
          }
          transaction isolation="serializable" { x = 1; }
        </cfscript>
        "#;
        CfmlParser::parse(Rule::document, src).unwrap_or_else(|e| panic!("script db parse: {e}"));
    }
}


