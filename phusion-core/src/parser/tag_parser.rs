/// Tag CST → AST lowerer.
///
/// Walks Pest `Pair<Rule>` nodes produced from `cf_tag` rules and builds
/// typed `Statement` / `TemplateNode` AST nodes.
use pest::iterators::Pair;

use crate::ast::nodes::*;
use crate::diagnostics::{codes, DiagnosticCollector};
use crate::parser::Rule;
use crate::parser::expr_parser::{
    get_attr, get_attr_expr, lower_attribute_list, lower_expr,
    lower_interpolated_text_with_span, lower_variable,
};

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
        Rule::cf_break => Statement::Break { loc: l },
        Rule::cf_continue => Statement::Continue { loc: l },
        Rule::cf_function => lower_cf_function(inner, file, diag, l),
        Rule::cf_argument => lower_cf_argument(inner, file, diag, l),
        Rule::cf_return => lower_cf_return(inner, file, diag, l),
        Rule::cf_component => lower_cf_component(inner, file, diag, l),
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
        Rule::cf_mailpart | Rule::cf_admin => {
            // Parse-ok no-ops (Lucee admin / multipart bodies) — avoid hard E002 noise.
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
        Rule::cf_flush => Statement::Flush { interval: None, loc: l },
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
    pair.into_inner()
        .filter(|p| {
            matches!(
                p.as_rule(),
                Rule::template_node | Rule::cf_tag | Rule::cf_custom_tag | Rule::html_literal
            )
        })
        .flat_map(|node| lower_template_node(node, file, diag))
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
        Rule::cf_custom_tag => {
            let l = loc_of(&pair, file);
            vec![lower_custom_tag_stmt(pair, file, diag, l)]
        }
        Rule::html_literal => {
            let l = loc_of(&pair, file);
            vec![Statement::Expr {
                expr: Expression::StringLiteral {
                    value: pair.as_str().replace("##", "#"),
                    loc: l.clone(),
                },
                loc: l,
            }]
        }
        Rule::cf_script => vec![lower_tag(pair, file, diag)],
        _ => vec![],
    }
}

fn lower_one_template_node(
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
        Rule::html_literal => TemplateNode::HtmlLiteral {
            text: inner.as_str().replace("##", "#"),
            loc: l,
        },
        Rule::cf_tag => TemplateNode::CfTag {
            stmt: Box::new(lower_tag(inner, file, diag)),
            loc: l,
        },
        Rule::cf_custom_tag => TemplateNode::CfTag {
            stmt: Box::new(lower_custom_tag_stmt(inner, file, diag, l.clone())),
            loc: l,
        },
        _ => TemplateNode::HtmlLiteral {
            text: inner.as_str().to_string(),
            loc: l,
        },
    }
}

/// Lower a `cf_body` pair to Vec<TemplateNode>.
pub fn lower_body_as_template(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Vec<TemplateNode> {
    pair.into_inner()
        .filter(|p| matches!(p.as_rule(), Rule::template_node | Rule::cf_mailparam))
        .map(|node| lower_one_template_node(node, file, diag))
        .collect()
}

// ─── Helper: location ────────────────────────────────────────────────────────

fn loc_of(pair: &Pair<Rule>, file: &str) -> SourceLocation {
    let span = pair.as_span();
    let (sl, sc) = span.start_pos().line_col();
    let (el, ec) = span.end_pos().line_col();
    SourceLocation::new(file, sl as u32, sc as u32, el as u32, ec as u32)
}

// ─── Helper: extract attribute_list from tag inner ───────────────────────────

fn attrs_of(pair: &Pair<Rule>, file: &str) -> Vec<(String, Option<Expression>)> {
    pair.clone()
        .into_inner()
        .find(|p| p.as_rule() == Rule::attribute_list)
        .map(|p| lower_attribute_list(p, file))
        .unwrap_or_default()
}

/// Whitespace that directly follows a custom tag / cfmodule start tag's `>` (kept verbatim).
fn open_ws_node(pair: &Pair<Rule>, file: &str) -> Option<TemplateNode> {
    let g = pair
        .clone()
        .into_inner()
        .find(|p| p.as_rule() == Rule::tag_open_gt)?;
    let text = g.as_str().get(1..).unwrap_or("").to_string();
    if text.is_empty() {
        return None;
    }
    let l = loc_of(&g, file);
    Some(TemplateNode::HtmlLiteral { text, loc: l })
}

/// Lower a tag body, re-attaching the leading whitespace captured by `tag_open_gt`.
fn lower_tag_body_with_ws(
    tag: &Pair<Rule>,
    body: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Vec<TemplateNode> {
    let mut nodes: Vec<TemplateNode> = open_ws_node(tag, file).into_iter().collect();
    nodes.extend(lower_body_as_template(body, file, diag));
    nodes
}

fn cf_body_pair(pair: Pair<Rule>) -> Option<Pair<Rule>> {
    pair.into_inner()
        .find(|p| matches!(p.as_rule(), Rule::cf_body | Rule::cf_mail_body))
}

// ─── Individual tag lowerers ─────────────────────────────────────────────────

fn lower_cf_set(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let raw = pair.as_str().to_string();
    let body = pair
        .into_inner()
        .find(|p| p.as_rule() == Rule::cf_set_body)
        .map(|p| p.as_str().trim().to_string())
        .unwrap_or_default();

    if body.is_empty() {
        return Statement::ErrorNode {
            message: "cfset: empty body".to_string(),
            raw,
            loc: l,
        };
    }

    // Prefer `lhs = expr`; fall back to expression statement.
    if let Some(eq) = find_assignment_eq(&body) {
        let mut lhs = body[..eq].trim();
        let mut rhs_owned = body[eq + 1..].trim().to_string();
        // Compound assignment in tag form: &=, +=, -=, *=, /=, %=
        if let Some(op) = lhs.chars().last().filter(|c| matches!(c, '&' | '+' | '-' | '*' | '/' | '%')) {
            let base = lhs[..lhs.len() - 1].trim_end();
            if !base.is_empty() {
                rhs_owned = format!("({}) {} ({})", base, op, rhs_owned);
                lhs = base;
            }
        }
        let rhs = rhs_owned.as_str();
        // `<cfset var x = 1>` declares a function-local (same as script `var x = 1`).
        let mut var_decl = false;
        if lhs.len() > 4
            && lhs[..3].eq_ignore_ascii_case("var")
            && lhs[3..].starts_with(char::is_whitespace)
        {
            lhs = lhs[3..].trim_start();
            var_decl = true;
        }
        if var_decl
            && !lhs.is_empty()
            && lhs.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            if let Some(value) = crate::parser::parse_expression_str(rhs, file) {
                return Statement::Set {
                    target: Expression::Variable {
                        scope: Some("local".to_string()),
                        name: lhs.to_string(),
                        path: vec![],
                        loc: l.clone(),
                    },
                    value,
                    loc: l,
                };
            }
        }
        if let (Some(target), Some(value)) = (
            parse_cf_set_lhs(lhs, file, &l),
            crate::parser::parse_expression_str(rhs, file),
        ) {
            return Statement::Set {
                target,
                value,
                loc: l,
            };
        }
    }

    if let Some(expr) = crate::parser::parse_expression_str(&body, file) {
        return Statement::Expr { expr, loc: l };
    }

    Statement::ErrorNode {
        message: format!("cfset: could not parse body: {}", body),
        raw,
        loc: l,
    }
}

fn lower_cf_param(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let name_expr = get_attr_expr(&attrs, "name");
    let name = get_attr(&attrs, "name").unwrap_or_default();
    let type_hint = get_attr(&attrs, "type");
    let default = get_attr_expr(&attrs, "default");
    let min = get_attr_expr(&attrs, "min");
    let max = get_attr_expr(&attrs, "max");
    // Typed cfparam without default treats missing as an error (Adobe/Lucee).
    let required = get_attr(&attrs, "required")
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
    let pair_str = pair.as_str().to_string();
    let pair_start = pair.as_span().start();
    let children: Vec<Pair<Rule>> = pair.into_inner().collect();

    let attrs = children
        .iter()
        .find(|p| p.as_rule() == Rule::attribute_list)
        .map(|p| lower_attribute_list(p.clone(), file))
        .unwrap_or_default();

    let attr_end_rel = children
        .iter()
        .find(|p| p.as_rule() == Rule::attribute_list)
        .map(|p| p.as_span().end().saturating_sub(pair_start))
        .unwrap_or(9); // "<cfoutput".len()

    let body_rel_start = pair_str[attr_end_rel..]
        .find('>')
        .map(|idx| attr_end_rel + idx + 1)
        .unwrap_or(attr_end_rel);
    let close_tag_len = "</cfoutput>".len();
    let body_rel_end = pair_str.len().saturating_sub(close_tag_len).max(body_rel_start);

    let interp = children.into_iter().find(|p| p.as_rule() == Rule::interpolated_text);
    let body = interp
        .map(|p| {
            lower_interpolated_text_with_span(
                p,
                &pair_str[body_rel_start..body_rel_end],
                pair_start + body_rel_start,
                file,
                diag,
            )
        })
        .unwrap_or_default();
    Statement::Output {
        body,
        query: get_attr(&attrs, "query"),
        group: get_attr(&attrs, "group"),
        start_row: get_attr_expr(&attrs, "startrow"),
        max_rows: get_attr_expr(&attrs, "maxrows"),
        loc: l,
    }
}

fn parse_tag_expr_body(pair: &Pair<Rule>, file: &str, l: &SourceLocation) -> Expression {
    let raw = pair.as_str().trim();
    if raw.is_empty() {
        return Expression::BoolLiteral {
            value: false,
            loc: l.clone(),
        };
    }
    crate::parser::parse_expression_str(raw, file).unwrap_or(Expression::BoolLiteral {
        value: false,
        loc: l.clone(),
    })
}

fn find_assignment_eq(s: &str) -> Option<usize> {
    let mut in_dq = false;
    let mut in_sq = false;
    let mut depth = 0i32;
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if c == '"' && !in_sq {
            in_dq = !in_dq;
        } else if c == '\'' && !in_dq {
            in_sq = !in_sq;
        } else if !in_dq && !in_sq {
            match c {
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                '=' if depth == 0 => {
                    let prev = if i > 0 { bytes[i - 1] as char } else { '\0' };
                    let next = bytes.get(i + 1).map(|b| *b as char).unwrap_or('\0');
                    if prev != '<' && prev != '>' && prev != '!' && next != '=' {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn parse_cf_set_lhs(lhs: &str, file: &str, l: &SourceLocation) -> Option<Expression> {
    crate::parser::parse_expression_str(lhs, file).or_else(|| {
        Some(Expression::Variable {
            scope: None,
            name: lhs.to_string(),
            path: vec![],
            loc: l.clone(),
        })
    })
}

fn lower_cf_if(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let children: Vec<_> = pair.into_inner().collect();

    let condition = children
        .iter()
        .find(|p| p.as_rule() == Rule::cf_tag_expr_body)
        .map(|p| parse_tag_expr_body(p, file, &l))
        .unwrap_or(Expression::BoolLiteral {
            value: false,
            loc: l.clone(),
        });

    // cf_body is the consequent
    let consequent_body = children.iter()
        .find(|p| p.as_rule() == Rule::cf_body)
        .cloned()
        .map(|p| lower_body(p, file, diag))
        .unwrap_or_default();

    let mut alternates = Vec::new();
    let mut else_body = None;

    for child in &children {
        match child.as_rule() {
            Rule::cf_elseif => {
                let inner: Vec<_> = child.clone().into_inner().collect();
                let elseif_cond = inner
                    .iter()
                    .find(|p| p.as_rule() == Rule::cf_tag_expr_body)
                    .map(|p| parse_tag_expr_body(p, file, &l))
                    .unwrap_or(Expression::BoolLiteral {
                        value: false,
                        loc: l.clone(),
                    });
                let elseif_body = inner.iter()
                    .find(|p| p.as_rule() == Rule::cf_body)
                    .cloned()
                    .map(|p| lower_body(p, file, diag))
                    .unwrap_or_default();
                alternates.push(ElseIf { condition: elseif_cond, body: elseif_body });
            }
            Rule::cf_else => {
                let body = child.clone().into_inner()
                    .find(|p| p.as_rule() == Rule::cf_body)
                    .map(|p| lower_body(p, file, diag))
                    .unwrap_or_default();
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

    // Determine loop variant from attributes present
    let kind = if get_attr(&attrs, "index").is_some() && get_attr_expr(&attrs, "from").is_some() {
        // Index loop
        let var = get_attr(&attrs, "index").unwrap_or_else(|| "i".to_string());
        let from = get_attr_expr(&attrs, "from")
            .unwrap_or(Expression::NumberLiteral { value: 1.0, loc: l.clone() });
        let to = get_attr_expr(&attrs, "to")
            .unwrap_or(Expression::NumberLiteral { value: 1.0, loc: l.clone() });
        let step = get_attr_expr(&attrs, "step");
        LoopKind::Index { var, from, to, step }

    } else if get_attr_expr(&attrs, "list").is_some() {
        // List loop
        let var = get_attr(&attrs, "index").unwrap_or_else(|| "item".to_string());
        let list = get_attr_expr(&attrs, "list")
            .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
        let delim = get_attr_expr(&attrs, "delimiters");
        LoopKind::List { var, list, delim }

    } else if get_attr_expr(&attrs, "array").is_some() {
        // Array loop — modern CF: item=element, index=1-based position.
        let has_item = get_attr(&attrs, "item").is_some();
        let has_index = get_attr(&attrs, "index").is_some();
        let (var, index_var) = if has_item && has_index {
            (
                get_attr(&attrs, "item").unwrap(),
                Some(get_attr(&attrs, "index").unwrap()),
            )
        } else {
            (
                get_attr(&attrs, "item")
                    .or_else(|| get_attr(&attrs, "index"))
                    .unwrap_or_else(|| "item".to_string()),
                None,
            )
        };
        let array = get_attr_expr(&attrs, "array")
            .unwrap_or(Expression::ArrayLiteral { elements: vec![], loc: l.clone() });
        LoopKind::Array {
            var,
            index_var,
            array,
        }

    } else if get_attr_expr(&attrs, "collection").is_some() {
        // Struct/collection loop — `item` receives each key
        let item = get_attr(&attrs, "item")
            .or_else(|| get_attr(&attrs, "index"))
            .unwrap_or_else(|| "key".to_string());
        let collection = get_attr_expr(&attrs, "collection").unwrap_or(Expression::StructLiteral {
            entries: vec![],
            loc: l.clone(),
        });
        LoopKind::Collection { item, collection }

    } else if get_attr(&attrs, "query").is_some() {
        let query_name = get_attr(&attrs, "query").unwrap_or_default();
        LoopKind::Query {
            query_name,
            start_row: get_attr_expr(&attrs, "startrow"),
            end_row: get_attr_expr(&attrs, "endrow"),
        }

    } else if get_attr_expr(&attrs, "condition").is_some() {
        // CF evaluates condition as an expression each iteration; quoted attr
        // bodies like `condition="i LT 3"` arrive as StringLiteral and need re-parse.
        let cond = match get_attr_expr(&attrs, "condition") {
            Some(Expression::StringLiteral { value, .. }) => crate::parser::parse_expression_str(
                &value, file,
            )
            .unwrap_or(Expression::BoolLiteral {
                value: false,
                loc: l.clone(),
            }),
            Some(e) => e,
            None => Expression::BoolLiteral {
                value: false,
                loc: l.clone(),
            },
        };
        LoopKind::Condition { cond }

    } else {
        // Fallback: treat as while(true)
        LoopKind::Condition {
            cond: Expression::BoolLiteral {
                value: true,
                loc: l.clone(),
            },
        }
    };

    Statement::Loop { kind, body, loc: l }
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

    let body_stmts = cf_body_pair(pair)
        .map(|p| lower_body(p, file, diag))
        .unwrap_or_default();

    // Extract cfargument children
    let mut args = Vec::new();
    let mut body = Vec::new();
    for stmt in body_stmts {
        match stmt {
            Statement::Param {
                name,
                type_hint,
                default,
                required,
                hint,
                extra,
                ..
            } => {
                args.push(ArgumentDecl {
                    name,
                    type_hint,
                    required,
                    default,
                    hint,
                    extra,
                });
            }
            other => body.push(other),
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

fn lower_cf_return(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let value = pair
        .into_inner()
        .find(|p| p.as_rule() == Rule::cf_tag_expr_body)
        .and_then(|p| {
            let raw = p.as_str().trim();
            if raw.is_empty() {
                None
            } else {
                crate::parser::parse_expression_str(raw, file)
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
    let accessors = attr_bool(&attrs, "accessors").unwrap_or(false);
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
            Statement::Param {
                name: n,
                type_hint,
                default,
                extra,
                loc: pl,
                ..
            } => {
                properties.push(PropertyDecl {
                    name: n,
                    type_hint,
                    default,
                    hint: None,
                    getter: None,
                    setter: None,
                    required: false,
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
    if obj_type != "component" {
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
    let class_expr = get_attr_expr(&attrs, "component").or_else(|| get_attr_expr(&attrs, "class"));
    let var_name = get_attr(&attrs, "name");
    let (Some(class_expr), Some(var_name)) = (class_expr, var_name) else {
        return Statement::ErrorNode {
            message: "cfobject: requires name and component attributes".to_string(),
            raw,
            loc: l,
        };
    };
    let target = parse_cf_set_lhs(&var_name, file, &l).unwrap_or(Expression::Variable {
        scope: None,
        name: var_name,
        path: vec![],
        loc: l.clone(),
    });
    let value = Expression::FunctionCall {
        name: "createObject".to_string(),
        args: vec![
            Argument::Positional(Expression::StringLiteral {
                value: "component".to_string(),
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
    let template = get_attr_expr(&attrs, "template")
        .or_else(|| get_attr(&attrs, "template").map(|s| Expression::StringLiteral { value: s, loc: l.clone() }))
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    Statement::Include { template, loc: l }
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
        Some(b) => (lower_tag_body_with_ws(&pair, b, file, diag), true),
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
fn module_from_attrs(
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
    let rule = pair.as_rule();
    let raw = pair.as_str().to_string();
    let attrs = attrs_of(&pair, file);
    let empty = Expression::StringLiteral {
        value: String::new(),
        loc: l.clone(),
    };

    match rule {
        Rule::cf_custom_tag => {
            let qname = pair
                .clone()
                .into_inner()
                .find(|p| p.as_rule() == Rule::custom_tag_qname)
                .map(|p| p.as_str().to_string())
                .unwrap_or_default();
            let closing = format!("</{}>", qname);
            let has_end_tag = raw.trim_end().ends_with(&closing);
            let body = if has_end_tag {
                lower_tag_body_with_ws(&pair.clone(), pair, file, diag)
            } else {
                Vec::new()
            };
            module_from_attrs(
                &attrs,
                Some(qname.replace(':', ".")),
                empty,
                body,
                has_end_tag,
                l,
                false,
            )
        }
        Rule::cf_unknown_tag => {
            let tag_name = pair
                .clone()
                .into_inner()
                .find(|p| p.as_rule() == Rule::cf_unknown_tag_name)
                .map(|p| p.as_str().to_string())
                .unwrap_or_default();
            // Only `cf_name` (underscore) tags are custom tags; `cffoo` stays unsupported.
            let rest = tag_name.get(2..).unwrap_or("");
            if !rest.starts_with('_') || rest.len() < 2 {
                return unsupported_tag_stmt(pair, file, diag, l);
            }
            // Keep the `cf_` prefix: getBaseTagList()/cfassociate identify the tag as CF_NAME.
            let name = tag_name.clone();
            let (body, has_end_tag) = match cf_body_pair(pair.clone()) {
                Some(b) => (lower_tag_body_with_ws(&pair, b, file, diag), true),
                None => (Vec::new(), false),
            };
            module_from_attrs(&attrs, Some(name), empty, body, has_end_tag, l, false)
        }
        _ => unsupported_tag_stmt(pair, file, diag, l),
    }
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
    let method = get_attr(&attrs, "method").unwrap_or_default();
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

    let mut body_nodes = Vec::new();
    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::query_body => {
                for part in child.into_inner() {
                    match part.as_rule() {
                        Rule::query_body_part => {
                            let inner = part.into_inner().next().unwrap();
                            match inner.as_rule() {
                                Rule::cf_queryparam => {
                                    body_nodes.push(QueryBodyNode::QueryParam(lower_queryparam(
                                        &inner, file,
                                    )));
                                }
                                Rule::query_sql_text => {
                                    body_nodes.push(QueryBodyNode::SqlLiteral(inner.as_str().to_string()));
                                }
                                _ => {}
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    // E006: query without cfqueryparam (skip QoQ / empty DDL-ish bodies still warn)
    let is_qoq = dbtype.as_deref() == Some("query");
    let has_params = body_nodes.iter().any(|n| matches!(n, QueryBodyNode::QueryParam(_)));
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

fn lower_queryparam(inner: &Pair<Rule>, file: &str) -> QueryParamNode {
    let pl = loc_of(inner, file);
    let pattrs = attrs_of(inner, file);
    let value = get_attr_expr(&pattrs, "value")
        .unwrap_or(Expression::NullLiteral { loc: pl.clone() });
    let cf_sql_type = get_attr(&pattrs, "cfsqltype")
        .or_else(|| get_attr(&pattrs, "sqltype"))
        .unwrap_or_else(|| "CF_SQL_VARCHAR".to_string());
    let null = get_attr(&pattrs, "null")
        .map(|v| v.to_lowercase() == "true")
        .unwrap_or(false);
    let list = get_attr(&pattrs, "list")
        .map(|v| v.to_lowercase() == "true")
        .unwrap_or(false);
    let separator = get_attr(&pattrs, "separator");
    QueryParamNode {
        value,
        cf_sql_type,
        null,
        list,
        separator,
        max_length: get_attr_expr(&pattrs, "maxlength"),
        scale: get_attr_expr(&pattrs, "scale"),
        loc: pl,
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
        name: get_attr(&attrs, "name").unwrap_or_else(|| "dbinfo".into()),
        info_type: get_attr(&attrs, "type").unwrap_or_else(|| "tables".into()).to_lowercase(),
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
    let attrs = attrs_of(&pair, file);
    let name = get_attr(&attrs, "name").unwrap_or_default();
    let session_management = get_attr(&attrs, "sessionmanagement")
        .map(|v| v.to_lowercase() == "true")
        .unwrap_or(false);
    let session_timeout = get_attr_expr(&attrs, "sessiontimeout");
    let application_timeout = get_attr_expr(&attrs, "applicationtimeout");
    Statement::Application { name, session_management, session_timeout, application_timeout, loc: l }
}

fn lower_cf_http(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let method = get_attr(&attrs, "method").unwrap_or_else(|| "GET".to_string());
    let url = get_attr_expr(&attrs, "url")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let username = get_attr_expr(&attrs, "username");
    let password = get_attr_expr(&attrs, "password");
    let timeout = get_attr_expr(&attrs, "timeout");
    let result = get_attr(&attrs, "result");

    let mut params = Vec::new();
    let push_param = |node: Pair<Rule>, params: &mut Vec<HttpParamNode>| {
        let pl = loc_of(&node, file);
        let pattrs = attrs_of(&node, file);
        let param_type = get_attr(&pattrs, "type").unwrap_or_default();
        let name = get_attr(&pattrs, "name");
        let value = get_attr_expr(&pattrs, "value").unwrap_or(Expression::StringLiteral {
            value: String::new(),
            loc: pl.clone(),
        });
        params.push(HttpParamNode {
            param_type,
            name,
            value,
            loc: pl,
        });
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

    Statement::Http {
        method,
        url,
        username,
        password,
        timeout,
        result,
        params,
        loc: l,
    }
}

fn lower_cf_location(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let url = get_attr_expr(&attrs, "url")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let add_token = get_attr(&attrs, "addtoken")
        .map(|v| v.to_lowercase() == "true")
        .unwrap_or(false);
    Statement::Location { url, add_token, loc: l }
}

fn lower_cf_file(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let action = match get_attr(&attrs, "action").as_deref() {
        Some("write") => FileAction::Write,
        Some("append") => FileAction::Append,
        Some("delete") => FileAction::Delete,
        Some("move") => FileAction::Move,
        Some("copy") => FileAction::Copy,
        Some("upload") => FileAction::Upload,
        Some("rename") => FileAction::Rename,
        _ => FileAction::Read,
    };
    let file_path = get_attr_expr(&attrs, "file");
    let output = get_attr_expr(&attrs, "output");
    let source = get_attr_expr(&attrs, "source");
    let destination = get_attr_expr(&attrs, "destination");
    let variable = get_attr(&attrs, "variable");
    let result = get_attr(&attrs, "result");
    let filefield = get_attr(&attrs, "filefield");
    let nameconflict = get_attr(&attrs, "nameconflict");
    let accept = get_attr_expr(&attrs, "accept");
    Statement::File {
        action,
        file: file_path,
        output,
        source,
        destination,
        variable,
        result,
        filefield,
        nameconflict,
        accept,
        loc: l,
    }
}

fn lower_cf_directory(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let action = match get_attr(&attrs, "action").as_deref() {
        Some("create") => DirectoryAction::Create,
        Some("delete") => DirectoryAction::Delete,
        Some("rename") => DirectoryAction::Rename,
        _ => DirectoryAction::List,
    };
    let directory = get_attr_expr(&attrs, "directory")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let name = get_attr(&attrs, "name");
    let filter = get_attr_expr(&attrs, "filter");
    let new_directory = get_attr_expr(&attrs, "newdirectory");
    let recurse = get_attr(&attrs, "recurse")
        .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
        .unwrap_or(false);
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
        for node in body_pair.into_inner() {
            if node.as_rule() == Rule::cf_mailparam {
                let pl = loc_of(&node, file);
                let pattrs = attrs_of(&node, file);
                params.push(MailParamNode {
                    name: get_attr_expr(&pattrs, "name"),
                    value: get_attr_expr(&pattrs, "value"),
                    file: get_attr_expr(&pattrs, "file"),
                    loc: pl,
                });
            } else {
                body.push(lower_one_template_node(node, file, diag));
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
    let text = get_attr_expr(&attrs, "text")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let log_type = get_attr(&attrs, "type").unwrap_or_else(|| "Information".to_string());
    let file_attr = get_attr_expr(&attrs, "file");
    let application = get_attr_expr(&attrs, "application");
    Statement::Log { text, log_type, file: file_attr, application, loc: l }
}

fn lower_cf_header(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let name = get_attr(&attrs, "name");
    let value = get_attr_expr(&attrs, "value");
    let status_code = get_attr_expr(&attrs, "statuscode");
    let status_text = get_attr_expr(&attrs, "statustext");
    Statement::Header { name, value, status_code, status_text, loc: l }
}

fn lower_cf_cookie(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let name = get_attr_expr(&attrs, "name")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let value = get_attr_expr(&attrs, "value")
        .unwrap_or(Expression::StringLiteral { value: String::new(), loc: l.clone() });
    let expires = get_attr_expr(&attrs, "expires");
    let domain = get_attr_expr(&attrs, "domain");
    let path = get_attr_expr(&attrs, "path");
    let secure = get_attr(&attrs, "secure").map(|v| v.to_lowercase() == "true").unwrap_or(false);
    let httponly = get_attr(&attrs, "httponly").map(|v| v.to_lowercase() == "true").unwrap_or(false);
    Statement::Cookie { name, value, expires, domain, path, secure, httponly, loc: l }
}

fn lower_cf_content(pair: Pair<Rule>, file: &str, _diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let attrs = attrs_of(&pair, file);
    let content_type = get_attr_expr(&attrs, "type");
    let reset = get_attr(&attrs, "reset")
        .map(|v| {
            let v = v.to_lowercase();
            v == "true" || v == "yes" || v == "1"
        })
        .unwrap_or(true); // ACF default reset=yes
    let delete_file = get_attr(&attrs, "deletefile")
        .map(|v| {
            let v = v.to_lowercase();
            v == "true" || v == "yes" || v == "1"
        })
        .unwrap_or(false);
    let file_attr = get_attr_expr(&attrs, "file");
    let filename = get_attr_expr(&attrs, "filename").or_else(|| get_attr_expr(&attrs, "name"));
    let variable = get_attr_expr(&attrs, "variable");
    Statement::Content {
        content_type,
        reset,
        file: file_attr,
        delete_file,
        filename,
        variable,
        loc: l,
    }
}

fn lower_cf_script(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    // cf_script contains a script_statement_list
    let stmts_pair = pair.into_inner()
        .find(|p| p.as_rule() == Rule::script_statement_list);
    let stmts = stmts_pair
        .map(|p| crate::parser::script_parser::lower_script_statement_list(p, file, diag))
        .unwrap_or_default();
    // A lone expression statement must not be treated like an inline interpolation
    // (which echoes), so keep it inside the transparent container below.
    if stmts.len() == 1 && !matches!(stmts[0], Statement::Expr { .. }) {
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
    let disc = get_attr_expr(&attrs, "expression").unwrap_or_else(|| {
        get_attr(&attrs, "expression")
            .map(|s| Expression::StringLiteral {
                value: s,
                loc: l.clone(),
            })
            .unwrap_or(Expression::StringLiteral {
                value: String::new(),
                loc: l.clone(),
            })
    });
    // CF `<cfswitch>` compares case-insensitively; fold with LCase on the discriminant.
    let discriminant = Expression::FunctionCall {
        name: "LCase".to_string(),
        args: vec![Argument::Positional(disc)],
        loc: l.clone(),
    };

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
                    let delim = get_attr(&case_attrs, "delimiters").unwrap_or_else(|| ",".to_string());
                    let mut case_body = child
                        .into_inner()
                        .find(|p| p.as_rule() == Rule::cf_body)
                        .map(|p| lower_body(p, file, diag))
                        .unwrap_or_default();
                    // Tag cases do not fall through — emulate with an explicit break.
                    if !case_body_ends_with_jump(&case_body) {
                        case_body.push(Statement::Break { loc: l.clone() });
                    }
                    let values = match get_attr_expr(&case_attrs, "value") {
                        Some(Expression::StringLiteral { value, .. }) => {
                            switch_case_values(&value, &delim, &l)
                        }
                        Some(expr) => vec![Expression::FunctionCall {
                            name: "LCase".to_string(),
                            args: vec![Argument::Positional(expr)],
                            loc: l.clone(),
                        }],
                        None => switch_case_values("", &delim, &l),
                    };
                    cases.push(SwitchCase {
                        values,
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

/// Delimiter-separated `<cfcase value="a,b">` → lowercased string labels for PHP `case`.
fn switch_case_values(value_str: &str, delim: &str, loc: &SourceLocation) -> Vec<Expression> {
    let parts: Vec<&str> = value_str
        .split(delim)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect();
    let parts = if parts.is_empty() {
        vec![value_str]
    } else {
        parts
    };
    parts
        .into_iter()
        .map(|v| Expression::StringLiteral {
            value: v.to_lowercase(),
            loc: loc.clone(),
        })
        .collect()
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
        Some(b) => lower_tag_body_with_ws(&pair, b, file, diag),
        None => Vec::new(),
    };
    Statement::SaveContent {
        variable,
        body,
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
    let attrs = attrs_of(&pair, file);
    let parse_bool = |name: &str| {
        get_attr(&attrs, name).map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
    };
    Statement::Setting {
        enable_cfoutput_only: parse_bool("enablecfoutputonly"),
        show_debug_output: parse_bool("showdebugoutput"),
        request_timeout: get_attr_expr(&attrs, "requesttimeout"),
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
        Some(b) => lower_tag_body_with_ws(&pair, b, file, diag),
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
        .map(|p| lower_tag_body_with_ws(&pair, p, file, diag))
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
        .map(|p| lower_tag_body_with_ws(&pair, p, file, diag))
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
        for child in pair.into_inner() {
            match child.as_rule() {
                Rule::cf_chartseries => {
                    let sl = loc_of(&child, file);
                    let sattrs = attrs_to_expr_pairs(attrs_of(&child, file), &sl);
                    let mut series_body = Vec::new();
                    for gc in child.into_inner() {
                        if gc.as_rule() == Rule::cf_chartdata {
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
                        } else if gc.as_rule() == Rule::template_node {
                            series_body.push(lower_one_template_node(gc, file, diag));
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
                Rule::template_node => {
                    nodes.push(lower_one_template_node(child, file, diag));
                }
                _ => {}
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
