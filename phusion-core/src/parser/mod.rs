pub mod expr_parser;
pub mod tag_parser;
pub mod script_parser;

use std::cell::RefCell;
use std::collections::BTreeSet;

use pest::Parser;
use pest_derive::Parser;

use crate::ast::nodes::*;
use crate::diagnostics::{codes, DiagnosticCollector, Severity};
use crate::error::TranspileError;

#[derive(Parser)]
#[grammar = "cfml.pest"]
pub(crate) struct CfmlParser;

struct LineIndex {
    source_start: *const u8,
    source_len: usize,
    line_starts: Vec<usize>,
    taglib_prefixes: BTreeSet<String>,
    preserve_key_case: bool,
}

thread_local! {
    static LINE_INDEX: RefCell<Option<LineIndex>> = const { RefCell::new(None) };
}

struct LineIndexGuard(Option<LineIndex>);

impl LineIndexGuard {
    fn new(source: &str, taglib_prefixes: BTreeSet<String>, preserve_key_case: bool) -> Self {
        let index = LineIndex {
            source_start: source.as_ptr(),
            source_len: source.len(),
            line_starts: std::iter::once(0)
                .chain(source.match_indices('\n').map(|(i, _)| i + 1))
                .collect(),
            taglib_prefixes,
            preserve_key_case,
        };
        Self(LINE_INDEX.with(|active| active.replace(Some(index))))
    }
}

fn is_imported_tag_prefix(prefix: &str) -> bool {
    LINE_INDEX.with(|active| active.borrow().as_ref()
        .is_some_and(|index| index.taglib_prefixes.contains(&prefix.to_ascii_lowercase())))
}

impl Drop for LineIndexGuard {
    fn drop(&mut self) {
        LINE_INDEX.with(|active| active.replace(self.0.take()));
    }
}

fn source_location(span: pest::Span<'_>, file: &str) -> SourceLocation {
    let source = span.get_input();
    let ((sl, sc), (el, ec), preserve_key_case) = LINE_INDEX.with(|active| {
        let active = active.borrow();
        if let Some(index) = active.as_ref() {
            if source.as_ptr() == index.source_start && source.len() == index.source_len {
                let line_col = |offset| {
                    let line = index.line_starts.partition_point(|&start| start <= offset);
                    let column = source[index.line_starts[line - 1]..offset].chars().count() + 1;
                    (line, column)
                };
                return (line_col(span.start()), line_col(span.end()), index.preserve_key_case);
            }
        }
        // Expressions reparsed from tag bodies have their own input and coordinates.
        (span.start_pos().line_col(), span.end_pos().line_col(),
            active.as_ref().is_some_and(|index| index.preserve_key_case))
    });
    let mut loc = SourceLocation::new(file, sl as u32, sc as u32, el as u32, ec as u32);
    loc.preserve_key_case = preserve_key_case;
    loc
}

/// Parse a standalone CFML expression string (e.g. a `condition` attribute body).
pub fn parse_expression_str(source: &str, file: &str) -> Option<Expression> {
    let pair = CfmlParser::parse(Rule::expression_document, source).ok()?.next()?;
    let pair = pair.into_inner().find(|part| part.as_rule() == Rule::expression)?;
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
    // UTF-8 BOM (common on Masa Windows checkouts) is not WHITESPACE — strip it
    // so leading `/* … */` / `<!---` comments are recognized.
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);
    let file_lower = file_name.to_ascii_lowercase();
    let rule = if file_lower.ends_with(".cfs") {
        Rule::script_document
    } else if file_lower.ends_with(".cfc")
        && CfmlParser::parse(Rule::script_component_header, source).is_ok()
    {
        Rule::script_component_document
    } else {
        Rule::document
    };
    let pairs = CfmlParser::parse(rule, source).map_err(|e| {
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
    // Pest counts from the start of its input on each line_col() call.
    let doc_pair = pairs.into_iter().next().unwrap();
    let mut taglib_prefixes = BTreeSet::new();
    if source.as_bytes().windows(b"<cfimport".len()).any(|part| part.eq_ignore_ascii_case(b"<cfimport")) {
        tag_parser::collect_taglib_prefixes(doc_pair.clone(), file_name, &mut taglib_prefixes);
    }
    let preserve_key_case = source.as_bytes().windows(b"preservecase".len())
        .any(|part| part.eq_ignore_ascii_case(b"preservecase"))
        && tag_parser::processing_directive_key_case(doc_pair.clone(), file_name).unwrap_or(false);
    let _line_index = LineIndexGuard::new(source, taglib_prefixes, preserve_key_case);
    let diagnostic_start = diag.items().len();
    let doc = lower_document(doc_pair, file_name, diag);

    if let Some(error) = diag.items()[diagnostic_start..]
        .iter()
        .find(|item| item.severity == Severity::Error && item.code == codes::E001)
    {
        return Err(TranspileError::ParseError {
            file: file_name.to_string(),
            message: format!("{}:{}: {}", error.line, error.col, error.message),
        });
    }
    Ok(doc)
}

fn lower_document(
    pair: pest::iterators::Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Document {
    let loc = source_location(pair.as_span(), file);

    // document = SOI ~ (component_document | template_document) ~ EOI
    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::component_document => {
                let inner = child.into_inner().next().unwrap();
                let stmt = match inner.as_rule() {
                    Rule::cf_component | Rule::cf_interface => tag_parser::lower_tag(inner, file, diag),
                    Rule::stmt_interface_decl => {
                        script_parser::lower_stmt_interface_decl_pair(inner, file, diag)
                    }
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
            Rule::script_statement_list => {
                let stmts = script_parser::lower_script_statement_list(child, file, diag);
                let nodes = vec![TemplateNode::ScriptBlock { stmts, loc: loc.clone() }];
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
    tag_parser::pair_markup(pair).into_iter()
        .map(|part| match part {
            tag_parser::MarkupPart::Leaf(node) => lower_template_node(node, file, diag),
            part => tag_parser::lower_markup_part(part, file, diag),
        })
        .collect()
}

fn lower_template_node(
    pair: pest::iterators::Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> TemplateNode {
    let loc = source_location(pair.as_span(), file);
    if pair.as_rule() == Rule::cf_tag {
        if let Some(tag) = pair.clone().into_inner().next() {
            if tag.as_rule() == Rule::cf_script {
                let stmts = tag.into_inner().find(|part| part.as_rule() == Rule::script_statement_list)
                    .map(|part| script_parser::lower_script_statement_list(part, file, diag))
                    .unwrap_or_default();
                return TemplateNode::ScriptBlock { stmts, loc };
            }
        }
    }
    tag_parser::lower_one_template_node(pair, file, diag)
}


#[cfg(test)]
mod grammar_smoke {
    use super::*;
    use pest::Parser;

    fn parse_template(source: &str) -> Vec<TemplateNode> {
        let mut diag = DiagnosticCollector::new();
        let document = parse(source, "sample.cfm", &mut diag).expect("parse template");
        assert!(!diag.has_errors(), "{}", diag.render_text());
        let Document::Template { nodes, .. } = document else {
            panic!("expected a template");
        };
        nodes
    }

    #[test]
    fn cfscript_param_without_name_reports_source_error() {
        let mut diag = DiagnosticCollector::new();
        let source = "<cfscript>\nparam default=true;\n</cfscript>";
        assert!(parse(source, "sample.cfm", &mut diag).is_err());
        let errors = diag.render_text();
        assert!(errors.contains("sample.cfm:2:1"), "{errors}");
        assert!(errors.contains("CFScript param requires a name attribute"), "{errors}");
    }

    #[test]
    fn custom_void_children_stay_inside_their_case_insensitive_parent() {
        let children = "<cf_Property key=\"value\">".repeat(64);
        let source = format!("<cfoutput><cf_Panel>\n{children}<div>#caption#</div>\n</CF_panel></cfoutput>");
        let nodes = parse_template(&source);
        let TemplateNode::CfTag { stmt, .. } = &nodes[0] else {
            panic!("expected output tag");
        };
        let Statement::Output { body, .. } = stmt.as_ref() else {
            panic!("expected output body");
        };
        let TemplateNode::CfTag { stmt, .. } = &body[0] else {
            panic!("expected outer custom tag");
        };
        let Statement::Module { body, has_end_tag: true, .. } = stmt.as_ref() else {
            panic!("expected a paired custom tag");
        };
        assert!(matches!(&body[0], TemplateNode::HtmlLiteral { text, .. } if text == "\n"));
        assert!(body[1..65].iter().all(|node| matches!(node, TemplateNode::CfTag { stmt, .. }
            if matches!(stmt.as_ref(), Statement::Module { body, has_end_tag: false, .. } if body.is_empty()))));
        assert!(matches!(&body[65], TemplateNode::HtmlLiteral { text, .. } if text == "<div>"));
        assert!(matches!(&body[66], TemplateNode::CfTag { stmt, .. }
            if matches!(stmt.as_ref(), Statement::Emit { expr: Expression::Variable { name, .. }, .. } if name == "caption")));
        assert!(matches!(&body[67], TemplateNode::HtmlLiteral { text, .. } if text == "</div>\n"));
    }

    #[test]
    fn imported_custom_closers_preserve_html_and_ignore_strings() {
        let source = r#"<cfimport prefix="ui" taglib="./tags"><ui:Panel><div><cfset marker = "</ui:Panel>"><ui:Leaf /></div></UI:panel>"#;
        let nodes = parse_template(source);
        let TemplateNode::CfTag { stmt, .. } = &nodes[1] else {
            panic!("expected imported custom tag");
        };
        let Statement::Module { name, body, has_end_tag: true, .. } = stmt.as_ref() else {
            panic!("expected paired imported tag");
        };
        assert_eq!(name.as_deref(), Some("ui.Panel"));
        assert!(matches!(&body[1], TemplateNode::CfTag { stmt, .. }
            if matches!(stmt.as_ref(), Statement::Set { value: Expression::StringLiteral { value, .. }, .. } if value == "</ui:Panel>")));
        assert!(matches!(&body[2], TemplateNode::CfTag { stmt, .. }
            if matches!(stmt.as_ref(), Statement::Module { has_end_tag: false, .. })));
        assert!(matches!(&body[3], TemplateNode::HtmlLiteral { text, .. } if text == "</div>"));
    }

    #[test]
    fn unmatched_custom_close_is_a_parse_diagnostic() {
        let mut diag = DiagnosticCollector::new();
        assert!(parse("<cf_A>\n</cf_B>", "sample.cfm", &mut diag).is_err());
        assert!(diag.render_text().contains("sample.cfm:2:1"));
        assert!(diag.render_text().contains("Unexpected custom tag close </cf_B>"));
    }

    #[test]
    fn cfset_does_not_consume_cfsetting_or_cfobjectcache() {
        let nodes = parse_template(
            "<cfif true>body</cfif>\n<cfsetting requestTimeout=\"7200\">\n<cfobjectcache action=\"clear\" />",
        );
        let tags: Vec<_> = nodes.iter().filter_map(|node| match node {
            TemplateNode::CfTag { stmt, .. } => Some(stmt.as_ref()),
            _ => None,
        }).collect();
        assert_eq!(tags.len(), 3);
        assert!(matches!(tags[1], Statement::Setting { .. }), "{:?}", tags[1]);
        assert!(matches!(tags[2], Statement::UiWidget { kind, .. } if kind == "objectcache"), "{:?}", tags[2]);
    }

    #[test]
    fn leading_and_ternary_comments_do_not_become_expressions() {
        let source = "// leading\ncondition() // trailing\n ? accept() : reject()";
        let expression = parse_expression_str(source, "sample.cfm").unwrap();
        assert!(matches!(expression, Expression::Ternary { cond, .. }
            if matches!(cond.as_ref(), Expression::FunctionCall { name, .. } if name == "condition")));
        let nodes = parse_template("<cfset // leading\n result = 3>");
        assert!(matches!(&nodes[0], TemplateNode::CfTag { stmt, .. }
            if matches!(stmt.as_ref(), Statement::Set { value: Expression::NumberLiteral { value: 3.0, .. }, .. })));
    }

    #[test]
    fn invalid_tag_constructs_report_errors() {
        for (source, message) in [
            ("<cfloop condition=\"1 ignored\"><cfbreak></cfloop>", "Invalid <cfloop> condition"),
            ("<cfloop><cfbreak></cfloop>", "Unsupported <cfloop> attributes"),
            ("<cfobject name=\"a + 1\" component=\"example\">", "Invalid <cfobject> name"),
        ] {
            let mut diag = DiagnosticCollector::new();
            let _ = parse(source, "sample.cfm", &mut diag);
            assert!(diag.has_errors() && diag.render_text().contains(message), "{source}: {}", diag.render_text());
        }
    }

    #[test]
    fn malformed_output_or_tag_condition_stops_generation() {
        for (source, message) in [
            ("<cfoutput><cfif true>bad #value( #</cfif></cfoutput>", "Invalid pound expression in output"),
            ("<cfif value + >unreachable<cfelse>unreachable</cfif>", "Invalid tag condition"),
            ("<cfquery name=\"rows\"><cfif value + >SELECT 1</cfif></cfquery>", "Invalid tag condition"),
            ("<cfquery name=\"rows\">SELECT '# missing end' AS value</cfquery>", "Invalid pound expression in query"),
        ] {
            let mut diag = DiagnosticCollector::new();
            let result = parse(source, "sample.cfm", &mut diag);
            assert!(matches!(result, Err(TranspileError::ParseError { .. })));
            assert!(diag.render_text().contains(message), "{source}: {}", diag.render_text());
        }
    }

    #[test]
    fn function_style_query_preserves_conditional_sql_and_binds() {
        let nodes = parse_template(r#"<cfscript>
cfquery(name="local.matches") {
    writeOutput("SELECT name FROM example");
    if (hasIds) {
        writeOutput(" WHERE id IN (");
        cfqueryparam(list=true, cfsqltype="cf_sql_integer", value=ids);
        writeOutput(")");
    }
}
</cfscript>"#);
        let TemplateNode::ScriptBlock { stmts, .. } = &nodes[0] else {
            panic!("expected script");
        };
        let Statement::Query { name, body, .. } = &stmts[0] else {
            panic!("expected query");
        };
        assert_eq!(name.as_deref(), Some("local.matches"));
        let [QueryBodyNode::SqlLiteral(select), QueryBodyNode::Conditional { branches, .. }] = body.as_slice() else {
            panic!("unexpected query body: {body:?}");
        };
        assert_eq!(select, "SELECT name FROM example");
        let [QueryBodyNode::SqlLiteral(open), QueryBodyNode::QueryParam(param), QueryBodyNode::SqlLiteral(close)] = branches[0].1.as_slice() else {
            panic!("expected SQL text around the parameter");
        };
        assert_eq!(open, " WHERE id IN (");
        assert_eq!(close, ")");
        assert_eq!(param.cf_sql_type, "cf_sql_integer");
        assert!(param.list);
    }

    #[test]
    fn function_style_http_keeps_file_parameter_expression() {
        let nodes = parse_template(r#"<cfscript>
cfhttp(url=endpoint, method="post", result="local.response") {
    cfhttpparam(type="header", name="Accept", value="text/plain");
    cfhttpparam(type="file", name="upload", file=fixtureFile);
}
</cfscript>"#);
        let TemplateNode::ScriptBlock { stmts, .. } = &nodes[0] else {
            panic!("expected script");
        };
        let Statement::Http { result, params, .. } = &stmts[0] else {
            panic!("expected HTTP request");
        };
        assert_eq!(result.as_deref(), Some("local.response"));
        assert_eq!(params.len(), 2);
        assert_eq!(params[0].name.as_deref(), Some("Accept"));
        assert_eq!(params[1].param_type, "file");
        assert!(matches!(&params[1].value, Expression::Variable { name, .. } if name == "fixtureFile"));
    }

    #[test]
    fn query_loop_retains_expression_and_interpolated_name() {
        let nodes = parse_template(concat!(
            "<cfloop query=\"named\"></cfloop>",
            "<cfloop query=\"#data#\"></cfloop>",
            "<cfloop query=\"request.results#id#\"></cfloop>",
        ));
        let sources: Vec<_> = nodes.iter().filter_map(|node| match node {
            TemplateNode::CfTag { stmt, .. } => match stmt.as_ref() {
                Statement::Loop { kind: LoopKind::Query { source, .. }, .. } => Some(source),
                _ => None,
            },
            _ => None,
        }).collect();
        assert!(matches!(sources.as_slice(), [
            QueryLoopSource::Named(named),
            QueryLoopSource::Value(Expression::Variable { name, .. }),
            QueryLoopSource::InterpolatedName(Expression::Interpolated { .. }),
        ] if named == "named" && name == "data"), "{sources:?}");
    }

    #[test]
    fn malformed_script_cfc_does_not_fall_back_to_text() {
        for header in ["component extends=", "interface extends="] {
            let mut diag = DiagnosticCollector::new();
            let source = format!("// CFScript declaration\n{header}");
            assert!(parse(&source, "Sample.cfc", &mut diag).is_err(), "{source}");
            assert!(diag.has_errors());
        }
        let mut diag = DiagnosticCollector::new();
        let document = parse("// contract\ninterface { function read(); }", "Contract.cfc", &mut diag).unwrap();
        assert!(matches!(document, Document::Component { decl, .. }
            if matches!(decl.as_ref(), Statement::InterfaceDecl { functions, .. } if functions.len() == 1)));
    }

    #[test]
    fn required_is_a_parameter_keyword_not_a_name_prefix() {
        let mut diag = DiagnosticCollector::new();
        let doc = parse(
            "component { public function read(required numeric id, requiredCount=1) { return id; } }",
            "Sample.cfc",
            &mut diag,
        ).unwrap();
        let Document::Component { decl, .. } = doc else {
            panic!("expected component");
        };
        let Statement::ComponentDecl { functions, .. } = decl.as_ref() else {
            panic!("expected component declaration");
        };
        let Statement::FunctionDecl { args, .. } = &functions[0] else {
            panic!("expected function");
        };
        assert_eq!(args[0].name, "id");
        assert!(args[0].required);
        assert_eq!(args[1].name, "requiredCount");
        assert!(!args[1].required);
    }

    #[test]
    fn function_output_overrides_script_component_default() {
        let mut diagnostics = DiagnosticCollector::new();
        let document = parse(
            "component output=false { function quiet() {} function loud() output=true {} }",
            "Sample.cfc",
            &mut diagnostics,
        ).unwrap();
        let Document::Component { decl, .. } = document else {
            panic!("expected component");
        };
        let Statement::ComponentDecl { functions, .. } = decl.as_ref() else {
            panic!("expected component declaration");
        };
        assert!(matches!(functions.as_slice(), [
            Statement::FunctionDecl { output: false, .. },
            Statement::FunctionDecl { output: true, .. },
        ]));
    }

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


