/// Tag CST → AST lowerer.
///
/// Walks Pest `Pair<Rule>` nodes produced from `cf_tag` rules and builds
/// typed `Statement` / `TemplateNode` AST nodes.
use pest::{iterators::Pair, Parser};

use crate::ast::nodes::*;
use crate::diagnostics::{codes, DiagnosticCollector};
use crate::parser::{CfmlParser, Rule, script_parser};
use crate::parser::expr_parser::{
    get_attr, get_attr_expr, lower_attribute_list, lower_expr,
};

fn lower_output_interpolation(pair: Pair<Rule>, file: &str) -> TemplateNode {
    let loc = loc_of(&pair, file);
    let expr = lower_expr(pair, file);
    TemplateNode::CfTag {
        stmt: Box::new(Statement::Emit { expr, loc: loc.clone() }),
        loc,
    }
}

/// Lower a `cf_tag` Pair to a Statement.
pub fn lower_tag(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Statement {
    // cf_tag is an alternation; get the actual matched inner rule
    let inner = match pair.as_rule() {
        Rule::cf_tag => pair.into_inner().next().unwrap(),
        _ => pair,
    };
    let l = loc_of(&inner, file);

    match inner.as_rule() {
        Rule::cf_set => lower_cf_set(inner, file, diag, l),
        Rule::cf_param => lower_cf_param(inner, file, diag, l),
        Rule::cf_output => lower_cf_output(inner, file, diag, l),
        Rule::cf_if => lower_cf_if(inner, file, diag, l),
        Rule::cf_loop => lower_cf_loop(inner, file, diag, l),
        Rule::cf_break => Statement::Break { label: lower_jump_label(inner, file), loc: l },
        Rule::cf_continue => Statement::Continue { label: lower_jump_label(inner, file), loc: l },
        Rule::cf_function => lower_cf_function(inner, file, diag, l),
        Rule::cf_argument => lower_cf_argument(inner, file, diag, l),
        Rule::cf_return => lower_cf_return(inner, file, diag, l),
        Rule::cf_component => lower_cf_component(inner, file, diag, l),
        Rule::cf_static => Statement::StaticBlock {
            body: cf_body_pair(inner).map(|body| lower_body(body, file, diag)).unwrap_or_default(),
            loc: l,
        },
        Rule::cf_property => lower_cf_property(inner, file, diag, l),
        Rule::cf_interface => lower_cf_interface(inner, file, diag, l),
        Rule::cf_object => lower_cf_object(inner, file, diag, l),
        Rule::cf_try => lower_cf_try(inner, file, diag, l),
        Rule::cf_throw => lower_cf_throw(inner, file, diag, l),
        Rule::cf_include => lower_cf_include(inner, file, diag, l),
        Rule::cf_module => lower_cf_module(inner, file, diag, l),
        Rule::cf_invoke => lower_cf_invoke(inner, file, diag, l),
        Rule::cf_query => lower_cf_query(inner, file, diag, l),
        Rule::cf_transaction => lower_cf_transaction(inner, file, diag, l),
        Rule::cf_storedproc => lower_cf_storedproc(inner, file, diag, l),
        Rule::cf_dbinfo => lower_cf_dbinfo(inner, file, diag, l),
        Rule::cf_insert => lower_cf_insert(inner, file, diag, l),
        Rule::cf_update => lower_cf_update(inner, file, diag, l),
        Rule::cf_lock => lower_cf_lock(inner, file, diag, l),
        Rule::cf_application => lower_cf_application(inner, file, diag, l),
        Rule::cf_http => lower_cf_http(inner, file, diag, l),
        Rule::cf_location => lower_cf_location(inner, file, diag, l),
        Rule::cf_file => lower_cf_file(inner, file, diag, l),
        Rule::cf_directory => lower_cf_directory(inner, file, diag, l),
        Rule::cf_mail => lower_cf_mail(inner, file, diag, l),
        // Nested under cfif/cfloop inside cfmail/cfhttp/cfquery.
        Rule::cf_mailparam => lower_cf_mailparam_stmt(inner, file, l),
        Rule::cf_mailpart => lower_cf_mailpart(inner, file, diag, l),
        Rule::cf_admin => {
            Statement::ProcessingDirective {
                page_encoding: None,
                suppress_whitespace: None,
                body: Vec::new(),
                loc: l,
            }
        }
        Rule::cf_httpparam | Rule::cf_queryparam => Statement::ProcessingDirective {
            page_encoding: None,
            suppress_whitespace: None,
            body: Vec::new(),
            loc: l,
        },
        Rule::cf_abort => lower_cf_abort(inner, file, diag, l),
        Rule::cf_dump => lower_cf_dump(inner, file, diag, l),
        Rule::cf_log => lower_cf_log(inner, file, diag, l),
        Rule::cf_flush => Statement::Flush {
            interval: get_attr_expr(&attrs_of(&inner, file), "interval"),
            loc: l,
        },
        Rule::cf_header => lower_cf_header(inner, file, diag, l),
        Rule::cf_cookie => lower_cf_cookie(inner, file, diag, l),
        Rule::cf_content => lower_cf_content(inner, file, diag, l),
        Rule::cf_script => lower_cf_script(inner, file, diag, l),
        Rule::cf_switch => lower_cf_switch(inner, file, diag, l),
        Rule::cf_savecontent => lower_cf_savecontent(inner, file, diag, l),
        Rule::cf_silent => lower_cf_silent(inner, file, diag, l),
        Rule::cf_setting => lower_cf_setting(inner, file, diag, l),
        Rule::cf_exit => lower_cf_exit(inner, file, l),
        Rule::cf_rethrow => Statement::Rethrow { loc: l },
        Rule::cf_retry => Statement::Retry { loc: l },
        Rule::cf_unknown_tag | Rule::cf_custom_tag => lower_custom_tag_stmt(inner, file, diag, l),
        Rule::cf_import => lower_cf_import(inner, file, diag, l),
        Rule::cf_associate => lower_cf_associate(inner, file, diag, l),
        Rule::cf_sleep => lower_cf_sleep(inner, file, l),
        Rule::cf_xml => lower_cf_xml(inner, file, diag, l),
        Rule::cf_htmlhead => lower_cf_htmlhead(inner, file, diag, l),
        Rule::cf_htmlbody => lower_cf_htmlbody(inner, file, diag, l),
        Rule::cf_execute => lower_cf_execute(inner, file, diag, l),
        Rule::cf_timer => lower_cf_timer(inner, file, diag, l),
        Rule::cf_trace => lower_cf_trace(inner, file, diag, l),
        Rule::cf_processingdirective => lower_cf_processingdirective(inner, file, diag, l),
        Rule::cf_wddx => lower_cf_wddx(inner, file, l),
        Rule::cf_thread => lower_cf_thread(inner, file, diag, l),
        Rule::cf_timeout => {
            let attrs = attrs_of(&inner, file);
            timeout_from_attributes(&attrs, tag_body_nodes(inner, file, diag), l)
        }
        Rule::cf_zip => lower_cf_zip(inner, file, l),
        Rule::cf_ftp => lower_cf_ftp(inner, file, l),
        Rule::cf_ldap => lower_cf_ldap(inner, file, l),
        Rule::cf_fileupload => lower_cf_fileupload(inner, file, l),
        Rule::cf_image => lower_cf_image(inner, file, l),
        Rule::cf_feed => lower_cf_feed(inner, file, l),
        Rule::cf_cache => lower_cf_cache(inner, file, diag, l),
        Rule::cf_error => lower_cf_error(inner, file, l),
        Rule::cf_pop => lower_cf_mailbox(inner, file, "Pop", l),
        Rule::cf_imap => lower_cf_mailbox(inner, file, "Imap", l),
        Rule::cf_login => lower_cf_auth(inner, file, diag, "login", l),
        Rule::cf_loginuser => lower_cf_auth(inner, file, diag, "loginuser", l),
        Rule::cf_logout => lower_cf_auth(inner, file, diag, "logout", l),
        Rule::cf_pdf => lower_cf_pdf(inner, file, diag, l),
        Rule::cf_document | Rule::cf_htmltopdf => lower_cf_pdf_document(inner, file, diag, l),
        Rule::cf_documentitem
        | Rule::cf_documentsection
        | Rule::cf_htmltopdfitem => lower_cf_pdf_fragment(inner, file, diag, l),
        Rule::cf_form
        | Rule::cf_input
        | Rule::cf_select
        | Rule::cf_textarea
        | Rule::cf_button
        | Rule::cf_slider
        | Rule::cf_grid
        | Rule::cf_gridcolumn
        | Rule::cf_gridrow
        | Rule::cf_gridupdate
        | Rule::cf_tree
        | Rule::cf_treeitem
        | Rule::cf_calendar
        | Rule::cf_chart
        | Rule::cf_div
        | Rule::cf_window
        | Rule::cf_layout
        | Rule::cf_layoutarea
        | Rule::cf_pod
        | Rule::cf_tooltip
        | Rule::cf_progressbar
        | Rule::cf_messagebox
        | Rule::cf_map
        | Rule::cf_mapitem
        | Rule::cf_menu
        | Rule::cf_menuitem
        | Rule::cf_mediaplayer
        | Rule::cf_ajaxproxy
        | Rule::cf_ajaximport
        | Rule::cf_objectcache
        | Rule::cf_ntauthenticate => lower_cf_ui_widget(inner, file, diag, l),
        Rule::cf_spreadsheet => lower_cf_spreadsheet(inner, file, l),
        Rule::cf_report => lower_cf_report(inner, file, l),
        Rule::cf_schedule => lower_cf_schedule(inner, file, l),
        Rule::cf_collection => lower_cf_search_service(inner, file, "collection", l),
        Rule::cf_index => lower_cf_search_service(inner, file, "index", l),
        Rule::cf_search => lower_cf_search_service(inner, file, "search", l),
        _ => Statement::ErrorNode {
            message: format!("Unexpected rule: {:?}", inner.as_rule()),
            raw: inner.as_str().to_string(),
            loc: l,
        },
    }
}

fn unsupported_tag_stmt(
    inner: pest::iterators::Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let name = inner
        .as_str()
        .trim_start_matches('<')
        .split_whitespace()
        .next()
        .unwrap_or("unknown")
        .to_lowercase();
    diag.error(
        codes::E002,
        file,
        l.start_line,
        l.start_col,
        &format!("Unsupported tag: <{}>", name),
    );
    Statement::UnsupportedTag {
        name,
        raw: inner.as_str().to_string(),
        loc: l,
    }
}

/// Lower a `cf_body` or `template_node*` sequence to a Vec<Statement>.
pub fn lower_body(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Vec<Statement> {
    pair_markup(pair).into_iter()
        .flat_map(|part| lower_markup_statements(part, file, diag))
        .collect()
}

pub(super) enum MarkupPart<'i> {
    Leaf(Pair<'i, Rule>),
    NamespacedMarkup { token: Pair<'i, Rule>, interpolate: bool },
    Custom {
        open: Pair<'i, Rule>,
        close: Pair<'i, Rule>,
        children: Vec<MarkupPart<'i>>,
    },
    UnexpectedClose(Pair<'i, Rule>),
}

fn custom_name<'i>(pair: &Pair<'i, Rule>) -> &'i str {
    pair.clone().into_inner()
        .find(|part| matches!(part.as_rule(), Rule::custom_tag_qname | Rule::cf_unknown_tag_name))
        .expect("custom markup token has a name")
        .as_str()
}

/// A bare opener closes only when the nearest unmatched closing token has the
/// same name. Working from right to left lets void children stay in the paired
/// parent's body. A lexical close inside a string or comment never reaches here.
pub(super) fn pair_markup(container: Pair<'_, Rule>) -> Vec<MarkupPart<'_>> {
    let mut pending = Vec::<(usize, &str)>::new();
    let mut parts = Vec::new();
    for pair in container.into_inner().rev() {
        let pair = if pair.as_rule() == Rule::template_node {
            pair.into_inner().next().unwrap()
        } else {
            pair
        };
        let interpolate = pair.as_rule() == Rule::output_namespaced_endpoint;
        let pair = if interpolate { pair.into_inner().next().unwrap() } else { pair };
        let pair = if pair.as_rule() == Rule::cf_tag {
            let inner = pair.clone().into_inner().next().unwrap();
            if inner.as_rule() == Rule::cf_unknown_tag { inner } else { pair }
        } else {
            pair
        };
        if matches!(pair.as_rule(), Rule::cf_custom_tag | Rule::cf_custom_close | Rule::namespaced_literal_open) {
            if let Some((prefix, _)) = custom_name(&pair).split_once(':') {
                if !super::is_imported_tag_prefix(prefix) {
                    parts.push(MarkupPart::NamespacedMarkup { token: pair, interpolate });
                    continue;
                }
            }
        }
        match pair.as_rule() {
            Rule::cf_custom_close => {
                pending.push((parts.len(), custom_name(&pair)));
                parts.push(MarkupPart::UnexpectedClose(pair));
            }
            Rule::cf_custom_tag | Rule::cf_unknown_tag if !pair.as_str().ends_with("/>") => {
                if pending.last().is_some_and(|(_, name)| name.eq_ignore_ascii_case(custom_name(&pair))) {
                    let (close_index, _) = pending.pop().unwrap();
                    let mut children = parts.split_off(close_index + 1);
                    children.reverse();
                    let MarkupPart::UnexpectedClose(close) = parts.pop().unwrap() else {
                        unreachable!("pending close marks a closing token");
                    };
                    parts.push(MarkupPart::Custom { open: pair, close, children });
                } else {
                    parts.push(MarkupPart::Leaf(pair));
                }
            }
            _ => parts.push(MarkupPart::Leaf(pair)),
        }
    }
    parts.reverse();
    parts
}

fn lower_markup_statements(part: MarkupPart<'_>, file: &str, diag: &mut DiagnosticCollector) -> Vec<Statement> {
    if let MarkupPart::Leaf(pair) = part {
        return lower_template_node(pair, file, diag);
    }
    vec![markup_statement(lower_markup_part(part, file, diag))]
}

pub(super) fn lower_markup_part(
    part: MarkupPart<'_>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> TemplateNode {
    match part {
        MarkupPart::Leaf(pair) => lower_one_template_node(pair, file, diag),
        MarkupPart::NamespacedMarkup { token, interpolate } => lower_namespaced_markup(token, interpolate, file, diag),
        MarkupPart::Custom { open, close, children } => {
            let span = open.as_span().start_pos().span(&close.as_span().end_pos());
            let loc = super::source_location(span, file);
            let body = children.into_iter().map(|part| lower_markup_part(part, file, diag)).collect();
            TemplateNode::CfTag {
                stmt: Box::new(lower_paired_custom_tag(open, body, true, file, diag, loc.clone())),
                loc,
            }
        }
        MarkupPart::UnexpectedClose(close) => {
            let loc = loc_of(&close, file);
            let message = format!("Unexpected custom tag close {}", close.as_str());
            TemplateNode::CfTag {
                stmt: Box::new(invalid_tag(close.as_str(), &message, file, diag, loc.clone())),
                loc,
            }
        }
    }
}

fn lower_namespaced_markup(token: Pair<Rule>, interpolate: bool, file: &str, diag: &mut DiagnosticCollector) -> TemplateNode {
    let loc = loc_of(&token, file);
    let text = token.as_str();
    if !interpolate || !text.contains('#') {
        return TemplateNode::HtmlLiteral { text: text.to_owned(), loc };
    }

    let document = CfmlParser::parse(Rule::namespaced_output_document, text)
        .expect("output fragments accept every character").next().unwrap();
    let parts = document.into_inner().filter_map(|part| match part.as_rule() {
        Rule::interpolation => Some(InterpolatedPart::Expr(Box::new(lower_expr(part, file)))),
        Rule::namespaced_output_text => Some(InterpolatedPart::Literal(part.as_str().replace("##", "#"))),
        Rule::unpaired_pound => {
            let start = token.as_span().start() + part.as_span().start();
            let span = pest::Span::new(token.as_span().get_input(), start, start + 1).unwrap();
            let loc = super::source_location(span, file);
            diag.error(codes::E001, file, loc.start_line, loc.start_col, "Invalid pound expression in output");
            None
        }
        _ => None,
    }).collect();
    let expr = Expression::Interpolated { parts, loc: loc.clone() };
    TemplateNode::CfTag { stmt: Box::new(Statement::Emit { expr, loc: loc.clone() }), loc }
}

fn markup_statement(node: TemplateNode) -> Statement {
    match node {
        TemplateNode::CfTag { stmt, .. } => *stmt,
        TemplateNode::HtmlLiteral { text, loc } => Statement::Emit {
            expr: Expression::StringLiteral { value: text, loc: loc.clone() },
            loc,
        },
        TemplateNode::ScriptBlock { .. } => unreachable!("expected template text"),
    }
}

fn is_template_child(pair: &Pair<Rule>) -> bool {
    matches!(pair.as_rule(),
        Rule::template_node | Rule::cf_tag | Rule::cf_custom_tag | Rule::cf_unknown_tag
        | Rule::html_literal | Rule::output_html_literal | Rule::island_html_literal | Rule::island_output_literal
        | Rule::interpolation | Rule::namespaced_literal_open
    )
}

fn lower_markup_templates(parts: Vec<MarkupPart<'_>>, file: &str, diag: &mut DiagnosticCollector) -> Vec<TemplateNode> {
    parts.into_iter()
        .filter(|p| {
            !matches!(p, MarkupPart::Leaf(pair) if !is_template_child(pair) && pair.as_rule() != Rule::cf_mailparam)
        })
        .map(|part| lower_markup_part(part, file, diag))
        .collect()
}

/// Lower a single `template_node` to 0..n Statements.
fn lower_template_node(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Vec<Statement> {
    match pair.as_rule() {
        Rule::template_node => {
            let inner = pair.into_inner().next().unwrap();
            lower_template_node(inner, file, diag)
        }
        Rule::cf_tag => vec![lower_tag(pair, file, diag)],
        Rule::cf_custom_tag | Rule::cf_unknown_tag => {
            let l = loc_of(&pair, file);
            vec![lower_custom_tag_stmt(pair, file, diag, l)]
        }
        Rule::namespaced_literal_open => vec![invalid_tag(pair.as_str(), "Invalid custom tag attributes", file, diag, loc_of(&pair, file))],
        Rule::interpolation | Rule::html_literal | Rule::output_html_literal
        | Rule::island_html_literal | Rule::island_output_literal => {
            vec![markup_statement(lower_one_template_node(pair, file, diag))]
        }
        Rule::cf_script => vec![lower_tag(pair, file, diag)],
        _ => vec![],
    }
}

pub(super) fn lower_one_template_node(
    node: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> TemplateNode {
    let l = loc_of(&node, file);
    if node.as_rule() == Rule::cf_mailparam {
        return TemplateNode::CfTag {
            stmt: Box::new(Statement::UnsupportedTag {
                name: "cfmailparam".to_string(),
                raw: node.as_str().to_string(),
                loc: l.clone(),
            }),
            loc: l,
        };
    }
    let inner = if node.as_rule() == Rule::template_node {
        node.into_inner().next().unwrap()
    } else {
        node
    };
    let l = loc_of(&inner, file);
    match inner.as_rule() {
        Rule::interpolation => lower_output_interpolation(inner, file),
        Rule::html_literal | Rule::output_html_literal | Rule::island_html_literal | Rule::island_output_literal => {
            lower_markup_text(inner, file, diag)
        }
        Rule::cf_tag => TemplateNode::CfTag {
            stmt: Box::new(lower_tag(inner, file, diag)),
            loc: l,
        },
        Rule::cf_custom_tag | Rule::cf_unknown_tag => TemplateNode::CfTag {
            stmt: Box::new(lower_custom_tag_stmt(inner, file, diag, l.clone())),
            loc: l,
        },
        Rule::namespaced_literal_open => TemplateNode::CfTag {
            stmt: Box::new(invalid_tag(inner.as_str(), "Invalid custom tag attributes", file, diag, l.clone())),
            loc: l,
        },
        _ => TemplateNode::HtmlLiteral {
            text: inner.as_str().to_string(),
            loc: l,
        },
    }
}

pub(super) fn lower_markup_text(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> TemplateNode {
    let loc = loc_of(&pair, file);
    let text = if matches!(pair.as_rule(), Rule::output_html_literal | Rule::island_output_literal) {
        for pound in pair.clone().into_inner() {
            let loc = loc_of(&pound, file);
            diag.error(codes::E001, file, loc.start_line, loc.start_col, "Invalid pound expression in output");
        }
        pair.as_str().replace("##", "#")
    } else {
        pair.as_str().to_string()
    };
    TemplateNode::HtmlLiteral { text, loc }
}

/// Lower a `cf_body` pair to Vec<TemplateNode>.
pub fn lower_body_as_template(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Vec<TemplateNode> {
    lower_markup_templates(pair_markup(pair), file, diag)
}

// ─── Helper: location ────────────────────────────────────────────────────────

fn loc_of(pair: &Pair<Rule>, file: &str) -> SourceLocation {
    super::source_location(pair.as_span(), file)
}

// ─── Helper: extract attribute_list from tag inner ───────────────────────────

fn attrs_of(pair: &Pair<Rule>, file: &str) -> Vec<(String, Option<Expression>)> {
    pair.clone()
        .into_inner()
        .find(|p| p.as_rule() == Rule::attribute_list)
        .map(|p| lower_attribute_list(p, file))
        .unwrap_or_default()
}

pub(super) fn collect_taglib_prefixes(pair: Pair<Rule>, file: &str, prefixes: &mut std::collections::BTreeSet<String>) {
    if pair.as_rule() == Rule::cf_import {
        let attrs = attrs_of(&pair, file);
        if get_attr(&attrs, "taglib").is_some_and(|taglib| !taglib.is_empty()) {
            if let Some(prefix) = get_attr(&attrs, "prefix") {
                prefixes.insert(prefix.to_ascii_lowercase());
            }
        }
    } else {
        for child in pair.into_inner() {
            collect_taglib_prefixes(child, file, prefixes);
        }
    }
}

pub(super) fn processing_directive_key_case(pair: Pair<Rule>, file: &str) -> Option<bool> {
    if pair.as_rule() == Rule::cf_processingdirective {
        if let Some(value) = attr_bool(&attrs_of(&pair, file), "preservecase") {
            return Some(value);
        }
    }
    pair.into_inner().find_map(|child| processing_directive_key_case(child, file))
}

fn cf_body_pair(pair: Pair<Rule>) -> Option<Pair<Rule>> {
    pair.into_inner()
        .find(|p| matches!(p.as_rule(), Rule::cf_body | Rule::cf_else_body | Rule::cf_mail_body | Rule::cf_output_body))
}

// ─── Individual tag lowerers ─────────────────────────────────────────────────

fn lower_cf_set(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let raw = pair.as_str();
    let body = pair
        .clone()
        .into_inner()
        .find(|p| p.as_rule() == Rule::cf_set_body)
        .unwrap();
    if let Ok(mut pairs) = CfmlParser::parse(Rule::cf_set_document, body.as_str()) {
        let statement = pairs.next().unwrap().into_inner()
            .find(|part| part.as_rule() != Rule::line_comment).unwrap();
        let result = match statement.as_rule() {
            Rule::stmt_var => script_parser::lower_stmt_var(statement, file, l.clone()),
            Rule::cf_set_var_scoped => script_parser::lower_stmt_set(
                statement.into_inner().find(|part| part.as_rule() == Rule::stmt_set).unwrap(),
                file,
                l.clone(),
            ),
            Rule::stmt_compound_set => script_parser::lower_stmt_compound_set(statement, file, l.clone()),
            Rule::stmt_set => script_parser::lower_stmt_set(statement, file, l.clone()),
            Rule::stmt_expr => script_parser::lower_stmt_expr(statement, file, l.clone()),
            _ => unreachable!("cf_set_document only accepts expressions and assignments"),
        };
        let targets = match &result {
            Statement::Set { target, .. } => std::slice::from_ref(target),
            Statement::SetChain { targets, .. } => targets.as_slice(),
            _ => &[],
        };
        if targets.iter().any(|target| !matches!(target, Expression::Variable { .. } | Expression::Subscript { .. }
            | Expression::FieldAccess { null_safe: false, .. } | Expression::Interpolated { .. }
            | Expression::BinaryOp { op: BinaryOperator::Concat, .. }))
        {
            return invalid_tag(raw, "Invalid <cfset> assignment target", file, diag, l);
        }
        return result;
    }
    invalid_tag(raw, "Invalid <cfset> expression", file, diag, l)
}

fn invalid_tag(raw: &str, message: &str, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    diag.error(codes::E001, file, l.start_line, l.start_col, message);
    // Preserve generated PHP syntax even when a malformed source contains a comment terminator.
    Statement::ErrorNode { message: message.to_string(), raw: raw.replace("*/", "* /"), loc: l }
}

fn lower_cf_param(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    param_from_attributes(&attrs_of(&pair, file), l)
}

pub(super) fn param_from_attributes(attrs: &[(String, Option<Expression>)], l: SourceLocation) -> Statement {
    let name_expr = get_attr_expr(attrs, "name");
    let name = get_attr(attrs, "name").unwrap_or_default();
    let type_hint = get_attr(attrs, "type");
    let default = get_attr_expr(attrs, "default");
    let min = get_attr_expr(attrs, "min");
    let max = get_attr_expr(attrs, "max");
    // Typed cfparam without default treats missing as an error (Adobe/Lucee).
    let required = get_attr(attrs, "required")
        .map(|v| v.to_lowercase() == "true")
        .unwrap_or_else(|| type_hint.is_some() && default.is_none());
    let name_expr = match &name_expr {
        Some(Expression::StringLiteral { .. }) | None => None,
        other => other.clone(),
    };
    Statement::Param {
        name,
        name_expr,
        type_hint,
        default,
        required,
        min,
        max,
        hint: None,
        extra: Default::default(),
        loc: l,
    }
}

fn lower_cf_output(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let body = cf_body_pair(pair)
        .map(|body| lower_body_as_template(body, file, diag))
        .unwrap_or_default();
    let (query, query_expr) = match get_attr_expr(&attrs, "query") {
        Some(Expression::StringLiteral { value, .. }) => (Some(value), None),
        expr => (None, expr),
    };
    Statement::Output {
        body,
        query,
        query_expr,
        group: get_attr(&attrs, "group"),
        group_case_sensitive: get_attr_expr(&attrs, "groupcasesensitive"),
        start_row: get_attr_expr(&attrs, "startrow"),
        max_rows: get_attr_expr(&attrs, "maxrows"),
        loc: l,
    }
}

fn parse_tag_expr_body(pair: &Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Expression {
    crate::parser::parse_expression_str(pair.as_str(), file).unwrap_or_else(|| {
        let loc = loc_of(pair, file);
        diag.error(codes::E001, file, loc.start_line, loc.start_col, "Invalid tag condition");
        Expression::BoolLiteral { value: false, loc }
    })
}

fn lower_cf_if(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let children: Vec<_> = pair.into_inner().collect();

    let condition = children
        .iter()
        .find(|p| p.as_rule() == Rule::cf_tag_expr_body)
        .map(|p| parse_tag_expr_body(p, file, diag))
        .unwrap_or(Expression::BoolLiteral {
            value: false,
            loc: l.clone(),
        });

    let branch_body = |parts: &[Pair<'_, Rule>], diag: &mut DiagnosticCollector| {
        parts.iter()
            .find(|p| matches!(p.as_rule(), Rule::cf_body | Rule::cf_else_body))
            .map(|p| lower_body(p.clone(), file, diag))
            .unwrap_or_default()
    };
    let consequent_body = branch_body(&children, diag);

    let mut alternates = Vec::new();
    let mut else_body = None;

    for child in &children {
        match child.as_rule() {
            Rule::cf_elseif => {
                let inner: Vec<_> = child.clone().into_inner().collect();
                let elseif_cond = inner
                    .iter()
                    .find(|p| p.as_rule() == Rule::cf_tag_expr_body)
                    .map(|p| parse_tag_expr_body(p, file, diag))
                    .unwrap_or(Expression::BoolLiteral {
                        value: false,
                        loc: l.clone(),
                    });
                let elseif_body = branch_body(&inner, diag);
                alternates.push(ElseIf { condition: elseif_cond, body: elseif_body });
            }
            Rule::cf_else => {
                let inner: Vec<_> = child.clone().into_inner().collect();
                let body = branch_body(&inner, diag);
                else_body = Some(body);
            }
            _ => {}
        }
    }

    Statement::If { condition, consequent: consequent_body, alternates, else_body, loc: l }
}

fn lower_cf_loop(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let body_pair = cf_body_pair(pair);
    let body = body_pair.map(|p| lower_body(p, file, diag)).unwrap_or_default();

    Statement::Loop {
        kind: lower_loop_kind(&attrs, file, diag, &l),
        body,
        label: get_attr(&attrs, "label"),
        loc: l,
    }
}

fn lower_jump_label(pair: Pair<Rule>, file: &str) -> Option<String> {
    let label = pair.into_inner().find(|p| p.as_rule() == Rule::cf_jump_label)?;
    let part = label.into_inner().next()?;
    if part.as_rule() == Rule::attr_value {
        let value = part.into_inner().next()?;
        if value.as_rule() == Rule::attr_value_bare {
            return Some(value.as_str().to_owned());
        }
        return match lower_expr(value, file) {
            Expression::StringLiteral { value, .. } => Some(value),
            _ => None,
        };
    }
    match lower_expr(part, file) {
        Expression::StringLiteral { value, .. } => Some(value),
        _ => None,
    }
}

pub(super) fn lower_loop_kind(
    attrs: &[(String, Option<Expression>)],
    file: &str,
    diag: &mut DiagnosticCollector,
    l: &SourceLocation,
) -> LoopKind {
    let bind_value = || {
        let index = get_attr(attrs, "index");
        if let Some(item) = get_attr(attrs, "item") {
            (item, index)
        } else {
            (index.unwrap_or_else(|| "item".into()), None)
        }
    };
    if let (Some(var), Some(from)) = (
        get_attr(attrs, "index").or_else(|| get_attr(attrs, "item")),
        get_attr_expr(attrs, "from"),
    ) {
        // Index loop
        let to = get_attr_expr(attrs, "to")
            .unwrap_or(Expression::NumberLiteral { value: 1.0, loc: l.clone() });
        let step = get_attr_expr(attrs, "step");
        LoopKind::Index { var, from, to, step }

    } else if let Some(list) = get_attr_expr(attrs, "list") {
        let (var, index_var) = bind_value();
        let delim = get_attr_expr(attrs, "delimiters");
        LoopKind::List { var, index_var, list, delim }

    } else if get_attr_expr(attrs, "array").is_some() {
        // Array loop — modern CF: item=element, index=1-based position.
        let has_item = get_attr(attrs, "item").is_some();
        let has_index = get_attr(attrs, "index").is_some();
        let (var, index_var) = if has_item && has_index {
            (
                get_attr(attrs, "item").unwrap(),
                Some(get_attr(attrs, "index").unwrap()),
            )
        } else {
            (
                get_attr(attrs, "item")
                    .or_else(|| get_attr(attrs, "index"))
                    .unwrap_or_else(|| "item".to_string()),
                None,
            )
        };
        let array = get_attr_expr(attrs, "array")
            .unwrap_or(Expression::ArrayLiteral { elements: vec![], loc: l.clone() });
        LoopKind::Array {
            var,
            index_var,
            array,
        }

    } else if let Some(collection) = get_attr_expr(attrs, "collection").or_else(|| get_attr_expr(attrs, "struct")) {
        let index = get_attr(attrs, "index");
        let item = get_attr(attrs, "item");
        let (item, value) = match (index, item) {
            (Some(key), Some(value)) => (key, Some(value)),
            (Some(key), None) | (None, Some(key)) => (key, None),
            (None, None) => ("key".into(), None),
        };
        LoopKind::Collection { item, value, collection }

    } else if let Some(path) = get_attr_expr(attrs, "file") {
        let (var, index_var) = bind_value();
        LoopKind::File {
            var, index_var, path,
            start_line: get_attr_expr(attrs, "startline"),
            end_line: get_attr_expr(attrs, "endline"),
            characters: get_attr_expr(attrs, "characters"),
            charset: get_attr_expr(attrs, "charset"),
        }

    } else if let Some(count) = get_attr_expr(attrs, "times") {
        LoopKind::Times { count }

    } else if let Some(query) = get_attr_expr(attrs, "query") {
        let source = match query {
            Expression::StringLiteral { value, .. } => QueryLoopSource::Named(value),
            query @ Expression::Interpolated { .. } => QueryLoopSource::InterpolatedName(query),
            query => QueryLoopSource::Value(query),
        };
        LoopKind::Query {
            source,
            start_row: get_attr_expr(attrs, "startrow"),
            end_row: get_attr_expr(attrs, "endrow"),
            max_rows: get_attr_expr(attrs, "maxrows"),
            group: get_attr(attrs, "group"),
            group_case_sensitive: get_attr_expr(attrs, "groupcasesensitive"),
        }

    } else if let Some(condition) = get_attr_expr(attrs, "condition") {
        // CF evaluates condition as an expression each iteration; quoted attr
        // bodies like `condition="i LT 3"` arrive as StringLiteral and need re-parse.
        let cond = match condition {
            Expression::StringLiteral { value, loc } => {
                crate::parser::parse_expression_str(&value, file).unwrap_or_else(|| {
                    diag.error(codes::E001, file, loc.start_line, loc.start_col, "Invalid <cfloop> condition");
                    Expression::BoolLiteral { value: false, loc }
                })
            }
            value => value,
        };
        LoopKind::Condition { cond }

    } else {
        diag.error(codes::E002, file, l.start_line, l.start_col, "Unsupported <cfloop> attributes");
        LoopKind::Condition {
            cond: Expression::BoolLiteral {
                value: false,
                loc: l.clone(),
            },
        }
    }
}

fn lower_cf_function(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let name = get_attr(&attrs, "name").unwrap_or_else(|| "anonymous".to_string());
    let access = match get_attr(&attrs, "access")
        .map(|a| a.to_lowercase())
        .as_deref()
    {
        Some("private") => AccessModifier::Private,
        Some("protected") => AccessModifier::Protected,
        Some("remote") => AccessModifier::Remote,
        Some("package") => AccessModifier::Package,
        _ => AccessModifier::Public,
    };
    let return_type = get_attr(&attrs, "returntype");
    let output = get_attr(&attrs, "output").map(|v| v.to_lowercase() != "false").unwrap_or(true);
    let roles = get_attr(&attrs, "roles");
    let extra = crate::parser::expr_parser::collect_extra_attrs(
        &attrs,
        &[
            "name", "access", "returntype", "output", "hint", "displayname", "roles",
        ],
    );

    let mut args = Vec::new();
    let mut body = Vec::new();
    if let Some(body_pair) = cf_body_pair(pair) {
        for part in pair_markup(body_pair) {
            let MarkupPart::Leaf(node) = part else {
                body.extend(lower_markup_statements(part, file, diag));
                continue;
            };
            if node.as_rule() == Rule::cf_tag {
                let tag = node.clone().into_inner().next().unwrap();
                if tag.as_rule() == Rule::cf_argument {
                    let loc = loc_of(&tag, file);
                    if let Statement::Param { name, type_hint, default, required, hint, extra, .. } =
                        lower_cf_argument(tag, file, diag, loc)
                    {
                        args.push(ArgumentDecl { name, type_hint, required, default, hint, extra });
                    }
                    continue;
                }
            }
            body.extend(lower_template_node(node, file, diag));
        }
    }

    let hint = get_attr(&attrs, "hint");
    let display_name = get_attr(&attrs, "displayname");
    let flag = |k: &str| {
        get_attr(&attrs, k)
            .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
            .unwrap_or(false)
    };
    Statement::FunctionDecl {
        name,
        access,
        return_type,
        output,
        args,
        body,
        hint,
        display_name,
        roles,
        is_static: flag("static"),
        is_final: flag("final"),
        is_abstract: flag("abstract"),
        is_async: flag("async"),
        extra,
        loc: l,
    }
}

fn lower_cf_argument(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let name = get_attr(&attrs, "name").unwrap_or_default();
    let type_hint = get_attr(&attrs, "type");
    let required = attr_bool(&attrs, "required").unwrap_or(false);
    let default = get_attr_expr(&attrs, "default");
    let extra = crate::parser::expr_parser::collect_extra_attrs(
        &attrs,
        &["name", "type", "required", "default", "hint"],
    );
    // Reuse Param to carry argument info — tag_gen converts these back to ArgumentDecl
    Statement::Param {
        name,
        name_expr: None,
        type_hint,
        default,
        required,
        min: None,
        max: None,
        hint: get_attr(&attrs, "hint"),
        extra,
        loc: l,
    }
}

fn lower_cf_return(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let value = pair
        .into_inner()
        .find(|p| p.as_rule() == Rule::cf_tag_expr_body)
        .and_then(|p| {
            let raw = p.as_str().trim();
            if raw.is_empty() {
                None
            } else {
                let value = crate::parser::parse_expression_str(raw, file);
                if value.is_none() {
                    let loc = loc_of(&p, file);
                    diag.error(codes::E001, file, loc.start_line, loc.start_col, "Invalid <cfreturn> expression");
                }
                value
            }
        });
    Statement::Return { value, loc: l }
}

fn lower_cf_component(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    // The component name usually comes from the filename; use displayname or hint as fallback
    let name = get_attr(&attrs, "displayname")
        .or_else(|| get_attr(&attrs, "name"))
        .unwrap_or_else(|| "Component".to_string());
    let extends = get_attr(&attrs, "extends");
    let implements = get_attr(&attrs, "implements")
        .map(|s| s.split(',').map(|p| p.trim().to_string()).collect())
        .unwrap_or_default();
    let hint = get_attr(&attrs, "hint");
    let display_name = get_attr(&attrs, "displayname");
    let accessors = attr_bool(&attrs, "accessors")
        .unwrap_or_else(|| attr_bool(&attrs, "persistent").unwrap_or(false));
    let output = attr_bool(&attrs, "output");
    let extra = crate::parser::expr_parser::collect_extra_attrs(
        &attrs,
        &[
            "displayname", "name", "extends", "implements", "hint", "accessors", "output",
        ],
    );

    let body_stmts = cf_body_pair(pair)
        .map(|p| lower_body(p, file, diag))
        .unwrap_or_default();

    let mut properties = Vec::new();
    let mut functions = Vec::new();
    let mut init_body = Vec::new();
    // A cfscript block is lowered to a transparent Try container; its
    // top-level declarations still belong to the component.
    let body_stmts = body_stmts.into_iter().flat_map(|stmt| match stmt {
        Statement::Try { body, catches, finally: None, .. } if catches.is_empty() => body,
        Statement::Silent { body, loc } => {
            let mut declarations = Vec::new();
            let mut remaining = Vec::new();
            for node in body {
                match node {
                    TemplateNode::CfTag { stmt, .. } if matches!(*stmt, Statement::FunctionDecl { .. }) => {
                        declarations.push(*stmt);
                    }
                    node => remaining.push(node),
                }
            }
            if remaining.iter().any(|node| !matches!(node, TemplateNode::HtmlLiteral { text, .. } if text.trim().is_empty())) {
                declarations.push(Statement::Silent { body: remaining, loc });
            }
            declarations
        }
        stmt => vec![stmt],
    });
    for stmt in body_stmts {
        match stmt {
            Statement::Property {
                name: n,
                type_hint,
                default,
                getter,
                setter,
                hint,
                required,
                extra,
                loc: pl,
            } => {
                properties.push(PropertyDecl {
                    name: n,
                    type_hint,
                    default,
                    hint,
                    getter,
                    setter,
                    required,
                    extra,
                    loc: pl,
                });
            }
            mut f @ Statement::FunctionDecl { .. } => {
                // Inherit component output= when the function did not set it explicitly
                // via attribute — tag functions always parse output (default true), so
                // only apply when component wants output=false and fn still defaults true
                // with no "output" in extras… Keep simple: leave function output as-is;
                // tag_gen applies component default when emitting if needed.
                let _ = &mut f;
                functions.push(f);
            }
            other => init_body.push(other),
        }
    }

    let mut static_body = Vec::new();
    let mut filtered_init = Vec::new();
    for stmt in init_body {
        match stmt {
            Statement::StaticBlock { body, .. } => static_body.extend(body),
            nested @ (Statement::ComponentDecl { .. } | Statement::InterfaceDecl { .. }) => {
                diag.warning(
                    codes::W001,
                    file,
                    nested.loc().start_line,
                    nested.loc().start_col,
                    "Nested component/interface declaration ignored inside outer type body",
                );
            }
            other => filtered_init.push(other),
        }
    }

    Statement::ComponentDecl {
        name,
        extends,
        implements,
        hint,
        display_name,
        properties,
        init_body: filtered_init,
        functions,
        static_body,
        accessors,
        output,
        extra,
        loc: l,
    }
}

/// Parse a boolean tag attribute (`true|yes|1` / `false|no|0`); `None` when absent/unrecognised.
pub(crate) fn attr_bool(attrs: &[(String, Option<Expression>)], name: &str) -> Option<bool> {
    get_attr(attrs, name).and_then(|v| match v.trim().to_lowercase().as_str() {
        "true" | "yes" | "1" => Some(true),
        "false" | "no" | "0" => Some(false),
        _ => None,
    })
}

/// `<cfinterface extends="A,B"> <cffunction …/> </cfinterface>` — function stubs only.
fn lower_cf_interface(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let name = get_attr(&attrs, "displayname")
        .or_else(|| get_attr(&attrs, "name"))
        .unwrap_or_else(|| "Interface".to_string());
    let extends = get_attr(&attrs, "extends")
        .map(|s| {
            s.split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let body_stmts = cf_body_pair(pair)
        .map(|p| lower_body(p, file, diag))
        .unwrap_or_default();
    let functions = body_stmts
        .into_iter()
        .filter(|s| matches!(s, Statement::FunctionDecl { .. }))
        .collect();
    let hint = get_attr(&attrs, "hint");
    let display_name = get_attr(&attrs, "displayname");
    let extra = crate::parser::expr_parser::collect_extra_attrs(
        &attrs,
        &["name", "displayname", "extends", "hint"],
    );
    Statement::InterfaceDecl {
        name,
        extends,
        functions,
        hint,
        display_name,
        extra,
        loc: l,
    }
}

/// `<cfobject type="component" component="pkg.Name" name="var">` → `var = createObject("component", "pkg.Name")`.
fn lower_cf_object(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let raw = pair.as_str().to_string();
    let attrs = attrs_of(&pair, file);
    let obj_type = get_attr(&attrs, "type")
        .unwrap_or_else(|| "component".to_string())
        .to_lowercase();
    if !matches!(obj_type.as_str(), "component" | "java") {
        diag.error(
            codes::E002,
            file,
            l.start_line,
            l.start_col,
            &format!("Unsupported <cfobject> type: {}", obj_type),
        );
        return Statement::UnsupportedTag {
            name: format!("cfobject type={}", obj_type),
            raw,
            loc: l,
        };
    }
    let class_attr = if obj_type == "java" { "class" } else { "component" };
    let class_expr = get_attr_expr(&attrs, class_attr).or_else(|| get_attr_expr(&attrs, "class"));
    let var_name = get_attr(&attrs, "name");
    let (Some(class_expr), Some(var_name)) = (class_expr, var_name) else {
        return invalid_tag(&raw, &format!("<cfobject> requires name and {class_attr} attributes"), file, diag, l);
    };
    let target = match super::parse_expression_str(&var_name, file) {
        Some(target @ (Expression::Variable { .. } | Expression::Subscript { .. }
            | Expression::FieldAccess { null_safe: false, .. })) => target,
        _ => return invalid_tag(&raw, "Invalid <cfobject> name", file, diag, l),
    };
    let value = Expression::FunctionCall {
        name: "createObject".to_string(),
        args: vec![
            Argument::Positional(Expression::StringLiteral {
                value: obj_type,
                loc: l.clone(),
            }),
            Argument::Positional(class_expr),
        ],
        loc: l.clone(),
    };
    Statement::Set { target, value, loc: l }
}

fn lower_cf_property(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let name = get_attr(&attrs, "name").unwrap_or_default();
    let type_hint = get_attr(&attrs, "type");
    let default = get_attr_expr(&attrs, "default");
    let extra = crate::parser::expr_parser::collect_extra_attrs(
        &attrs,
        &["name", "type", "default", "getter", "setter", "hint", "required"],
    );
    Statement::Property {
        name,
        type_hint,
        default,
        getter: attr_bool(&attrs, "getter"),
        setter: attr_bool(&attrs, "setter"),
        hint: get_attr(&attrs, "hint"),
        required: attr_bool(&attrs, "required").unwrap_or(false),
        extra,
        loc: l,
    }
}

fn lower_cf_try(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let mut body = Vec::new();
    let mut catches = Vec::new();
    let mut finally = None;

    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::cf_body => body = lower_body(child, file, diag),
            Rule::cf_catch => {
                let attrs = lower_attribute_list(
                    child.clone().into_inner().find(|p| p.as_rule() == Rule::attribute_list).unwrap(),
                    file,
                );
                let cf_type = get_attr(&attrs, "type").unwrap_or_else(|| "Any".to_string());
                let var_name = get_attr(&attrs, "name").unwrap_or_else(|| "cfcatch".to_string());
                let catch_body = child.into_inner()
                    .find(|p| p.as_rule() == Rule::cf_body)
                    .map(|p| lower_body(p, file, diag))
                    .unwrap_or_default();
                catches.push(CatchClause { cf_type, var_name, body: catch_body });
            }
            Rule::cf_finally => {
                let fin_body = child.into_inner()
                    .find(|p| p.as_rule() == Rule::cf_body)
                    .map(|p| lower_body(p, file, diag))
                    .unwrap_or_default();
                finally = Some(fin_body);
            }
            _ => {}
        }
    }

    Statement::Try { body, catches, finally, loc: l }
}

fn lower_cf_throw(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let cf_type = get_attr(&attrs, "type").unwrap_or_else(|| "Application".to_string());
    let message = get_attr_expr(&attrs, "message");
    let detail = get_attr_expr(&attrs, "detail");
    let error_code = get_attr_expr(&attrs, "errorcode");
    let extended_info = get_attr_expr(&attrs, "extendedinfo");
    Statement::Throw {
        cf_type,
        message,
        detail,
        error_code,
        extended_info,
        loc: l,
    }
}

fn lower_cf_include(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    include_from_attributes(&attrs, l)
}

pub(super) fn include_from_attributes(attrs: &[(String, Option<Expression>)], l: SourceLocation) -> Statement {
    let template = get_attr_expr(attrs, "template")
        .or_else(|| get_attr(attrs, "template").map(|s| Expression::StringLiteral { value: s, loc: l.clone() }))
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    Statement::Include { template, run_once: get_attr_expr(attrs, "runonce"), loc: l }
}

fn lower_cf_module(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let template = get_attr_expr(&attrs, "template")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let name = get_attr(&attrs, "name");
    let attribute_collection = get_attr_expr(&attrs, "attributecollection");
    let mut attributes = Vec::new();
    for (k, v) in &attrs {
        let lk = k.to_lowercase();
        if matches!(lk.as_str(), "template" | "name" | "attributecollection") {
            continue;
        }
        let expr = v.clone().or_else(|| get_attr_expr(&attrs, k)).unwrap_or(
            Expression::StringLiteral {
                value: String::new(),
                loc: l.clone(),
            },
        );
        attributes.push((k.clone(), expr));
    }
    // Paired `<cfmodule …>…</cfmodule>` → cf_body present → run end execution mode too.
    let (body, has_end_tag) = match cf_body_pair(pair.clone()) {
        Some(b) => (lower_body_as_template(b, file, diag), true),
        None => (Vec::new(), false),
    };
    Statement::Module {
        template,
        name,
        attribute_collection,
        attributes,
        body,
        has_end_tag,
        loc: l,
    }
}

/// Build a `Statement::Module` from parsed tag attributes (shared by cfmodule and cf_/colon tags).
pub(super) fn module_from_attrs(
    attrs: &[(String, Option<Expression>)],
    name: Option<String>,
    template: Expression,
    body: Vec<TemplateNode>,
    has_end_tag: bool,
    l: SourceLocation,
    skip_reserved: bool,
) -> Statement {
    let attribute_collection = get_attr_expr(attrs, "attributecollection");
    let mut attributes = Vec::new();
    for (k, v) in attrs {
        let lk = k.to_lowercase();
        if lk == "attributecollection" {
            continue;
        }
        if skip_reserved && matches!(lk.as_str(), "template" | "name") {
            continue;
        }
        let expr = v.clone().unwrap_or(Expression::StringLiteral {
            value: String::new(),
            loc: l.clone(),
        });
        attributes.push((k.clone(), expr));
    }
    Statement::Module {
        template,
        name,
        attribute_collection,
        attributes,
        body,
        has_end_tag,
        loc: l,
    }
}

/// Lower `<cf_name …>…</cf_name>` (cf_unknown_tag) or `<prefix:name …>…</prefix:name>` (cf_custom_tag)
/// to a `Statement::Module`. Non-`cf_` unknown tags stay unsupported.
pub fn lower_custom_tag_stmt(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let self_closed = pair.as_rule() == Rule::cf_unknown_tag && pair.as_str().ends_with("/>");
    lower_paired_custom_tag(pair, Vec::new(), self_closed, file, diag, l)
}

fn lower_paired_custom_tag(
    pair: Pair<Rule>,
    body: Vec<TemplateNode>,
    has_end_tag: bool,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let name = custom_name(&pair);
    let name = match pair.as_rule() {
        Rule::cf_custom_tag => name.replace(':', "."),
        // Keep the cf_ prefix for getBaseTagList() and cfassociate.
        Rule::cf_unknown_tag if name.len() > 3 && name.as_bytes()[2] == b'_' => name.to_string(),
        _ => return unsupported_tag_stmt(pair, file, diag, l),
    };
    let attrs = attrs_of(&pair, file);
    let empty = Expression::StringLiteral {
        value: String::new(),
        loc: l.clone(),
    };
    module_from_attrs(&attrs, Some(name), empty, body, has_end_tag, l, false)
}

fn lower_cf_associate(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::Associate {
        base_tag: get_attr(&attrs, "basetag").unwrap_or_default(),
        data_collection: get_attr(&attrs, "datacollection"),
        loc: l,
    }
}

fn lower_cf_import(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    match (get_attr(&attrs, "taglib"), get_attr(&attrs, "prefix")) {
        (Some(taglib), Some(prefix)) if !taglib.is_empty() && !prefix.is_empty() => {
            Statement::ImportTaglib { taglib, prefix, loc: l }
        }
        _ => {
            // `<cfimport path="pkg.Foo">` / `path="pkg.*"` → PHP `use` / component alias.
            if let Some(path_raw) = get_attr(&attrs, "path") {
                let (path, wildcard) = if let Some(p) = path_raw.strip_suffix(".*") {
                    (p.to_string(), true)
                } else {
                    (path_raw, false)
                };
                return Statement::Import {
                    path,
                    wildcard,
                    loc: l,
                };
            }
            let raw = pair.as_str().to_string();
            diag.error(
                codes::E002,
                file,
                l.start_line,
                l.start_col,
                "Unsupported tag: <cfimport> (requires taglib+prefix or path)",
            );
            Statement::UnsupportedTag {
                name: "cfimport".to_string(),
                raw,
                loc: l,
            }
        }
    }
}

fn lower_cf_invoke(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let component = get_attr_expr(&attrs, "component");
    // `method="#arguments.method#"` must stay an Expression (get_attr drops non-literals → "").
    let method = get_attr_expr(&attrs, "method").unwrap_or(Expression::StringLiteral {
        value: String::new(),
        loc: l.clone(),
    });
    let arg_collection = get_attr_expr(&attrs, "argumentcollection");
    let return_var = get_attr(&attrs, "returnvariable");

    let mut named_args = Vec::new();
    // Extra tag attributes (`<cfinvoke ... name="Ann">`) are method arguments.
    for (k, v) in attrs.iter() {
        let lk = k.to_lowercase();
        if matches!(
            lk.as_str(),
            "component" | "method" | "argumentcollection" | "returnvariable" | "webservice"
                | "username" | "password" | "output"
        ) {
            continue;
        }
        if let Some(e) = v {
            named_args.push((k.clone(), e.clone()));
        }
    }
    for child in pair.into_inner() {
        if child.as_rule() == Rule::cf_invokeargument {
            let iattrs = attrs_of(&child, file);
            let name = get_attr(&iattrs, "name").unwrap_or_default();
            let val = get_attr_expr(&iattrs, "value")
                .unwrap_or(Expression::NullLiteral { loc: l.clone() });
            named_args.push((name, val));
        }
    }

    Statement::Invoke { component, method, arg_collection, named_args, return_var, loc: l }
}

fn lower_cf_query(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let name = get_attr(&attrs, "name");
    let datasource = get_attr_expr(&attrs, "datasource");
    let result = get_attr(&attrs, "result");
    let dbtype = get_attr(&attrs, "dbtype").map(|s| s.to_lowercase());
    let max_rows = get_attr_expr(&attrs, "maxrows");
    let timeout = get_attr_expr(&attrs, "timeout");
    let username = get_attr_expr(&attrs, "username");
    let password = get_attr_expr(&attrs, "password");
    let cached_within = get_attr_expr(&attrs, "cachedwithin");
    let cached_after = get_attr_expr(&attrs, "cachedafter");
    let return_type = get_attr(&attrs, "returntype").map(|s| s.to_lowercase());

    let body_nodes = pair.into_inner()
        .find(|child| child.as_rule() == Rule::query_body)
        .map(|body| lower_query_body(body, file, diag))
        .unwrap_or_default();

    // E006: query without cfqueryparam (skip QoQ).
    let is_qoq = dbtype.as_deref() == Some("query");
    let has_params = query_has_params(&body_nodes);
    if !has_params && !is_qoq {
        diag.warning(codes::E006, file, l.start_line, l.start_col,
            "cfquery without cfqueryparam — potential SQL injection risk");
    }
    if dbtype.as_deref() == Some("hql") {
        diag.warning(
            codes::W003,
            file,
            l.start_line,
            l.start_col,
            "cfquery dbtype=hql (ORM) is not executed by phusion",
        );
    }

    Statement::Query {
        name,
        datasource,
        attribute_collection: get_attr_expr(&attrs, "attributecollection"),
        result,
        dbtype,
        max_rows,
        timeout,
        username,
        password,
        cached_within,
        cached_after,
        return_type,
        body: body_nodes,
        loc: l,
    }
}

fn lower_query_body(body: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Vec<QueryBodyNode> {
    let mut nodes = Vec::new();
    for part in body.into_inner().filter_map(|part| part.into_inner().next()) {
        if part.as_rule() == Rule::query_output {
            if let Some(body) = part.into_inner().find(|p| p.as_rule() == Rule::query_body) {
                nodes.extend(lower_query_body(body, file, diag));
            }
            continue;
        }
        let node = match part.as_rule() {
            Rule::query_param => {
                Some(QueryBodyNode::QueryParam(lower_queryparam(&part.into_inner().next().unwrap(), file)))
            }
            Rule::query_pound => Some(QueryBodyNode::SqlLiteral("#".to_string())),
            Rule::unpaired_pound => {
                let loc = loc_of(&part, file);
                diag.error(codes::E001, file, loc.start_line, loc.start_col, "Invalid pound expression in query");
                None
            }
            Rule::interpolation => Some(QueryBodyNode::SqlExpression(lower_expr(part.into_inner().next().unwrap(), file))),
            Rule::query_set => Some(QueryBodyNode::Control(lower_tag(part.into_inner().next().unwrap(), file, diag))),
            Rule::query_loop => {
                let loc = loc_of(&part, file);
                let attrs = attrs_of(&part, file);
                let kind = lower_loop_kind(&attrs, file, diag, &loc);
                let body = part.into_inner().find(|child| child.as_rule() == Rule::query_body)
                    .map(|body| lower_query_body(body, file, diag))
                    .unwrap_or_default()
                    .into_iter()
                    .map(|fragment| Statement::AppendQuerySql { fragment: Box::new(fragment), loc: loc.clone() })
                    .collect();
                Some(QueryBodyNode::Control(Statement::Loop {
                    kind, body, label: get_attr(&attrs, "label"), loc,
                }))
            }
            Rule::query_sql_text => Some(QueryBodyNode::SqlLiteral(part.as_str().to_string())),
            Rule::query_if => {
                let mut children = part.into_inner().skip(1);
                let condition = parse_tag_expr_body(&children.next().unwrap(), file, diag);
                let body = lower_query_body(children.next().unwrap(), file, diag);
                let mut branches = vec![(condition, body)];
                let mut otherwise = Vec::new();
                for child in children {
                    match child.as_rule() {
                        Rule::query_elseif => {
                            let mut parts = child.into_inner().skip(1);
                            let condition = parse_tag_expr_body(&parts.next().unwrap(), file, diag);
                            let body = lower_query_body(parts.next().unwrap(), file, diag);
                            branches.push((condition, body));
                        }
                        Rule::query_else => {
                            otherwise = lower_query_body(child.into_inner().nth(1).unwrap(), file, diag);
                        }
                        _ => {}
                    }
                }
                Some(QueryBodyNode::Conditional { branches, otherwise })
            }
            _ => None,
        };
        nodes.extend(node);
    }
    nodes
}

fn query_has_params(body: &[QueryBodyNode]) -> bool {
    body.iter().any(|node| match node {
        QueryBodyNode::QueryParam(_) => true,
        QueryBodyNode::Conditional { branches, otherwise } => {
            branches.iter().any(|(_, body)| query_has_params(body)) || query_has_params(otherwise)
        }
        QueryBodyNode::Control(Statement::Loop { body, .. }) => body.iter().any(|stmt| {
            if let Statement::AppendQuerySql { fragment, .. } = stmt {
                query_has_params(std::slice::from_ref(fragment.as_ref()))
            } else {
                false
            }
        }),
        _ => false,
    })
}

fn lower_queryparam(inner: &Pair<Rule>, file: &str) -> QueryParamNode {
    query_param_from_attributes(&attrs_of(inner, file), loc_of(inner, file))
}

pub(super) fn query_param_from_attributes(
    attrs: &[(String, Option<Expression>)],
    loc: SourceLocation,
) -> QueryParamNode {
    let value = get_attr_expr(attrs, "value")
        .unwrap_or(Expression::NullLiteral { loc: loc.clone() });
    let cf_sql_type = get_attr(attrs, "cfsqltype")
        .or_else(|| get_attr(attrs, "sqltype"))
        .unwrap_or_else(|| "CF_SQL_VARCHAR".to_string());
    let boolean_attr = |name| {
        matches!(
            get_attr(attrs, name).as_deref().map(str::to_ascii_lowercase).as_deref(),
            Some("true" | "yes" | "1")
        )
    };
    QueryParamNode {
        value,
        cf_sql_type,
        null: boolean_attr("null"),
        list: boolean_attr("list"),
        separator: get_attr(attrs, "separator"),
        max_length: get_attr_expr(attrs, "maxlength"),
        scale: get_attr_expr(attrs, "scale"),
        loc,
    }
}

fn lower_cf_transaction(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let action = match get_attr(&attrs, "action").as_deref().map(|s| s.to_lowercase()).as_deref() {
        Some("commit") => TransactionAction::Commit,
        Some("rollback") => TransactionAction::Rollback,
        _ => TransactionAction::Begin,
    };
    let isolation = get_attr(&attrs, "isolation").map(|s| s.to_lowercase());
    let body = cf_body_pair(pair)
        .map(|p| lower_body(p, file, diag))
        .unwrap_or_default();
    Statement::Transaction {
        action,
        isolation,
        body,
        loc: l,
    }
}

fn lower_cf_storedproc(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let procedure = get_attr_expr(&attrs, "procedure").unwrap_or_else(|| {
        get_attr(&attrs, "procedure")
            .map(|s| Expression::StringLiteral {
                value: s,
                loc: l.clone(),
            })
            .unwrap_or(Expression::StringLiteral {
                value: String::new(),
                loc: l.clone(),
            })
    });
    let datasource = get_attr_expr(&attrs, "datasource");
    let result = get_attr(&attrs, "result");
    let return_code = get_attr(&attrs, "returncode")
        .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
        .unwrap_or(false);
    let mut params = Vec::new();
    let mut results = Vec::new();
    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::cf_storedproc_body => {
                for part in child.into_inner() {
                    match part.as_rule() {
                        Rule::cf_procparam => {
                            let pl = loc_of(&part, file);
                            let pa = attrs_of(&part, file);
                            let cf_type = match get_attr(&pa, "type")
                                .unwrap_or_else(|| "in".into())
                                .to_lowercase()
                                .as_str()
                            {
                                "out" => ProcParamType::Out,
                                "inout" => ProcParamType::InOut,
                                _ => ProcParamType::In,
                            };
                            params.push(ProcParamNode {
                                cf_type,
                                value: get_attr_expr(&pa, "value"),
                                variable: get_attr(&pa, "variable"),
                                cf_sql_type: get_attr(&pa, "cfsqltype")
                                    .or_else(|| get_attr(&pa, "sqltype"))
                                    .unwrap_or_else(|| "CF_SQL_VARCHAR".into()),
                                null: get_attr(&pa, "null")
                                    .map(|v| v.to_lowercase() == "true")
                                    .unwrap_or(false),
                                db_varname: get_attr(&pa, "dbvarname"),
                                max_length: get_attr_expr(&pa, "maxlength"),
                                scale: get_attr_expr(&pa, "scale"),
                                loc: pl,
                            });
                        }
                        Rule::cf_procresult => {
                            let pl = loc_of(&part, file);
                            let pa = attrs_of(&part, file);
                            results.push(ProcResultNode {
                                name: get_attr(&pa, "name").unwrap_or_else(|| "procresult".into()),
                                result_set: get_attr(&pa, "resultset")
                                    .and_then(|s| s.parse().ok()),
                                max_rows: get_attr_expr(&pa, "maxrows"),
                                loc: pl,
                            });
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    let _ = diag;
    Statement::StoredProc {
        procedure,
        datasource,
        result,
        return_code,
        params,
        results,
        loc: l,
    }
}

fn lower_cf_dbinfo(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::DbInfo {
        name: get_attr_expr(&attrs, "name"),
        info_type: get_attr_expr(&attrs, "type"),
        attribute_collection: get_attr_expr(&attrs, "attributeCollection"),
        datasource: get_attr_expr(&attrs, "datasource"),
        table: get_attr_expr(&attrs, "table"),
        pattern: get_attr_expr(&attrs, "pattern"),
        dbname: get_attr_expr(&attrs, "dbname"),
        loc: l,
    }
}

fn lower_cf_insert(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::Insert {
        datasource: get_attr_expr(&attrs, "datasource"),
        table: get_attr(&attrs, "tablename")
            .or_else(|| get_attr(&attrs, "table"))
            .unwrap_or_default(),
        form_fields: get_attr(&attrs, "formfields"),
        username: get_attr_expr(&attrs, "username"),
        password: get_attr_expr(&attrs, "password"),
        loc: l,
    }
}

fn lower_cf_update(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::Update {
        datasource: get_attr_expr(&attrs, "datasource"),
        table: get_attr(&attrs, "tablename")
            .or_else(|| get_attr(&attrs, "table"))
            .unwrap_or_default(),
        form_fields: get_attr(&attrs, "formfields"),
        username: get_attr_expr(&attrs, "username"),
        password: get_attr_expr(&attrs, "password"),
        loc: l,
    }
}

fn lower_cf_lock(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let name = get_attr_expr(&attrs, "name");
    let scope = get_attr(&attrs, "scope");
    let timeout = get_attr_expr(&attrs, "timeout");
    let lock_type = get_attr(&attrs, "type").unwrap_or_else(|| "exclusive".to_string());
    let body = cf_body_pair(pair)
        .map(|p| lower_body(p, file, diag))
        .unwrap_or_default();
    Statement::Lock { name, scope, timeout, lock_type, body, loc: l }
}

fn lower_cf_application(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    application_from_attributes(&attrs_of(&pair, file), l)
}

pub(super) fn application_from_attributes(attrs: &[(String, Option<Expression>)], loc: SourceLocation) -> Statement {
    let attributes = attrs.iter().filter_map(|(name, _)| {
        get_attr_expr(attrs, name).map(|value| (name.to_ascii_lowercase(), value))
    }).collect();
    Statement::Application { attributes, loc }
}

fn lower_cf_http(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let mut params = Vec::new();
    let push_param = |node: Pair<Rule>, params: &mut Vec<HttpParamNode>| {
        params.push(http_param_from_attributes(&attrs_of(&node, file), loc_of(&node, file)));
    };
    let _ = diag;
    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::cf_http_body => {
                for node in child.into_inner() {
                    if node.as_rule() == Rule::cf_httpparam {
                        push_param(node, &mut params);
                    }
                    // cfif/cfloop around params: parse-only for now (nested params still
                    // load via standalone cf_httpparam → cf_tag when emitted later).
                }
            }
            Rule::cf_httpparam => push_param(child, &mut params),
            _ => {}
        }
    }

    http_from_attributes(&attrs, params, l)
}

pub(super) fn http_from_attributes(
    attrs: &[(String, Option<Expression>)],
    params: Vec<HttpParamNode>,
    loc: SourceLocation,
) -> Statement {
    let options = ["throwonerror", "redirect", "charset", "getasbinary", "file", "path", "useragent"]
        .into_iter()
        .filter_map(|key| get_attr_expr(attrs, key).map(|value| (key.to_owned(), value)))
        .collect();
    Statement::Http {
        method: get_attr(attrs, "method").unwrap_or_else(|| "GET".into()),
        url: get_attr_expr(attrs, "url")
            .unwrap_or(Expression::StringLiteral { value: String::new(), loc: loc.clone() }),
        username: get_attr_expr(attrs, "username"),
        password: get_attr_expr(attrs, "password"),
        timeout: get_attr_expr(attrs, "timeout"),
        result: get_attr(attrs, "result"),
        params,
        options,
        loc,
    }
}

pub(super) fn http_param_from_attributes(
    attrs: &[(String, Option<Expression>)],
    loc: SourceLocation,
) -> HttpParamNode {
    let param_type = get_attr(attrs, "type").unwrap_or_default();
    let value_attr = if param_type.eq_ignore_ascii_case("file") { "file" } else { "value" };
    let value = get_attr_expr(attrs, value_attr)
        .or_else(|| get_attr_expr(attrs, "value"))
        .unwrap_or_else(|| Expression::StringLiteral { value: String::new(), loc: loc.clone() });
    HttpParamNode { param_type, name: get_attr(attrs, "name"), value, loc }
}

fn lower_cf_location(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    location_from_attributes(&attrs_of(&pair, file), l)
}

pub(super) fn location_from_attributes(attrs: &[(String, Option<Expression>)], l: SourceLocation) -> Statement {
    let url = get_attr_expr(attrs, "url")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let add_token = attr_bool(attrs, "addtoken").unwrap_or(false);
    Statement::Location { url, add_token, status_code: get_attr_expr(attrs, "statuscode"), loc: l }
}

fn lower_cf_file(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    file_from_attributes(&attrs, l)
}

pub(super) fn file_from_attributes(attrs: &[(String, Option<Expression>)], loc: SourceLocation) -> Statement {
    let action = match get_attr(attrs, "action").map(|a| a.to_ascii_lowercase()).as_deref() {
        Some("write") => FileAction::Write,
        Some("append") => FileAction::Append,
        Some("delete") => FileAction::Delete,
        Some("move") => FileAction::Move,
        Some("copy") => FileAction::Copy,
        Some("upload") => FileAction::Upload,
        Some("uploadall") => FileAction::UploadAll,
        Some("rename") => FileAction::Rename,
        _ => FileAction::Read,
    };
    Statement::File {
        action,
        file: get_attr_expr(attrs, "file"),
        output: get_attr_expr(attrs, "output"),
        source: get_attr_expr(attrs, "source"),
        destination: get_attr_expr(attrs, "destination"),
        variable: get_attr(attrs, "variable"),
        result: get_attr(attrs, "result"),
        filefield: get_attr_expr(attrs, "filefield"),
        nameconflict: get_attr_expr(attrs, "nameconflict"),
        accept: get_attr_expr(attrs, "accept"),
        strict: get_attr_expr(attrs, "strict"),
        allowed_extensions: get_attr_expr(attrs, "allowedextensions"),
        loc,
    }
}

fn lower_cf_directory(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    directory_from_attributes(&attrs_of(&pair, file), l)
}

pub(super) fn directory_from_attributes(attrs: &[(String, Option<Expression>)], l: SourceLocation) -> Statement {
    let action = match get_attr(attrs, "action").map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("create") => DirectoryAction::Create,
        Some("delete") => DirectoryAction::Delete,
        Some("rename") => DirectoryAction::Rename,
        _ => DirectoryAction::List,
    };
    let directory = get_attr_expr(attrs, "directory")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let name = get_attr(attrs, "name");
    let filter = get_attr_expr(attrs, "filter");
    let new_directory = get_attr_expr(attrs, "newdirectory");
    let recurse = attr_bool(attrs, "recurse").unwrap_or(false);
    Statement::Directory {
        action,
        directory,
        name,
        filter,
        new_directory,
        recurse,
        loc: l,
    }
}

fn lower_cf_mailparam_stmt(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    // Standalone / nested-in-cfif mailparam: keep attrs for a later emit pass.
    let _attrs = attrs_of(&pair, file);
    Statement::ProcessingDirective {
        page_encoding: None,
        suppress_whitespace: None,
        body: Vec::new(),
        loc: l,
    }
}

fn lower_cf_mailpart(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, loc: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    mail_part_from_attributes(&attrs, tag_body_nodes(pair, file, diag), loc)
}

pub(super) fn mail_part_from_attributes(
    attrs: &[(String, Option<Expression>)],
    body: Vec<TemplateNode>,
    loc: SourceLocation,
) -> Statement {
    Statement::MailPart {
        media_type: get_attr_expr(attrs, "type")
            .unwrap_or(Expression::StringLiteral { value: "text/plain".into(), loc: loc.clone() }),
        charset: get_attr_expr(attrs, "charset"),
        wrap_text: get_attr_expr(attrs, "wraptext"),
        body,
        loc,
    }
}

fn lower_cf_mail(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let to = get_attr_expr(&attrs, "to")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let from = get_attr_expr(&attrs, "from")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let subject = get_attr_expr(&attrs, "subject")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let mail_type = get_attr(&attrs, "type").unwrap_or_else(|| "text".to_string());
    let server = get_attr_expr(&attrs, "server");
    let port = get_attr_expr(&attrs, "port");
    let cc = get_attr_expr(&attrs, "cc");
    let bcc = get_attr_expr(&attrs, "bcc");
    let replyto = get_attr_expr(&attrs, "replyto");
    let charset = get_attr_expr(&attrs, "charset");
    let mut params = Vec::new();
    let mut body = Vec::new();
    if let Some(body_pair) = cf_body_pair(pair) {
        for part in pair_markup(body_pair) {
            match part {
                MarkupPart::Leaf(node) if node.as_rule() == Rule::cf_mailparam => {
                    let pl = loc_of(&node, file);
                    let pattrs = attrs_of(&node, file);
                    params.push(MailParamNode {
                        name: get_attr_expr(&pattrs, "name"),
                        value: get_attr_expr(&pattrs, "value"),
                        file: get_attr_expr(&pattrs, "file"),
                        loc: pl,
                    });
                }
                part => body.push(lower_markup_part(part, file, diag)),
            }
        }
    }
    Statement::Mail {
        to,
        from,
        subject,
        mail_type,
        server,
        port,
        cc,
        bcc,
        replyto,
        charset,
        body,
        params,
        loc: l,
    }
}

fn lower_cf_abort(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let status_code = get_attr_expr(&attrs, "statuscode");
    let message = get_attr_expr(&attrs, "message");
    Statement::Abort { status_code, message, loc: l }
}

fn lower_cf_dump(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let var = get_attr_expr(&attrs, "var")
        .unwrap_or(Expression::NullLiteral { loc: l.clone() });
    let label = get_attr_expr(&attrs, "label");
    Statement::Dump { var, label, loc: l }
}

fn lower_cf_log(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    log_from_attributes(&attrs, l)
}

pub(super) fn log_from_attributes(attrs: &[(String, Option<Expression>)], l: SourceLocation) -> Statement {
    let text = get_attr_expr(attrs, "text")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let log_type = get_attr(attrs, "type").unwrap_or_else(|| "Information".to_string());
    let file_attr = get_attr_expr(attrs, "file");
    let application = get_attr_expr(attrs, "application");
    Statement::Log { text, log_type, file: file_attr, application, loc: l }
}

fn lower_cf_header(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    header_from_attributes(&attrs, l)
}

pub(super) fn header_from_attributes(attrs: &[(String, Option<Expression>)], loc: SourceLocation) -> Statement {
    let (name, name_expr) = match get_attr_expr(attrs, "name") {
        Some(Expression::StringLiteral { value, .. }) => (Some(value), None),
        expr => (None, expr),
    };
    Statement::Header {
        name,
        name_expr,
        value: get_attr_expr(attrs, "value"),
        status_code: get_attr_expr(attrs, "statuscode"),
        status_text: get_attr_expr(attrs, "statustext"),
        loc,
    }
}

fn lower_cf_cookie(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    cookie_from_attributes(&attrs_of(&pair, file), l)
}

pub(super) fn cookie_from_attributes(attrs: &[(String, Option<Expression>)], l: SourceLocation) -> Statement {
    let name = get_attr_expr(attrs, "name")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let value = get_attr_expr(attrs, "value")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let expires = get_attr_expr(attrs, "expires");
    let domain = get_attr_expr(attrs, "domain");
    let path = get_attr_expr(attrs, "path");
    let secure = attr_bool(attrs, "secure").unwrap_or(false);
    let httponly = attr_bool(attrs, "httponly").unwrap_or(false);
    Statement::Cookie { name, value, expires, domain, path, secure, httponly, loc: l }
}

fn lower_cf_content(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    content_from_attributes(&attrs_of(&pair, file), l)
}

pub(super) fn content_from_attributes(attrs: &[(String, Option<Expression>)], loc: SourceLocation) -> Statement {
    Statement::Content {
        content_type: get_attr_expr(attrs, "type"),
        reset: get_attr_expr(attrs, "reset"),
        file: get_attr_expr(attrs, "file"),
        delete_file: get_attr_expr(attrs, "deletefile"),
        filename: get_attr_expr(attrs, "filename").or_else(|| get_attr_expr(attrs, "name")),
        variable: get_attr_expr(attrs, "variable"),
        loc,
    }
}

fn lower_cf_script(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    // cf_script contains a script_statement_list
    let stmts_pair = pair.into_inner()
        .find(|p| p.as_rule() == Rule::script_statement_list);
    let stmts = stmts_pair
        .map(|p| crate::parser::script_parser::lower_script_statement_list(p, file, diag))
        .unwrap_or_default();
    if stmts.len() == 1 {
        stmts.into_iter().next().unwrap()
    } else {
        // Transparent multi-statement container (no catch/finally → codegen emits body only)
        Statement::Try {
            body: stmts,
            catches: vec![],
            finally: None,
            loc: l,
        }
    }
}

fn lower_cf_switch(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let discriminant = get_attr_expr(&attrs, "expression").unwrap_or(Expression::StringLiteral {
        value: String::new(),
        loc: l.clone(),
    });

    let mut cases: Vec<SwitchCase> = Vec::new();
    let mut default_body: Option<Vec<Statement>> = None;

    let switch_body = pair
        .into_inner()
        .find(|p| p.as_rule() == Rule::cf_switch_body);
    if let Some(body) = switch_body {
        for child in body.into_inner() {
            match child.as_rule() {
                Rule::cf_case => {
                    let case_attrs = attrs_of(&child, file);
                    let delimiters = get_attr_expr(&case_attrs, "delimiters").unwrap_or(Expression::StringLiteral {
                        value: ",".to_string(),
                        loc: l.clone(),
                    });
                    let mut case_body = child
                        .into_inner()
                        .find(|p| p.as_rule() == Rule::cf_body)
                        .map(|p| lower_body(p, file, diag))
                        .unwrap_or_default();
                    // Tag cases do not fall through — emulate with an explicit break.
                    if !case_body_ends_with_jump(&case_body) {
                        case_body.push(Statement::Break { label: None, loc: l.clone() });
                    }
                    let value = get_attr_expr(&case_attrs, "value").unwrap_or(Expression::StringLiteral {
                        value: String::new(),
                        loc: l.clone(),
                    });
                    cases.push(SwitchCase {
                        values: vec![value],
                        delimiters: Some(delimiters),
                        body: case_body,
                    });
                }
                Rule::cf_defaultcase => {
                    default_body = Some(
                        child
                            .into_inner()
                            .find(|p| p.as_rule() == Rule::cf_body)
                            .map(|p| lower_body(p, file, diag))
                            .unwrap_or_default(),
                    );
                }
                _ => {}
            }
        }
    }

    Statement::Switch {
        discriminant,
        cases,
        default: default_body,
        loc: l,
    }
}

fn case_body_ends_with_jump(body: &[Statement]) -> bool {
    matches!(
        body.last(),
        Some(
            Statement::Break { .. }
                | Statement::Continue { .. }
                | Statement::Return { .. }
                | Statement::Return_ { .. }
                | Statement::Throw { .. }
                | Statement::Rethrow { .. }
                | Statement::Abort { .. }
        )
    )
}

fn lower_cf_savecontent(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let attrs = attrs_of(&pair, file);
    let variable = get_attr_expr(&attrs, "variable").unwrap_or_else(|| {
        Expression::StringLiteral {
            value: get_attr(&attrs, "variable").unwrap_or_else(|| "cfsavecontent".to_string()),
            loc: l.clone(),
        }
    });
    let body = match cf_body_pair(pair.clone()) {
        Some(b) => lower_body_as_template(b, file, diag),
        None => Vec::new(),
    };
    Statement::SaveContent {
        variable,
        body,
        append: get_attr_expr(&attrs, "append"),
        trim: get_attr_expr(&attrs, "trim"),
        loc: l,
    }
}

fn lower_cf_silent(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let body = pair
        .into_inner()
        .find(|p| p.as_rule() == Rule::cf_body)
        .map(|p| lower_body_as_template(p, file, diag))
        .unwrap_or_default();
    Statement::Silent { body, loc: l }
}

fn lower_cf_setting(
    pair: Pair<Rule>,
    file: &str,
    _diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    setting_from_attributes(&attrs_of(&pair, file), l)
}

pub(super) fn setting_from_attributes(attrs: &[(String, Option<Expression>)], l: SourceLocation) -> Statement {
    let parse_bool = |name: &str| {
        get_attr(attrs, name).map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
    };
    Statement::Setting {
        enable_cfoutput_only: parse_bool("enablecfoutputonly"),
        show_debug_output: parse_bool("showdebugoutput"),
        request_timeout: get_attr_expr(attrs, "requesttimeout"),
        loc: l,
    }
}

fn lower_cf_exit(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let method = get_attr(&attrs, "method");
    Statement::Exit { method, loc: l }
}

fn parse_bool_attr(attrs: &[(String, Option<Expression>)], name: &str) -> Option<bool> {
    get_attr(attrs, name).map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
}

fn tag_body_nodes(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Vec<TemplateNode> {
    match cf_body_pair(pair.clone()) {
        Some(b) => lower_body_as_template(b, file, diag),
        None => Vec::new(),
    }
}

fn lower_cf_sleep(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let time = get_attr_expr(&attrs, "time").unwrap_or(Expression::NumberLiteral {
        value: 0.0,
        loc: l.clone(),
    });
    Statement::Sleep { time, loc: l }
}

fn lower_cf_xml(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let attrs = attrs_of(&pair, file);
    let variable = get_attr_expr(&attrs, "variable").unwrap_or_else(|| Expression::StringLiteral {
        value: get_attr(&attrs, "variable").unwrap_or_else(|| "cfxml".to_string()),
        loc: l.clone(),
    });
    let case_sensitive = parse_bool_attr(&attrs, "casesensitive").unwrap_or(false);
    let body = tag_body_nodes(pair, file, diag);
    Statement::Xml {
        variable,
        case_sensitive,
        body,
        loc: l,
    }
}

fn lower_cf_htmlhead(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::HtmlHead {
        text: get_attr_expr(&attrs, "text"),
        body: tag_body_nodes(pair, file, diag),
        loc: l,
    }
}

fn lower_cf_htmlbody(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::HtmlBody {
        text: get_attr_expr(&attrs, "text"),
        position: get_attr(&attrs, "position"),
        body: tag_body_nodes(pair, file, diag),
        loc: l,
    }
}

fn lower_cf_execute(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let attrs = attrs_of(&pair, file);
    let name = get_attr_expr(&attrs, "name").unwrap_or(Expression::StringLiteral {
        value: String::new(),
        loc: l.clone(),
    });
    Statement::Execute {
        name,
        arguments: get_attr_expr(&attrs, "arguments"),
        variable: get_attr_expr(&attrs, "variable"),
        output_file: get_attr_expr(&attrs, "outputfile"),
        timeout: get_attr_expr(&attrs, "timeout"),
        body: tag_body_nodes(pair, file, diag),
        loc: l,
    }
}

fn lower_cf_timer(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::Timer {
        label: get_attr_expr(&attrs, "label"),
        timer_type: get_attr(&attrs, "type"),
        body: tag_body_nodes(pair, file, diag),
        loc: l,
    }
}

fn lower_cf_trace(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::Trace {
        text: get_attr_expr(&attrs, "text"),
        var: get_attr_expr(&attrs, "var"),
        category: get_attr_expr(&attrs, "category"),
        trace_type: get_attr(&attrs, "type"),
        inline: parse_bool_attr(&attrs, "inline").unwrap_or(false),
        abort: parse_bool_attr(&attrs, "abort").unwrap_or(false),
        body: tag_body_nodes(pair, file, diag),
        loc: l,
    }
}

fn lower_cf_processingdirective(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::ProcessingDirective {
        page_encoding: get_attr(&attrs, "pageencoding"),
        suppress_whitespace: parse_bool_attr(&attrs, "suppresswhitespace"),
        body: tag_body_nodes(pair, file, diag),
        loc: l,
    }
}

fn lower_cf_wddx(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let action = get_attr(&attrs, "action").unwrap_or_else(|| "cfml2wddx".to_string());
    let input = get_attr_expr(&attrs, "input").unwrap_or(Expression::NullLiteral { loc: l.clone() });
    Statement::Wddx {
        action,
        input,
        output: get_attr_expr(&attrs, "output"),
        top_level_variable: get_attr_expr(&attrs, "toplevelvariable"),
        loc: l,
    }
}

pub(super) fn timeout_from_attributes(
    attrs: &[(String, Option<Expression>)], body: Vec<TemplateNode>, loc: SourceLocation,
) -> Statement {
    Statement::Timeout {
        timespan: get_attr_expr(attrs, "timespan"),
        on_timeout: get_attr_expr(attrs, "ontimeout"),
        on_error: get_attr_expr(attrs, "onerror"),
        body,
        loc,
    }
}

fn lower_cf_thread(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::Thread {
        name: get_attr_expr(&attrs, "name"),
        action: get_attr(&attrs, "action"),
        duration: get_attr_expr(&attrs, "duration"),
        timeout: get_attr_expr(&attrs, "timeout"),
        body: tag_body_nodes(pair, file, diag),
        loc: l,
    }
}

fn lower_cf_zip(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let action = get_attr(&attrs, "action").unwrap_or_else(|| "zip".to_string());
    let file_expr = get_attr_expr(&attrs, "file").unwrap_or(Expression::StringLiteral {
        value: String::new(),
        loc: l.clone(),
    });
    let recurse = parse_bool_attr(&attrs, "recurse").unwrap_or(false);
    let mut params = Vec::new();
    for child in pair.into_inner() {
        if child.as_rule() == Rule::cf_zipparam {
            let pl = loc_of(&child, file);
            let pattrs = attrs_of(&child, file);
            params.push(ZipParamNode {
                source: get_attr_expr(&pattrs, "source"),
                entry_path: get_attr_expr(&pattrs, "entrypath"),
                content: get_attr_expr(&pattrs, "content"),
                recurse: parse_bool_attr(&pattrs, "recurse").unwrap_or(false),
                filter: get_attr_expr(&pattrs, "filter"),
                loc: pl,
            });
        }
    }
    Statement::Zip {
        action,
        file: file_expr,
        source: get_attr_expr(&attrs, "source"),
        destination: get_attr_expr(&attrs, "destination"),
        entry_path: get_attr_expr(&attrs, "entrypath"),
        filter: get_attr_expr(&attrs, "filter"),
        variable: get_attr_expr(&attrs, "variable")
            .or_else(|| get_attr_expr(&attrs, "name")),
        recurse,
        params,
        loc: l,
    }
}

fn lower_cf_ftp(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let action = get_attr(&attrs, "action").unwrap_or_else(|| "listDir".to_string());
    // Nested cfftpparam rarely used for simple get/put; attrs cover the common path.
    let _ = pair;
    Statement::Ftp {
        action,
        server: get_attr_expr(&attrs, "server"),
        username: get_attr_expr(&attrs, "username"),
        password: get_attr_expr(&attrs, "password"),
        port: get_attr_expr(&attrs, "port"),
        timeout: get_attr_expr(&attrs, "timeout"),
        passive: parse_bool_attr(&attrs, "passive"),
        secure: parse_bool_attr(&attrs, "secure").unwrap_or(false)
            || parse_bool_attr(&attrs, "ssl").unwrap_or(false),
        local_file: get_attr_expr(&attrs, "localfile"),
        remote_file: get_attr_expr(&attrs, "remotefile")
            .or_else(|| get_attr_expr(&attrs, "item")),
        directory: get_attr_expr(&attrs, "directory"),
        existing: get_attr_expr(&attrs, "existing"),
        new_name: get_attr_expr(&attrs, "new"),
        result: get_attr(&attrs, "result"),
        name: get_attr(&attrs, "name").or_else(|| get_attr(&attrs, "connection")),
        loc: l,
    }
}

fn lower_cf_ldap(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let action = get_attr(&attrs, "action").unwrap_or_else(|| "query".to_string());
    let server = get_attr_expr(&attrs, "server").unwrap_or(Expression::StringLiteral {
        value: String::new(),
        loc: l.clone(),
    });
    let is_query = action.eq_ignore_ascii_case("query");
    Statement::Ldap {
        action,
        server,
        port: get_attr_expr(&attrs, "port"),
        username: get_attr_expr(&attrs, "username"),
        password: get_attr_expr(&attrs, "password"),
        start: get_attr_expr(&attrs, "start")
            .or_else(|| get_attr_expr(&attrs, "basedn")),
        filter: get_attr_expr(&attrs, "filter"),
        attributes: get_attr_expr(&attrs, "attributes"),
        scope: get_attr(&attrs, "scope"),
        // Non-query: `name` often holds the DN when `dn` is absent.
        dn: get_attr_expr(&attrs, "dn").or_else(|| {
            if is_query {
                None
            } else {
                get_attr_expr(&attrs, "name")
            }
        }),
        // Query: `name` is the result variable.
        name: if is_query {
            get_attr(&attrs, "name")
        } else {
            None
        },
        loc: l,
    }
}

fn lower_cf_fileupload(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    Statement::FileUpload {
        name: get_attr(&attrs, "name"),
        url: get_attr_expr(&attrs, "url"),
        max_files: get_attr_expr(&attrs, "maxfileselect")
            .or_else(|| get_attr_expr(&attrs, "maxfiles")),
        max_file_size: get_attr_expr(&attrs, "maxfilesize"),
        extension_filter: get_attr_expr(&attrs, "extensionfilter")
            .or_else(|| get_attr_expr(&attrs, "accept")),
        label: get_attr_expr(&attrs, "uploadbuttonlabel")
            .or_else(|| get_attr_expr(&attrs, "title")),
        loc: l,
    }
}

fn lower_cf_image(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let raw = attrs_of(&pair, file);
    let action = get_attr(&raw, "action").unwrap_or_else(|| "read".to_string());
    Statement::Image {
        action,
        attrs: attrs_to_expr_pairs(raw, &l),
        loc: l,
    }
}

fn lower_cf_feed(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let raw = attrs_of(&pair, file);
    let action = get_attr(&raw, "action").unwrap_or_else(|| "read".to_string());
    Statement::Feed {
        action,
        attrs: attrs_to_expr_pairs(raw, &l),
        loc: l,
    }
}

fn lower_cf_spreadsheet(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let raw = attrs_of(&pair, file);
    let action = get_attr(&raw, "action").unwrap_or_else(|| "read".to_string());
    Statement::Spreadsheet {
        action,
        attrs: attrs_to_expr_pairs(raw, &l),
        loc: l,
    }
}

/// `<cfschedule>` → `\Cf\Schedule` (cron.php ticks due tasks).
fn lower_cf_schedule(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let raw = attrs_of(&pair, file);
    let action = get_attr(&raw, "action").unwrap_or_else(|| "update".into());
    Statement::Service {
        class: "Schedule".into(),
        action,
        attrs: attrs_to_expr_pairs(raw, &l),
        body: vec![],
        result: None,
        loc: l,
    }
}

/// `<cfcollection>` / `<cfindex>` / `<cfsearch>` → `\Cf\Search::run`
fn lower_cf_search_service(
    pair: Pair<Rule>,
    file: &str,
    kind: &str,
    l: SourceLocation,
) -> Statement {
    let raw = attrs_of(&pair, file);
    let result = match kind {
        "search" => get_attr(&raw, "name"),
        "collection" => {
            let action = get_attr(&raw, "action").unwrap_or_else(|| "list".to_string());
            if action.eq_ignore_ascii_case("list") || action.eq_ignore_ascii_case("categorylist") {
                get_attr(&raw, "name")
            } else {
                None
            }
        }
        _ => None,
    };
    Statement::Service {
        class: "Search".into(),
        action: kind.into(),
        attrs: attrs_to_expr_pairs(raw, &l),
        body: vec![],
        result,
        loc: l,
    }
}

/// Idiomatic cfreport → `\Cf\Report` (html/pdf/excel/csv; not CFR/Crystal).
fn lower_cf_report(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let raw = attrs_of(&pair, file);
    let result = get_attr(&raw, "name");
    let mut attrs = attrs_to_expr_pairs(raw, &l);
    let mut param_entries: Vec<(Expression, Expression)> = Vec::new();
    for child in pair.into_inner() {
        if child.as_rule() != Rule::cf_reportparam {
            continue;
        }
        let pl = loc_of(&child, file);
        let pattrs = attrs_of(&child, file);
        // name/value input params (chart=/subreport= ignored — Adobe Report Builder only)
        let Some(pname) = get_attr(&pattrs, "name") else {
            continue;
        };
        if pname.is_empty() {
            continue;
        }
        let value = get_attr_expr(&pattrs, "value").unwrap_or(Expression::StringLiteral {
            value: String::new(),
            loc: pl.clone(),
        });
        param_entries.push((
            Expression::StringLiteral {
                value: pname,
                loc: pl.clone(),
            },
            value,
        ));
    }
    if !param_entries.is_empty() {
        attrs.push((
            "params".into(),
            Expression::StructLiteral {
                entries: param_entries,
                loc: l.clone(),
            },
        ));
    }
    Statement::Service {
        class: "Report".into(),
        action: "run".into(),
        attrs,
        body: vec![],
        result,
        loc: l,
    }
}

fn lower_cf_cache(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let raw = attrs_of(&pair, file);
    let action = get_attr(&raw, "action").unwrap_or_else(|| "cache".to_string());
    let body = cf_body_pair(pair)
        .map(|p| lower_body_as_template(p, file, diag))
        .unwrap_or_default();
    Statement::Service {
        class: "Cache".into(),
        action,
        attrs: attrs_to_expr_pairs(raw, &l),
        body,
        result: None,
        loc: l,
    }
}

fn lower_cf_error(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let raw = attrs_of(&pair, file);
    Statement::Service {
        class: "ErrorPage".into(),
        action: String::new(),
        attrs: attrs_to_expr_pairs(raw, &l),
        body: vec![],
        result: None,
        loc: l,
    }
}

fn lower_cf_mailbox(pair: Pair<Rule>, file: &str, class: &str, l: SourceLocation) -> Statement {
    let raw = attrs_of(&pair, file);
    let action = get_attr(&raw, "action").unwrap_or_else(|| "getHeader".to_string());
    let result = get_attr(&raw, "name");
    Statement::Service {
        class: class.into(),
        action,
        attrs: attrs_to_expr_pairs(raw, &l),
        body: vec![],
        result,
        loc: l,
    }
}

fn lower_cf_auth(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    action: &str,
    l: SourceLocation,
) -> Statement {
    let raw = attrs_of(&pair, file);
    let body = cf_body_pair(pair)
        .map(|p| lower_body_as_template(p, file, diag))
        .unwrap_or_default();
    Statement::Service {
        class: "Auth".into(),
        action: action.into(),
        attrs: attrs_to_expr_pairs(raw, &l),
        body,
        result: None,
        loc: l,
    }
}

fn lower_cf_pdf(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let raw = attrs_of(&pair, file);
    let action = get_attr(&raw, "action").unwrap_or_else(|| "write".to_string());
    let result = get_attr(&raw, "name");
    let body = cf_body_pair(pair)
        .map(|p| lower_body_as_template(p, file, diag))
        .unwrap_or_default();
    Statement::Service {
        class: "Pdf".into(),
        action,
        attrs: attrs_to_expr_pairs(raw, &l),
        body,
        result,
        loc: l,
    }
}

fn lower_cf_pdf_document(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let raw = attrs_of(&pair, file);
    let result = get_attr(&raw, "name");
    let body = cf_body_pair(pair.clone())
        .map(|p| lower_body_as_template(p, file, diag))
        .unwrap_or_default();
    Statement::Service {
        class: "Pdf".into(),
        action: "document".into(),
        attrs: attrs_to_expr_pairs(raw, &l),
        body,
        result,
        loc: l,
    }
}

fn lower_cf_pdf_fragment(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let raw = attrs_of(&pair, file);
    let body = cf_body_pair(pair.clone())
        .map(|p| lower_body_as_template(p, file, diag))
        .unwrap_or_default();
    Statement::Service {
        class: "Pdf".into(),
        action: "fragment".into(),
        attrs: attrs_to_expr_pairs(raw, &l),
        body,
        result: None,
        loc: l,
    }
}

fn ui_kind_from_rule(rule: Rule) -> &'static str {
    match rule {
        Rule::cf_form => "form",
        Rule::cf_input => "input",
        Rule::cf_select => "select",
        Rule::cf_textarea => "textarea",
        Rule::cf_button => "button",
        Rule::cf_slider => "slider",
        Rule::cf_grid => "grid",
        Rule::cf_gridcolumn => "gridcolumn",
        Rule::cf_gridrow => "gridrow",
        Rule::cf_gridupdate => "gridupdate",
        Rule::cf_tree => "tree",
        Rule::cf_treeitem => "treeitem",
        Rule::cf_calendar => "calendar",
        Rule::cf_chart => "chart",
        Rule::cf_div => "div",
        Rule::cf_window => "window",
        Rule::cf_layout => "layout",
        Rule::cf_layoutarea => "layoutarea",
        Rule::cf_pod => "pod",
        Rule::cf_tooltip => "tooltip",
        Rule::cf_progressbar => "progressbar",
        Rule::cf_messagebox => "messagebox",
        Rule::cf_map => "map",
        Rule::cf_mapitem => "mapitem",
        Rule::cf_menu => "menu",
        Rule::cf_menuitem => "menuitem",
        Rule::cf_mediaplayer => "mediaplayer",
        Rule::cf_ajaxproxy => "ajaxproxy",
        Rule::cf_ajaximport => "ajaximport",
        Rule::cf_objectcache => "objectcache",
        Rule::cf_ntauthenticate => "ntauthenticate",
        _ => "widget",
    }
}

fn attrs_to_expr_pairs(
    attrs: Vec<(String, Option<Expression>)>,
    loc: &SourceLocation,
) -> Vec<(String, Expression)> {
    attrs
        .into_iter()
        .map(|(k, v)| {
            let expr = v.unwrap_or(Expression::BoolLiteral {
                value: true,
                loc: loc.clone(),
            });
            (k.to_lowercase(), expr)
        })
        .collect()
}

fn lower_cf_ui_widget(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let rule = pair.as_rule();
    let kind = ui_kind_from_rule(rule).to_string();
    let attrs = attrs_to_expr_pairs(attrs_of(&pair, file), &l);

    // `<cfchart>` nests `cf_chartseries` / `cf_chartdata`, not a plain `cf_body`.
    let body = if rule == Rule::cf_chart {
        let mut nodes = Vec::new();
        for part in pair_markup(pair) {
            match part {
                MarkupPart::Leaf(child) if child.as_rule() == Rule::cf_chartseries => {
                    let sl = loc_of(&child, file);
                    let sattrs = attrs_to_expr_pairs(attrs_of(&child, file), &sl);
                    let mut series_body = Vec::new();
                    for part in pair_markup(child) {
                        match part {
                            MarkupPart::Leaf(gc) if gc.as_rule() == Rule::cf_chartdata => {
                                let dl = loc_of(&gc, file);
                                let dattrs = attrs_to_expr_pairs(attrs_of(&gc, file), &dl);
                                series_body.push(TemplateNode::CfTag {
                                    stmt: Box::new(Statement::UiWidget {
                                        kind: "chartdata".into(),
                                        attrs: dattrs,
                                        body: vec![],
                                        loc: dl.clone(),
                                    }),
                                    loc: dl,
                                });
                            }
                            MarkupPart::Leaf(pair) if !is_template_child(&pair) => {}
                            part => series_body.push(lower_markup_part(part, file, diag)),
                        }
                    }
                    nodes.push(TemplateNode::CfTag {
                        stmt: Box::new(Statement::UiWidget {
                            kind: "chartseries".into(),
                            attrs: sattrs,
                            body: series_body,
                            loc: sl.clone(),
                        }),
                        loc: sl,
                    });
                }
                MarkupPart::Leaf(pair) if !is_template_child(&pair) => {},
                part => nodes.push(lower_markup_part(part, file, diag)),
            }
        }
        nodes
    } else {
        tag_body_nodes(pair, file, diag)
    };

    Statement::UiWidget {
        kind,
        attrs,
        body,
        loc: l,
    }
}
