/// CFScript CST → AST lowerer.
///
/// Walks Pest `Pair<Rule>` nodes produced from `script_statement*` rules and
/// builds typed `Statement` AST nodes.
use pest::iterators::Pair;

use crate::ast::nodes::*;
use crate::diagnostics::{codes, DiagnosticCollector};
use crate::parser::Rule;
use crate::parser::expr_parser::{
    get_attr, get_attr_expr, lower_arg_list, lower_attribute_list, lower_expr,
};

/// Lower a `script_statement_list` pair to a Vec<Statement>.
pub fn lower_script_statement_list(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Vec<Statement> {
    pair.into_inner()
        .filter(|p| p.as_rule() == Rule::script_statement)
        .filter_map(|s| lower_script_statement(s, file, diag))
        .collect()
}

/// Lower a single `script_statement` pair. Returns `None` for line comments.
fn lower_script_statement(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Option<Statement> {
    let inner = pair.into_inner().next().unwrap();
    let l = loc_of(&inner, file);

    Some(match inner.as_rule() {
        Rule::line_comment | Rule::empty_statement => return None,
        Rule::tag_island => Statement::Try {
            body: super::tag_parser::lower_body(inner, file, diag),
            catches: Vec::new(),
            finally: None,
            loc: l,
        },
        Rule::stmt_var => lower_stmt_var(inner, file, l),
        Rule::stmt_compound_set => lower_stmt_compound_set(inner, file, l),
        Rule::stmt_inc_dec => lower_stmt_inc_dec(inner, file, l),
        Rule::stmt_set => lower_stmt_set(inner, file, l),
        Rule::stmt_expr => lower_stmt_expr(inner, file, l),
        Rule::stmt_if => lower_stmt_if(inner, file, diag, l),
        Rule::stmt_for_index => lower_stmt_for_index(inner, file, diag, l),
        Rule::stmt_for_in => lower_stmt_for_in(inner, file, diag, l),
        Rule::stmt_while => lower_stmt_while(inner, file, diag, l),
        Rule::stmt_do_while => lower_stmt_do_while(inner, file, diag, l),
        Rule::stmt_labeled_loop => {
            let mut parts = inner.into_inner().filter(|p| p.as_rule() != Rule::line_comment);
            let label = parts.next().unwrap().as_str().to_owned();
            let loop_pair = parts.next().unwrap();
            let mut stmt = match loop_pair.as_rule() {
                Rule::stmt_for_in => lower_stmt_for_in(loop_pair, file, diag, l),
                Rule::stmt_for_index => lower_stmt_for_index(loop_pair, file, diag, l),
                Rule::stmt_while => lower_stmt_while(loop_pair, file, diag, l),
                Rule::stmt_do_while => lower_stmt_do_while(loop_pair, file, diag, l),
                _ => unreachable!("expected a labeled loop"),
            };
            if let Statement::Loop { label: slot, .. } = &mut stmt {
                *slot = Some(label);
            }
            stmt
        }
        Rule::stmt_switch => lower_stmt_switch(inner, file, diag, l),
        Rule::stmt_return => lower_stmt_return(inner, file, l),
        Rule::stmt_break | Rule::stmt_continue => {
            let is_break = inner.as_rule() == Rule::stmt_break;
            let label = inner.into_inner().find(|p| p.as_rule() == Rule::script_jump_label)
                .map(|p| p.as_str().trim().to_owned());
            if is_break { Statement::Break { label, loc: l } }
            else { Statement::Continue { label, loc: l } }
        }
        Rule::stmt_try => lower_stmt_try(inner, file, diag, l),
        Rule::stmt_throw => lower_stmt_throw(inner, file, l),
        Rule::stmt_function_decl => lower_stmt_function_decl(inner, file, diag, l),
        Rule::stmt_component_decl => lower_stmt_component_decl(inner, file, diag, l),
        Rule::stmt_interface_decl => lower_stmt_interface_decl_pair(inner, file, diag),
        Rule::stmt_static_block => lower_stmt_static_block(inner, file, diag, l),
        Rule::stmt_import => lower_stmt_import(inner, file, l),
        Rule::stmt_param => lower_stmt_param(inner, file, diag, l),
        Rule::stmt_property => lower_stmt_property(inner, file, l),
        Rule::stmt_include => lower_stmt_include(inner, file, l),
        Rule::stmt_abort => Statement::Abort { status_code: None, message: None, loc: l },
        Rule::stmt_rethrow => Statement::Rethrow { loc: l },
        Rule::stmt_retry => Statement::Retry { loc: l },
        Rule::stmt_exit => {
            // exit; / exit "loop"; / exit(method=...)
            let method = inner.into_inner().nth(1).map(|p| {
                let s = p.as_str().trim().trim_matches('"').trim_matches('\'').to_string();
                s
            });
            Statement::Exit { method, loc: l }
        }
        Rule::stmt_script_tag => {
            // Lower known script-tag forms we can map; rest stay unsupported comments via ErrorNode
            lower_stmt_script_tag(inner, file, diag, l)
        }
        Rule::cf_tag => crate::parser::tag_parser::lower_tag(inner, file, diag),
        // Individual tag rules may surface when cf_tag is flattened by pest.
        r if matches!(
            r,
            Rule::cf_function
                | Rule::cf_set
                | Rule::cf_if
                | Rule::cf_try
                | Rule::cf_throw
                | Rule::cf_param
                | Rule::cf_return
                | Rule::cf_loop
                | Rule::cf_switch
                | Rule::cf_output
                | Rule::cf_abort
        ) =>
        {
            crate::parser::tag_parser::lower_tag(inner, file, diag)
        }
        _ => Statement::ErrorNode {
            message: format!("Unknown script statement rule: {:?}", inner.as_rule()),
            raw: inner.as_str().to_string(),
            loc: l,
        },
    })
}

fn parse_script_tag_attr(pair: Pair<Rule>, file: &str, l: &SourceLocation) -> (String, Option<Expression>) {
    let mut parts = pair.into_inner();
    let name = parts.next().map(|p| p.as_str().to_string()).unwrap_or_default();
    let value = parts.next().map(|p| {
        if p.as_rule() == Rule::script_tag_attr_value {
            let mut inners = p.into_inner();
            if let Some(inner) = inners.next() {
                lower_expr(inner, file)
            } else {
                Expression::NullLiteral { loc: l.clone() }
            }
        } else {
            lower_expr(p, file)
        }
    });
    (name, value)
}

fn lower_procparam_from_script_attrs(
    attrs: &[(String, Option<Expression>)],
    l: SourceLocation,
) -> ProcParamNode {
    let cf_type = match get_attr(attrs, "type")
        .unwrap_or_else(|| "in".into())
        .to_lowercase()
        .as_str()
    {
        "out" => ProcParamType::Out,
        "inout" => ProcParamType::InOut,
        _ => ProcParamType::In,
    };
    ProcParamNode {
        cf_type,
        value: get_attr_expr(attrs, "value"),
        variable: get_attr(attrs, "variable"),
        cf_sql_type: get_attr(attrs, "cfsqltype")
            .or_else(|| get_attr(attrs, "sqltype"))
            .unwrap_or_else(|| "CF_SQL_VARCHAR".into()),
        null: get_attr(attrs, "null")
            .map(|v| v.to_lowercase() == "true")
            .unwrap_or(false),
        db_varname: get_attr(attrs, "dbvarname"),
        max_length: get_attr_expr(attrs, "maxlength"),
        scale: get_attr_expr(attrs, "scale"),
        loc: l,
    }
}

fn lower_procresult_from_script_attrs(
    attrs: &[(String, Option<Expression>)],
    l: SourceLocation,
) -> ProcResultNode {
    ProcResultNode {
        name: get_attr(attrs, "name").unwrap_or_else(|| "procresult".into()),
        result_set: get_attr(attrs, "resultset").and_then(|s| s.parse().ok()),
        max_rows: get_attr_expr(attrs, "maxrows"),
        loc: l,
    }
}

fn lower_storedproc_script_body(
    block: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> (Vec<ProcParamNode>, Vec<ProcResultNode>) {
    let mut params = Vec::new();
    let mut results = Vec::new();
    let list = block
        .into_inner()
        .find(|p| p.as_rule() == Rule::script_statement_list);
    let Some(list) = list else {
        return (params, results);
    };
    for stmt in list.into_inner().filter(|p| p.as_rule() == Rule::script_statement) {
        let inner = match stmt.into_inner().next() {
            Some(i) => i,
            None => continue,
        };
        if inner.as_rule() != Rule::stmt_script_tag {
            continue;
        }
        let l = loc_of(&inner, file);
        let mut children: Vec<_> = inner.into_inner().collect();
        if matches!(
            children.first().map(|c| c.as_rule()),
            Some(Rule::stmt_script_tag_call | Rule::stmt_script_tag_query | Rule::stmt_script_tag_other)
        ) {
            children = children.remove(0).into_inner().collect();
        }
        if children.is_empty() {
            continue;
        }
        let tag = children.remove(0).as_str().to_ascii_lowercase();
        let tag_kw = tag.strip_prefix("cf").unwrap_or(&tag);
        let mut attrs = Vec::new();
        for child in children {
            match child.as_rule() {
                Rule::script_tag_attr => attrs.push(parse_script_tag_attr(child, file, &l)),
                Rule::arg_list => attrs.extend(named_script_attributes(lower_arg_list(child, file), tag_kw, &l, diag)),
                _ => {}
            }
        }
        match tag_kw {
            "procparam" => params.push(lower_procparam_from_script_attrs(&attrs, l)),
            "procresult" => results.push(lower_procresult_from_script_attrs(&attrs, l)),
            _ => {}
        }
    }
    (params, results)
}

fn named_script_attributes(
    args: Vec<Argument>,
    tag: &str,
    loc: &SourceLocation,
    diag: &mut DiagnosticCollector,
) -> Vec<(String, Option<Expression>)> {
    args.into_iter()
        .filter_map(|arg| match arg {
            Argument::Named { name, value } => Some((name, Some(value))),
            Argument::Positional(_) => {
                diag.error(codes::E001, &loc.file, loc.start_line, loc.start_col,
                    &format!("{tag} requires named attributes"));
                None
            }
        })
        .collect()
}

fn lower_script_query_body(body: Vec<Statement>, diag: &mut DiagnosticCollector) -> Vec<QueryBodyNode> {
    body.into_iter()
        .filter_map(|stmt| match stmt {
            Statement::Expr { expr: Expression::FunctionCall { name, args, .. }, loc }
                if name.eq_ignore_ascii_case("cfqueryparam") =>
            {
                let attrs = named_script_attributes(args, &name, &loc, diag);
                Some(QueryBodyNode::QueryParam(super::tag_parser::query_param_from_attributes(&attrs, loc)))
            }
            Statement::Expr { expr: Expression::FunctionCall { name, args, .. }, loc }
                if name.eq_ignore_ascii_case("writeOutput") || name.eq_ignore_ascii_case("echo") =>
            {
                let Ok([arg]) = <[Argument; 1]>::try_from(args) else {
                    diag.error(codes::E001, &loc.file, loc.start_line, loc.start_col,
                        "Query output requires one SQL expression");
                    return None;
                };
                let value = match arg {
                    Argument::Positional(value) | Argument::Named { value, .. } => value,
                };
                match value {
                    Expression::StringLiteral { value, .. } => Some(QueryBodyNode::SqlLiteral(value)),
                    value => Some(QueryBodyNode::SqlExpression(value)),
                }
            }
            Statement::If { condition, consequent, alternates, else_body, .. } => {
                let mut branches = vec![(condition, lower_script_query_body(consequent, diag))];
                for ElseIf { condition, body } in alternates {
                    branches.push((condition, lower_script_query_body(body, diag)));
                }
                let otherwise = lower_script_query_body(else_body.unwrap_or_default(), diag);
                Some(QueryBodyNode::Conditional { branches, otherwise })
            }
            Statement::Loop { kind, body, label, loc } => {
                let body = lower_script_query_body(body, diag)
                    .into_iter()
                    .map(|fragment| Statement::AppendQuerySql {
                        fragment: Box::new(fragment),
                        loc: loc.clone(),
                    })
                    .collect();
                Some(QueryBodyNode::Control(Statement::Loop { kind, body, label, loc }))
            }
            stmt => Some(QueryBodyNode::Control(stmt)),
        })
        .collect()
}

fn lower_script_http_params(
    body: Vec<Statement>,
    diag: &mut DiagnosticCollector,
) -> Vec<HttpParamNode> {
    body.into_iter()
        .filter_map(|stmt| match stmt {
            Statement::Expr { expr: Expression::FunctionCall { name, args, .. }, loc }
                if name.eq_ignore_ascii_case("cfhttpparam") || name.eq_ignore_ascii_case("httpparam") =>
            {
                let attrs = named_script_attributes(args, &name, &loc, diag);
                Some(super::tag_parser::http_param_from_attributes(&attrs, loc))
            }
            stmt => {
                let loc = stmt.loc();
                diag.error(codes::E002, &loc.file, loc.start_line, loc.start_col,
                    "Only direct cfhttpparam calls are supported in CFScript HTTP blocks");
                None
            }
        })
        .collect()
}

fn lower_stmt_script_tag(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let raw = pair.as_str().to_string();
    let mut children: Vec<_> = pair.into_inner().collect();
    if children.is_empty() {
        return Statement::ErrorNode {
            message: "empty script tag".into(),
            raw,
            loc: l,
        };
    }
    // The specific script tag form wraps the name, attributes, and body.
    let function_style = children.first().is_some_and(|p| p.as_rule() == Rule::stmt_script_tag_call);
    if matches!(
        children.first().map(|c| c.as_rule()),
        Some(Rule::stmt_script_tag_call | Rule::stmt_script_tag_query | Rule::stmt_script_tag_other)
    ) {
        children = children.remove(0).into_inner().collect();
    }
    if children.is_empty() {
        return Statement::ErrorNode {
            message: "empty script tag".into(),
            raw,
            loc: l,
        };
    }
    let raw_kw = children.remove(0).as_str().to_ascii_lowercase();
    let custom = raw_kw.starts_with("cf_");
    let kw = if custom { "module" } else { raw_kw.strip_prefix("cf").unwrap_or(&raw_kw) };
    let mut attrs: Vec<(String, Option<Expression>)> = Vec::new();
    let mut body_stmts: Vec<Statement> = Vec::new();
    let mut body_nodes: Vec<TemplateNode> = Vec::new();
    let mut stored_params: Vec<ProcParamNode> = Vec::new();
    let mut stored_results: Vec<ProcResultNode> = Vec::new();
    let mut has_body = false;

    for child in children {
        match child.as_rule() {
            Rule::script_tag_attr => {
                attrs.push(parse_script_tag_attr(child, file, &l));
            }
            Rule::arg_list => {
                attrs.extend(named_script_attributes(lower_arg_list(child, file), kw, &l, diag));
            }
            Rule::script_block if kw == "storedproc" => {
                has_body = true;
                let (p, r) = lower_storedproc_script_body(child, file, diag);
                stored_params = p;
                stored_results = r;
            }
            Rule::script_block => {
                has_body = true;
                body_stmts = lower_script_block(child, file, diag);
            }
            Rule::script_raw_block => {
                has_body = true;
                let fallback = child.as_str().to_string();
                let text = child
                    .into_inner()
                    .find(|p| p.as_rule() == Rule::script_raw_text)
                    .map(|p| p.as_str().to_string())
                    .unwrap_or(fallback);
                body_nodes.push(TemplateNode::HtmlLiteral {
                    text,
                    loc: l.clone(),
                });
            }
            _ => {}
        }
    }

    if function_style {
        let problem = match kw {
            "query" | "mail" | "savecontent" | "lock" | "silent" | "loop" if !has_body => {
                Some("requires a body")
            }
            "include" | "log" | "header" | "setting" | "param" | "application" | "content" | "cookie" if has_body => {
                Some("does not take a body")
            }
            _ => None,
        };
        if let Some(problem) = problem {
            diag.error(codes::E001, file, l.start_line, l.start_col, &format!("{raw_kw} {problem}"));
        }
    }

    match kw {
        "module" => {
            let template = if custom { None } else { get_attr_expr(&attrs, "template") };
            let template = template.unwrap_or_else(|| Expression::StringLiteral {
                value: String::new(),
                loc: l.clone(),
            });
            let name = if custom { Some(raw_kw.clone()) } else { get_attr(&attrs, "name") };
            if has_body {
                body_nodes.push(TemplateNode::ScriptBlock { stmts: body_stmts, loc: l.clone() });
            }
            super::tag_parser::module_from_attrs(&attrs, name, template, body_nodes, has_body, l, !custom)
        }
        "include" => super::tag_parser::include_from_attributes(&attrs, l),
        "directory" => super::tag_parser::directory_from_attributes(&attrs, l),
        "location" => super::tag_parser::location_from_attributes(&attrs, l),
        "flush" => Statement::Flush { interval: get_attr_expr(&attrs, "interval"), loc: l },
        "timeout" => {
            if has_body && body_nodes.is_empty() {
                body_nodes.push(TemplateNode::ScriptBlock { stmts: body_stmts, loc: l.clone() });
            }
            super::tag_parser::timeout_from_attributes(&attrs, body_nodes, l)
        }
        "log" => super::tag_parser::log_from_attributes(&attrs, l),
        "cookie" => super::tag_parser::cookie_from_attributes(&attrs, l),
        "loop" => Statement::Loop {
            kind: super::tag_parser::lower_loop_kind(&attrs, file, diag, &l),
            body: body_stmts,
            label: get_attr(&attrs, "label"),
            loc: l,
        },
        "break" => Statement::Break { label: get_attr(&attrs, "label"), loc: l },
        "continue" => Statement::Continue { label: get_attr(&attrs, "label"), loc: l },
        "rethrow" => Statement::Rethrow { loc: l },
        "retry" => Statement::Retry { loc: l },
        "static" => Statement::StaticBlock { body: body_stmts, loc: l },
        "header" => super::tag_parser::header_from_attributes(&attrs, l),
        "setting" => super::tag_parser::setting_from_attributes(&attrs, l),
        "content" => super::tag_parser::content_from_attributes(&attrs, l),
        "param" => super::tag_parser::param_from_attributes(&attrs, l),
        "application" => super::tag_parser::application_from_attributes(&attrs, l),
        "savecontent" => {
            let variable = get_attr_expr(&attrs, "variable").unwrap_or_else(|| {
                Expression::StringLiteral {
                    value: get_attr(&attrs, "variable").unwrap_or_else(|| "cfsavecontent".into()),
                    loc: l.clone(),
                }
            });
            let body = if !body_nodes.is_empty() {
                body_nodes
            } else {
                // Script body statements — wrap as script block node
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            };
            Statement::SaveContent {
                variable,
                body,
                append: get_attr_expr(&attrs, "append"),
                trim: get_attr_expr(&attrs, "trim"),
                loc: l,
            }
        }
        "silent" => Statement::Silent {
            body: if !body_nodes.is_empty() {
                body_nodes
            } else {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            },
            loc: l,
        },
        "abort" => Statement::Abort {
            status_code: None,
            message: None,
            loc: l,
        },
        "exit" => Statement::Exit {
            method: get_attr(&attrs, "method"),
            loc: l,
        },
        "dump" => {
            let var = get_attr_expr(&attrs, "var").unwrap_or(Expression::NullLiteral { loc: l.clone() });
            Statement::Dump {
                var,
                label: get_attr_expr(&attrs, "label"),
                loc: l,
            }
        }
        "query" => {
            let mut sql_body: Vec<_> = body_nodes
                .into_iter()
                .filter_map(|n| match n {
                    TemplateNode::HtmlLiteral { text, .. } => {
                        Some(QueryBodyNode::SqlLiteral(text))
                    }
                    _ => None,
                })
                .collect();
            sql_body.extend(lower_script_query_body(body_stmts, diag));
            Statement::Query {
                name: get_attr(&attrs, "name"),
                datasource: get_attr_expr(&attrs, "datasource"),
                attribute_collection: get_attr_expr(&attrs, "attributecollection"),
                result: get_attr(&attrs, "result"),
                dbtype: get_attr(&attrs, "dbtype").map(|s| s.to_lowercase()),
                max_rows: get_attr_expr(&attrs, "maxrows"),
                timeout: get_attr_expr(&attrs, "timeout"),
                username: get_attr_expr(&attrs, "username"),
                password: get_attr_expr(&attrs, "password"),
                cached_within: get_attr_expr(&attrs, "cachedwithin"),
                cached_after: get_attr_expr(&attrs, "cachedafter"),
                return_type: get_attr(&attrs, "returntype").map(|s| s.to_lowercase()),
                body: sql_body,
                loc: l,
            }
        }
        "transaction" => {
            let action = match get_attr(&attrs, "action")
                .unwrap_or_else(|| "begin".into())
                .to_lowercase()
                .as_str()
            {
                "commit" => crate::ast::nodes::TransactionAction::Commit,
                "rollback" => crate::ast::nodes::TransactionAction::Rollback,
                _ => crate::ast::nodes::TransactionAction::Begin,
            };
            Statement::Transaction {
                action,
                isolation: get_attr(&attrs, "isolation").map(|s| s.to_lowercase()),
                body: body_stmts,
                loc: l,
            }
        }
        "storedproc" => {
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
            Statement::StoredProc {
                procedure,
                datasource: get_attr_expr(&attrs, "datasource"),
                result: get_attr(&attrs, "result"),
                return_code: get_attr(&attrs, "returncode")
                    .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
                    .unwrap_or(false),
                params: stored_params,
                results: stored_results,
                loc: l,
            }
        }
        "dbinfo" => Statement::DbInfo {
            name: get_attr_expr(&attrs, "name"),
            info_type: get_attr_expr(&attrs, "type"),
            attribute_collection: get_attr_expr(&attrs, "attributeCollection"),
            datasource: get_attr_expr(&attrs, "datasource"),
            table: get_attr_expr(&attrs, "table"),
            pattern: get_attr_expr(&attrs, "pattern"),
            dbname: get_attr_expr(&attrs, "dbname"),
            loc: l,
        },
        "insert" => Statement::Insert {
            datasource: get_attr_expr(&attrs, "datasource"),
            table: get_attr(&attrs, "tablename")
                .or_else(|| get_attr(&attrs, "table"))
                .unwrap_or_default(),
            form_fields: get_attr(&attrs, "formfields"),
            username: get_attr_expr(&attrs, "username"),
            password: get_attr_expr(&attrs, "password"),
            loc: l,
        },
        "update" => Statement::Update {
            datasource: get_attr_expr(&attrs, "datasource"),
            table: get_attr(&attrs, "tablename")
                .or_else(|| get_attr(&attrs, "table"))
                .unwrap_or_default(),
            form_fields: get_attr(&attrs, "formfields"),
            username: get_attr_expr(&attrs, "username"),
            password: get_attr_expr(&attrs, "password"),
            loc: l,
        },
        // Nested only — absorbed by storedproc; ignore if seen alone.
        "procparam" | "procresult" => Statement::UnsupportedTag {
            name: raw_kw,
            raw,
            loc: l,
        },
        "sleep" => Statement::Sleep {
            time: get_attr_expr(&attrs, "time").unwrap_or(Expression::NumberLiteral {
                value: 0.0,
                loc: l.clone(),
            }),
            loc: l,
        },
        "xml" => {
            let variable =
                get_attr_expr(&attrs, "variable").unwrap_or_else(|| Expression::StringLiteral {
                    value: get_attr(&attrs, "variable").unwrap_or_else(|| "cfxml".into()),
                    loc: l.clone(),
                });
            let case_sensitive = get_attr(&attrs, "casesensitive")
                .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
                .unwrap_or(false);
            let body = if !body_nodes.is_empty() {
                body_nodes
            } else {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            };
            Statement::Xml {
                variable,
                case_sensitive,
                body,
                loc: l,
            }
        }
        "htmlhead" => Statement::HtmlHead {
            text: get_attr_expr(&attrs, "text"),
            body: if !body_nodes.is_empty() {
                body_nodes
            } else {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            },
            loc: l,
        },
        "htmlbody" => Statement::HtmlBody {
            text: get_attr_expr(&attrs, "text"),
            position: get_attr(&attrs, "position"),
            body: if !body_nodes.is_empty() {
                body_nodes
            } else {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            },
            loc: l,
        },
        "execute" => Statement::Execute {
            name: get_attr_expr(&attrs, "name").unwrap_or(Expression::StringLiteral {
                value: String::new(),
                loc: l.clone(),
            }),
            arguments: get_attr_expr(&attrs, "arguments"),
            variable: get_attr_expr(&attrs, "variable"),
            output_file: get_attr_expr(&attrs, "outputfile"),
            timeout: get_attr_expr(&attrs, "timeout"),
            body: if !body_nodes.is_empty() {
                body_nodes
            } else {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            },
            loc: l,
        },
        "timer" => Statement::Timer {
            label: get_attr_expr(&attrs, "label"),
            timer_type: get_attr(&attrs, "type"),
            body: if !body_nodes.is_empty() {
                body_nodes
            } else {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            },
            loc: l,
        },
        "trace" => Statement::Trace {
            text: get_attr_expr(&attrs, "text"),
            var: get_attr_expr(&attrs, "var"),
            category: get_attr_expr(&attrs, "category"),
            trace_type: get_attr(&attrs, "type"),
            inline: get_attr(&attrs, "inline")
                .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
                .unwrap_or(false),
            abort: get_attr(&attrs, "abort")
                .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
                .unwrap_or(false),
            body: if !body_nodes.is_empty() {
                body_nodes
            } else {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            },
            loc: l,
        },
        "processingdirective" => Statement::ProcessingDirective {
            page_encoding: get_attr(&attrs, "pageencoding"),
            suppress_whitespace: get_attr(&attrs, "suppresswhitespace")
                .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1")),
            body: Vec::new(),
            loc: l,
        },
        "wddx" => Statement::Wddx {
            action: get_attr(&attrs, "action").unwrap_or_else(|| "cfml2wddx".to_string()),
            input: get_attr_expr(&attrs, "input")
                .unwrap_or(Expression::NullLiteral { loc: l.clone() }),
            output: get_attr_expr(&attrs, "output"),
            top_level_variable: get_attr_expr(&attrs, "toplevelvariable"),
            loc: l,
        },
        "thread" => Statement::Thread {
            name: get_attr_expr(&attrs, "name"),
            action: get_attr(&attrs, "action"),
            duration: get_attr_expr(&attrs, "duration"),
            timeout: get_attr_expr(&attrs, "timeout"),
            body: if !body_nodes.is_empty() {
                body_nodes
            } else {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            },
            loc: l,
        },
        "zip" => Statement::Zip {
            action: get_attr(&attrs, "action").unwrap_or_else(|| "zip".to_string()),
            file: get_attr_expr(&attrs, "file").unwrap_or(Expression::StringLiteral {
                value: String::new(),
                loc: l.clone(),
            }),
            source: get_attr_expr(&attrs, "source"),
            destination: get_attr_expr(&attrs, "destination"),
            entry_path: get_attr_expr(&attrs, "entrypath"),
            filter: get_attr_expr(&attrs, "filter"),
            variable: get_attr_expr(&attrs, "variable")
                .or_else(|| get_attr_expr(&attrs, "name")),
            recurse: get_attr(&attrs, "recurse")
                .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
                .unwrap_or(false),
            params: Vec::new(),
            loc: l,
        },
        "ftp" => Statement::Ftp {
            action: get_attr(&attrs, "action").unwrap_or_else(|| "listDir".to_string()),
            server: get_attr_expr(&attrs, "server"),
            username: get_attr_expr(&attrs, "username"),
            password: get_attr_expr(&attrs, "password"),
            port: get_attr_expr(&attrs, "port"),
            timeout: get_attr_expr(&attrs, "timeout"),
            passive: get_attr(&attrs, "passive")
                .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1")),
            secure: get_attr(&attrs, "secure")
                .or_else(|| get_attr(&attrs, "ssl"))
                .map(|v| matches!(v.to_lowercase().as_str(), "true" | "yes" | "1"))
                .unwrap_or(false),
            local_file: get_attr_expr(&attrs, "localfile"),
            remote_file: get_attr_expr(&attrs, "remotefile")
                .or_else(|| get_attr_expr(&attrs, "item")),
            directory: get_attr_expr(&attrs, "directory"),
            existing: get_attr_expr(&attrs, "existing"),
            new_name: get_attr_expr(&attrs, "new"),
            result: get_attr(&attrs, "result"),
            name: get_attr(&attrs, "name").or_else(|| get_attr(&attrs, "connection")),
            loc: l,
        },
        "image" => Statement::Image {
            action: get_attr(&attrs, "action").unwrap_or_else(|| "read".to_string()),
            attrs: attrs
                .into_iter()
                .map(|(k, v)| {
                    let loc = l.clone();
                    (
                        k.to_lowercase(),
                        v.unwrap_or(Expression::BoolLiteral {
                            value: true,
                            loc,
                        }),
                    )
                })
                .collect(),
            loc: l,
        },
        "feed" => Statement::Feed {
            action: get_attr(&attrs, "action").unwrap_or_else(|| "read".to_string()),
            attrs: attrs
                .into_iter()
                .map(|(k, v)| {
                    let loc = l.clone();
                    (
                        k.to_lowercase(),
                        v.unwrap_or(Expression::BoolLiteral {
                            value: true,
                            loc,
                        }),
                    )
                })
                .collect(),
            loc: l,
        },
        "spreadsheet" => Statement::Spreadsheet {
            action: get_attr(&attrs, "action").unwrap_or_else(|| "read".to_string()),
            attrs: attrs
                .into_iter()
                .map(|(k, v)| {
                    let loc = l.clone();
                    (
                        k.to_lowercase(),
                        v.unwrap_or(Expression::BoolLiteral {
                            value: true,
                            loc,
                        }),
                    )
                })
                .collect(),
            loc: l,
        },
        "cache" => {
            let action = get_attr(&attrs, "action").unwrap_or_else(|| "cache".to_string());
            let body = if !body_nodes.is_empty() {
                body_nodes
            } else {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            };
            Statement::Service {
                class: "Cache".into(),
                action,
                attrs: attrs_to_service_pairs(attrs, &l),
                body,
                result: None,
                loc: l,
            }
        }
        "pop" => Statement::Service {
            class: "Pop".into(),
            action: get_attr(&attrs, "action").unwrap_or_else(|| "getHeader".to_string()),
            result: get_attr(&attrs, "name"),
            attrs: attrs_to_service_pairs(attrs, &l),
            body: vec![],
            loc: l,
        },
        "imap" => Statement::Service {
            class: "Imap".into(),
            action: get_attr(&attrs, "action").unwrap_or_else(|| "getHeader".to_string()),
            result: get_attr(&attrs, "name"),
            attrs: attrs_to_service_pairs(attrs, &l),
            body: vec![],
            loc: l,
        },
        "login" | "loginuser" | "logout" => {
            let action = kw.to_owned();
            let body = if !body_nodes.is_empty() {
                body_nodes
            } else if !body_stmts.is_empty() {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            } else {
                vec![]
            };
            Statement::Service {
                class: "Auth".into(),
                action,
                attrs: attrs_to_service_pairs(attrs, &l),
                body,
                result: None,
                loc: l,
            }
        }
        "lock" => Statement::Lock {
            name: get_attr_expr(&attrs, "name"),
            scope: get_attr(&attrs, "scope"),
            timeout: get_attr_expr(&attrs, "timeout"),
            lock_type: get_attr(&attrs, "type").unwrap_or_else(|| "exclusive".to_string()),
            body: body_stmts,
            loc: l,
        },
        "http" => super::tag_parser::http_from_attributes(&attrs, lower_script_http_params(body_stmts, diag), l),
        "pdf" | "document" | "htmltopdf" => {
            let action = if kw == "pdf" {
                get_attr(&attrs, "action").unwrap_or_else(|| "write".to_string())
            } else {
                "document".to_string()
            };
            let body = if !body_nodes.is_empty() {
                body_nodes
            } else if !body_stmts.is_empty() {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            } else {
                vec![]
            };
            Statement::Service {
                class: "Pdf".into(),
                action,
                result: get_attr(&attrs, "name"),
                attrs: attrs_to_service_pairs(attrs, &l),
                body,
                loc: l,
            }
        }
        "report" => Statement::Service {
            class: "Report".into(),
            action: "run".into(),
            result: get_attr(&attrs, "name"),
            attrs: attrs_to_service_pairs(attrs, &l),
            body: vec![],
            loc: l,
        },
        "collection" => {
            let action = get_attr(&attrs, "action").unwrap_or_else(|| "list".to_string());
            let result = if action.eq_ignore_ascii_case("list")
                || action.eq_ignore_ascii_case("categorylist")
            {
                get_attr(&attrs, "name")
            } else {
                None
            };
            Statement::Service {
                class: "Search".into(),
                action: "collection".into(),
                result,
                attrs: attrs_to_service_pairs(attrs, &l),
                body: vec![],
                loc: l,
            }
        }
        "index" => Statement::Service {
            class: "Search".into(),
            action: "index".into(),
            result: None,
            attrs: attrs_to_service_pairs(attrs, &l),
            body: vec![],
            loc: l,
        },
        "search" => Statement::Service {
            class: "Search".into(),
            action: "search".into(),
            result: get_attr(&attrs, "name"),
            attrs: attrs_to_service_pairs(attrs, &l),
            body: vec![],
            loc: l,
        },
        "mailpart" => {
            if has_body && body_nodes.is_empty() {
                body_nodes.push(TemplateNode::ScriptBlock { stmts: body_stmts, loc: l.clone() });
            }
            super::tag_parser::mail_part_from_attributes(&attrs, body_nodes, l)
        }
        "mail" => Statement::Mail {
            to: get_attr_expr(&attrs, "to").unwrap_or(Expression::StringLiteral {
                value: String::new(),
                loc: l.clone(),
            }),
            from: get_attr_expr(&attrs, "from").unwrap_or(Expression::StringLiteral {
                value: String::new(),
                loc: l.clone(),
            }),
            subject: get_attr_expr(&attrs, "subject").unwrap_or(Expression::StringLiteral {
                value: String::new(),
                loc: l.clone(),
            }),
            mail_type: get_attr(&attrs, "type").unwrap_or_else(|| "text".to_string()),
            server: get_attr_expr(&attrs, "server"),
            port: get_attr_expr(&attrs, "port"),
            cc: get_attr_expr(&attrs, "cc"),
            bcc: get_attr_expr(&attrs, "bcc"),
            replyto: get_attr_expr(&attrs, "replyto"),
            charset: get_attr_expr(&attrs, "charset"),
            body: if !body_nodes.is_empty() {
                body_nodes
            } else {
                vec![TemplateNode::ScriptBlock {
                    stmts: body_stmts,
                    loc: l.clone(),
                }]
            },
            params: Vec::new(),
            loc: l,
        },
        "ldap" => {
            let action = get_attr(&attrs, "action").unwrap_or_else(|| "query".to_string());
            let is_query = action.eq_ignore_ascii_case("query");
            Statement::Ldap {
                action,
                server: get_attr_expr(&attrs, "server").unwrap_or(Expression::StringLiteral {
                    value: String::new(),
                    loc: l.clone(),
                }),
                port: get_attr_expr(&attrs, "port"),
                username: get_attr_expr(&attrs, "username"),
                password: get_attr_expr(&attrs, "password"),
                start: get_attr_expr(&attrs, "start")
                    .or_else(|| get_attr_expr(&attrs, "basedn")),
                filter: get_attr_expr(&attrs, "filter"),
                attributes: get_attr_expr(&attrs, "attributes"),
                scope: get_attr(&attrs, "scope"),
                dn: get_attr_expr(&attrs, "dn").or_else(|| {
                    if is_query {
                        None
                    } else {
                        get_attr_expr(&attrs, "name")
                    }
                }),
                name: if is_query {
                    get_attr(&attrs, "name")
                } else {
                    None
                },
                loc: l,
            }
        },
        "file" => super::tag_parser::file_from_attributes(&attrs, l),
        _ => Statement::UnsupportedTag {
            name: raw_kw,
            raw,
            loc: l,
        },
    }
}

fn attrs_to_service_pairs(
    attrs: Vec<(String, Option<Expression>)>,
    loc: &SourceLocation,
) -> Vec<(String, Expression)> {
    attrs
        .into_iter()
        .map(|(k, v)| {
            (
                k.to_lowercase(),
                v.unwrap_or(Expression::BoolLiteral {
                    value: true,
                    loc: loc.clone(),
                }),
            )
        })
        .collect()
}

fn loc_of(pair: &Pair<Rule>, file: &str) -> SourceLocation {
    super::source_location(pair.as_span(), file)
}

pub(crate) fn lower_script_block(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Vec<Statement> {
    match pair.as_rule() {
        Rule::script_body => {
            let inner = pair
                .into_inner()
                .find(|part| matches!(part.as_rule(), Rule::script_block | Rule::script_statement))
                .unwrap();
            lower_script_block(inner, file, diag)
        }
        Rule::script_block => pair
            .into_inner()
            .find(|p| p.as_rule() == Rule::script_statement_list)
            .map(|p| lower_script_statement_list(p, file, diag))
            .unwrap_or_default(),
        Rule::script_statement => lower_script_statement(pair, file, diag).into_iter().collect(),
        Rule::script_statement_list => lower_script_statement_list(pair, file, diag),
        _ => pair
            .into_inner()
            .find(|p| p.as_rule() == Rule::script_statement_list)
            .map(|p| lower_script_statement_list(p, file, diag))
            .unwrap_or_default(),
    }
}

// ─── var / set / expr ────────────────────────────────────────────────────────

pub(super) fn lower_stmt_var(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let children: Vec<_> = pair.into_inner().collect();
    let name = children
        .iter()
        .find(|p| p.as_rule() == Rule::identifier)
        .map(|p| p.as_str().to_string())
        .unwrap_or_default();
    let rhs = children
        .iter()
        .find(|p| p.as_rule() == Rule::assignment_rhs);
    let target = Expression::Variable {
        scope: Some("local".to_string()),
        name,
        path: vec![],
        loc: l.clone(),
    };
    if let Some(op) = children.iter().find(|p| p.as_rule() == Rule::compound_assign_op) {
        let rhs = children.iter().find(|p| p.as_rule() == Rule::expression).unwrap();
        lower_compound_assignment(target, op.as_str(), lower_expr(rhs.clone(), file), l)
    } else if let Some(rhs) = rhs {
        let mut values = lower_assignment_rhs(rhs.clone(), file);
        let value = values.pop().unwrap();
        assignment_statement(target, values, value, l)
    } else {
        let value = Expression::StringLiteral { value: String::new(), loc: l.clone() };
        Statement::Set { target, value, loc: l }
    }
}

pub(super) fn lower_stmt_compound_set(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let mut children: Vec<_> = pair.into_inner().collect();
    // stmt_compound_set = expression ~ compound_assign_op ~ expression ~ ";"
    if children.len() >= 3 {
        let target = lower_expr(children.remove(0), file);
        let op_pair = children.remove(0);
        let rhs = lower_expr(children.remove(0), file);
        lower_compound_assignment(target, op_pair.as_str(), rhs, l)
    } else {
        Statement::ErrorNode {
            message: "stmt_compound_set: malformed".to_string(),
            raw: String::new(),
            loc: l,
        }
    }
}

fn lower_compound_assignment(target: Expression, operator: &str, rhs: Expression, loc: SourceLocation) -> Statement {
    let op = match operator.trim() {
        "-=" => BinaryOperator::Sub,
        "*=" => BinaryOperator::Mul,
        "/=" => BinaryOperator::Div,
        "\\=" => BinaryOperator::IntDiv,
        "%=" => BinaryOperator::Mod,
        "&=" => BinaryOperator::Concat,
        _ => BinaryOperator::Add,
    };
    let value = Expression::BinaryOp {
        op,
        lhs: Box::new(target.clone()),
        rhs: Box::new(rhs),
        loc: loc.clone(),
    };
    Statement::Set { target, value, loc }
}

fn lower_stmt_inc_dec(pair: Pair<Rule>, _file: &str, l: SourceLocation) -> Statement {
    let children: Vec<_> = pair.into_inner().collect();
    let mut name = String::new();
    let mut is_dec = false;
    for c in children {
        match c.as_rule() {
            Rule::identifier => name = c.as_str().to_string(),
            Rule::inc_dec_op => is_dec = c.as_str().trim() == "--",
            _ => {}
        }
    }
    let target = Expression::Variable { scope: None, name, path: vec![], loc: l.clone() };
    let op = if is_dec { BinaryOperator::Sub } else { BinaryOperator::Add };
    let value = Expression::BinaryOp {
        op,
        lhs: Box::new(target.clone()),
        rhs: Box::new(Expression::NumberLiteral { value: 1.0, loc: l.clone() }),
        loc: l.clone(),
    };
    Statement::Set { target, value, loc: l }
}

pub(super) fn lower_stmt_set(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let mut children = pair.into_inner();
    let target = lower_expr(children.next().unwrap(), file);
    let mut values = lower_assignment_rhs(children.next().unwrap(), file);
    let value = values.pop().unwrap();
    assignment_statement(target, values, value, l)
}

fn lower_assignment_rhs(pair: Pair<Rule>, file: &str) -> Vec<Expression> {
    pair.into_inner().filter(|part| part.as_rule() == Rule::expression)
        .map(|part| lower_expr(part, file)).collect()
}

fn assignment_statement(target: Expression, mut others: Vec<Expression>, value: Expression, loc: SourceLocation) -> Statement {
    if others.is_empty() {
        Statement::Set { target, value, loc }
    } else {
        others.insert(0, target);
        Statement::SetChain { targets: others, value, loc }
    }
}

pub(super) fn lower_stmt_expr(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let expr = lower_expr(pair.into_inner().next().unwrap(), file);
    Statement::Expr { expr, loc: l }
}

// ─── if / else if / else ─────────────────────────────────────────────────────

fn lower_stmt_if(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let mut children: Vec<_> = pair.into_inner().filter(|part| part.as_rule() != Rule::line_comment).collect();
    // stmt_if = "if" "(" expression ")" script_body ~ script_gap
    //           (kw_else ~ "if" ~ "(" ~ expression ~ ")" ~ script_body ~ script_gap)*
    //           (kw_else ~ script_gap ~ script_body)?
    //           ~ stmt_semi
    // Pest still surfaces silent `kw_else_a` and trailing `stmt_semi` as children —
    // skip those so they don't overwrite the real else body with an empty Vec.

    let condition = lower_expr(children.remove(0), file);
    let consequent = lower_script_block(children.remove(0), file, diag);

    let mut alternates = Vec::new();
    let mut else_body = None;

    while !children.is_empty() {
        let next_rule = children[0].as_rule();
        if matches!(next_rule, Rule::kw_else_a | Rule::stmt_semi) {
            children.remove(0);
            continue;
        }
        if is_expr_rule(next_rule) {
            let cond = lower_expr(children.remove(0), file);
            // else-if body is the next script_body (skip stray kw_else/semi if any)
            while !children.is_empty()
                && matches!(children[0].as_rule(), Rule::kw_else_a | Rule::stmt_semi)
            {
                children.remove(0);
            }
            let body = lower_script_block(children.remove(0), file, diag);
            alternates.push(ElseIf { condition: cond, body });
        } else if matches!(
            next_rule,
            Rule::script_body | Rule::script_block | Rule::script_statement | Rule::script_statement_list
        ) {
            else_body = Some(lower_script_block(children.remove(0), file, diag));
        } else {
            // Unknown trailing token — drop rather than clobber else_body.
            children.remove(0);
        }
    }

    Statement::If { condition, consequent, alternates, else_body, loc: l }
}

fn is_expr_rule(r: Rule) -> bool {
    matches!(r,
        Rule::expression | Rule::expr_ternary | Rule::expr_elvis | Rule::expr_imp
        | Rule::expr_eqv | Rule::expr_xor | Rule::expr_or | Rule::expr_and
        | Rule::expr_not | Rule::expr_compare | Rule::expr_concat | Rule::expr_add
        | Rule::expr_mul | Rule::expr_unary | Rule::expr_power | Rule::expr_postfix
        | Rule::expr_primary | Rule::literal | Rule::function_call
        | Rule::new_expression | Rule::variable
    )
}

// ─── for loops ───────────────────────────────────────────────────────────────

fn lower_stmt_for_index(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let mut var = None;
    let mut init = None;
    let mut cond = None;
    let mut step_value = None;
    let mut step_target = None;
    let mut body = Vec::new();
    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::for_init => {
                let mut parts = child.into_inner()
                    .filter(|p| !matches!(p.as_rule(), Rule::kw_var_a | Rule::line_comment));
                var = parts.next().map(|p| p.as_str().to_owned());
                init = parts.next().map(|p| lower_expr(p, file));
            }
            Rule::expression => cond = Some(lower_expr(child, file)),
            Rule::for_step => {
                let step = child.into_inner().next().unwrap();
                let (target, value) = match step.as_rule() {
                    Rule::stmt_compound_set => {
                        let Statement::Set { target, value, .. } =
                            lower_stmt_compound_set(step, file, l.clone()) else { unreachable!() };
                        (Some(target), value)
                    }
                    Rule::for_assignment => {
                        let mut parts = step.into_inner();
                        (Some(lower_expr(parts.next().unwrap(), file)), lower_expr(parts.next().unwrap(), file))
                    }
                    _ => (None, lower_expr(step, file)),
                };
                step_target = target;
                step_value = Some(value);
            }
            Rule::script_body => body = lower_script_block(child, file, diag),
            _ => {}
        }
    }
    Statement::Loop {
        kind: LoopKind::ScriptFor { var, init, cond, direct_step: step_target.is_none(), step_target, step_value },
        body,
        label: None,
        loc: l,
    }
}

fn lower_stmt_for_in(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    // stmt_for_in = "for" "(" kw_var? identifier kw_in expression ")" script_block
    let children: Vec<_> = pair
        .into_inner()
        .filter(|p| !matches!(p.as_rule(), Rule::kw_var_a | Rule::kw_in_a | Rule::stmt_semi))
        .collect();
    let var = children[0].as_str().to_string();
    let collection = lower_expr(children[1].clone(), file);
    let body = lower_script_block(children[2].clone(), file, diag);
    // CF `for (k in collection)` binds keys for structs/arrays-as-structs.
    Statement::Loop {
        kind: LoopKind::Collection {
            item: var,
            value: None,
            collection,
        },
        body,
        label: None,
        loc: l,
    }
}

fn lower_stmt_while(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    // Filter silent/trailing tokens so stmt_semi cannot shift body indexing.
    let children: Vec<_> = pair
        .into_inner()
        .filter(|p| !matches!(p.as_rule(), Rule::stmt_semi | Rule::line_comment | Rule::kw_do))
        .collect();
    let cond = lower_expr(children[0].clone(), file);
    let body = lower_script_block(children[1].clone(), file, diag);
    Statement::Loop {
        kind: LoopKind::Condition { cond },
        body,
        label: None,
        loc: l,
    }
}

fn lower_stmt_do_while(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let children: Vec<_> = pair
        .into_inner()
        .filter(|p| !matches!(p.as_rule(), Rule::stmt_semi | Rule::line_comment | Rule::kw_do))
        .collect();
    let body = lower_script_block(children[0].clone(), file, diag);
    let cond = lower_expr(children[1].clone(), file);
    Statement::Loop {
        kind: LoopKind::DoWhile { cond },
        body,
        label: None,
        loc: l,
    }
}

// ─── switch ──────────────────────────────────────────────────────────────────

fn lower_stmt_switch(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let mut children = pair.into_inner();
    let discriminant = lower_expr(children.next().unwrap(), file);
    let mut cases = Vec::new();
    let mut default = None;

    for child in children.filter(|p| p.as_rule() == Rule::switch_section) {
        let section = child.into_inner().next().unwrap();
        let kind = section.as_rule();
        let mut parts = section.into_inner();
        if kind == Rule::switch_case {
            let value = parts.find(|p| p.as_rule() == Rule::expression).unwrap();
            let body = parts.find(|p| p.as_rule() == Rule::switch_body).unwrap();
            cases.push(SwitchCase {
                values: vec![lower_expr(value, file)],
                delimiters: None,
                body: lower_switch_body(body, file, diag),
            });
        } else {
            let body = parts.find(|p| p.as_rule() == Rule::switch_body).unwrap();
            default = Some(lower_switch_body(body, file, diag));
        }
    }

    Statement::Switch {
        discriminant,
        // Adjacent labels share the first nonempty case body.
        cases: coalesce_switch_cases(cases),
        default,
        loc: l,
    }
}

fn lower_switch_body(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Vec<Statement> {
    pair.into_inner()
        .flat_map(|part| match part.as_rule() {
            Rule::script_block => lower_script_block(part, file, diag),
            Rule::script_statement_list => lower_script_statement_list(part, file, diag),
            _ => Vec::new(),
        })
        .collect()
}

fn coalesce_switch_cases(cases: Vec<SwitchCase>) -> Vec<SwitchCase> {
    let mut out: Vec<SwitchCase> = Vec::new();
    let mut pending: Vec<Expression> = Vec::new();
    for c in cases {
        if c.body.is_empty() {
            pending.extend(c.values);
            continue;
        }
        let mut values = std::mem::take(&mut pending);
        values.extend(c.values);
        out.push(SwitchCase {
            values,
            delimiters: None,
            body: c.body,
        });
    }
    if !pending.is_empty() {
        out.push(SwitchCase {
            values: pending,
            delimiters: None,
            body: vec![],
        });
    }
    out
}

// ─── return / break / continue ───────────────────────────────────────────────

fn lower_stmt_return(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    // `kw_return_a` (atomic) may surface as a child even though `kw_return` is silent.
    let value = pair.into_inner().find_map(|p| match p.as_rule() {
        Rule::kw_return_a | Rule::stmt_semi => None,
        Rule::return_assignment => {
            let mut parts = p.into_inner();
            let lhs = lower_expr(parts.next().unwrap(), file);
            let rhs = lower_expr(parts.next().unwrap(), file);
            Some(Expression::BinaryOp {
                op: BinaryOperator::Assign,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
                loc: l.clone(),
            })
        }
        _ => Some(lower_expr(p, file)),
    });
    Statement::Return { value, loc: l }
}

// ─── try / catch / finally / throw ───────────────────────────────────────────

fn lower_stmt_try(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let mut body = Vec::new();
    let mut seen_try_body = false;
    let mut catches = Vec::new();
    let mut finally = None;
    // `finally` keyword surfaced (silent wrapper) — next script_block is finally body.
    let mut expect_finally = false;

    let children: Vec<_> = pair.into_inner().collect();
    let mut i = 0;
    while i < children.len() {
        match children[i].as_rule() {
            Rule::kw_try_a | Rule::kw_catch_a | Rule::stmt_semi => {}
            Rule::kw_finally_a => {
                expect_finally = true;
            }
            Rule::script_block => {
                if expect_finally {
                    finally = Some(lower_script_block(children[i].clone(), file, diag));
                    expect_finally = false;
                } else if !seen_try_body {
                    body = lower_script_block(children[i].clone(), file, diag);
                    seen_try_body = true;
                } else {
                    // Catch body not consumed above (shouldn't happen) — don't steal as finally.
                    // Legacy: second bare block after catches was treated as finally when
                    // kw_finally_a was filtered out; keep that only if no catches pending.
                    if catches.is_empty() && finally.is_none() {
                        finally = Some(lower_script_block(children[i].clone(), file, diag));
                    }
                }
            }
            Rule::catch_type_script => {
                let cf_type = children[i].as_str().trim().trim_matches(['"', '\'']).to_string();
                let var_name = if i + 1 < children.len() && children[i + 1].as_rule() == Rule::identifier {
                    i += 1;
                    children[i].as_str().to_string()
                } else {
                    "e".to_string()
                };
                let catch_block = if i + 1 < children.len() && children[i + 1].as_rule() == Rule::script_block {
                    i += 1;
                    lower_script_block(children[i].clone(), file, diag)
                } else {
                    vec![]
                };
                catches.push(CatchClause { cf_type, var_name, body: catch_block });
            }
            Rule::identifier => {
                // catch (varName) without explicit type -> Any
                let var_name = children[i].as_str().to_string();
                let catch_block = if i + 1 < children.len() && children[i + 1].as_rule() == Rule::script_block {
                    i += 1;
                    lower_script_block(children[i].clone(), file, diag)
                } else {
                    vec![]
                };
                catches.push(CatchClause { cf_type: "Any".to_string(), var_name, body: catch_block });
            }
            _ => {}
        }
        i += 1;
    }

    Statement::Try { body, catches, finally, loc: l }
}

fn lower_stmt_throw(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    // Skip atomic keyword tokens (`kw_throw_a`) that surface despite silent wrappers.
    let inner = pair.into_inner().find(|p| {
        !matches!(
            p.as_rule(),
            Rule::kw_throw_a | Rule::stmt_semi
        )
    });
    let Some(inner) = inner else {
        return Statement::Throw {
            cf_type: "Application".to_string(),
            message: None,
            detail: None,
            error_code: None,
            extended_info: None,
            loc: l,
        };
    };
    if inner.as_rule() == Rule::arg_list {
        let args = lower_arg_list(inner, file);
        let mut cf_type = "Application".to_string();
        let mut message = None;
        let mut detail = None;
        let mut error_code = None;
        let mut extended_info = None;
        for (idx, arg) in args.into_iter().enumerate() {
            match arg {
                Argument::Named { name, value } => match name.to_lowercase().as_str() {
                    "type" => {
                        if let Expression::StringLiteral { value: s, .. } = value {
                            cf_type = s;
                        }
                    }
                    "message" => message = Some(value),
                    "detail" => detail = Some(value),
                    "errorcode" => error_code = Some(value),
                    "extendedinfo" => extended_info = Some(value),
                    _ => {}
                },
                Argument::Positional(value) => {
                    if idx == 0 && message.is_none() {
                        message = Some(value);
                    }
                }
            }
        }
        return Statement::Throw {
            cf_type,
            message,
            detail,
            error_code,
            extended_info,
            loc: l,
        };
    }

    let expr = lower_expr(inner, file);
    let cf_type = match &expr {
        Expression::New { class_name, .. } => class_name.clone(),
        _ => "Application".to_string(),
    };
    Statement::Throw {
        cf_type,
        message: Some(expr),
        detail: None,
        error_code: None,
        extended_info: None,
        loc: l,
    }
}

// ─── function / component declarations ───────────────────────────────────────

fn lower_stmt_function_decl(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let span = pair.as_span();
    let prefix = span.get_input()[..span.start()].trim_end();
    let annotations = prefix.strip_suffix("*/").and_then(|before_end| {
        let start = before_end.rfind("/*")?;
        before_end[start..].strip_prefix("/**")
    });
    // fn_access_mod* ~ fn_return_type? ~ kw_function ~ identifier
    // ~ "(" ~ fn_param_list ~ ")" ~ (":" ~ identifier)? ~ fn_script_attr* ~ script_block
    let children: Vec<_> = pair
        .into_inner()
        .filter(|p| p.as_rule() != Rule::kw_function_a)
        .collect();
    let mut idx = 0;

    let mut access = AccessModifier::Public;
    let mut is_static = false;
    let mut is_final = false;
    let mut is_abstract = false;
    let mut is_async = false;
    while idx < children.len() && children[idx].as_rule() == Rule::fn_access_mod {
        match children[idx].as_str().to_lowercase().as_str() {
            "private" => access = AccessModifier::Private,
            "protected" => access = AccessModifier::Protected,
            "remote" => access = AccessModifier::Remote,
            "package" => access = AccessModifier::Package,
            "public" => access = AccessModifier::Public,
            "static" => is_static = true,
            "final" => is_final = true,
            "abstract" => is_abstract = true,
            "async" => is_async = true,
            _ => {}
        }
        idx += 1;
    }

    let mut return_type = None;
    if idx < children.len() && children[idx].as_rule() == Rule::fn_return_type {
        // `fn_return_type` wraps `fn_type_name` (may be dotted: pkg.Foo).
        let raw = children[idx]
            .clone()
            .into_inner()
            .find(|p| p.as_rule() == Rule::fn_type_name)
            .map(|p| p.as_str().trim().to_string())
            .unwrap_or_else(|| children[idx].as_str().trim().to_string());
        return_type = Some(raw);
        idx += 1;
    }

    let name = children
        .get(idx)
        .map(|p| p.as_str().to_string())
        .unwrap_or_else(|| "anonymous".to_string());
    idx += 1;

    let mut args = if idx < children.len() && children[idx].as_rule() == Rule::fn_param_list {
        let params = lower_fn_param_list(children[idx].clone(), file);
        idx += 1;
        params
    } else {
        vec![]
    };

    // Optional `: returnType` — `fn_type_name` (may be dotted) before attrs/block
    if idx < children.len()
        && children[idx].as_rule() == Rule::fn_type_name
        && idx + 1 < children.len()
        && matches!(
            children[idx + 1].as_rule(),
            Rule::fn_script_attr | Rule::script_block
        )
    {
        return_type = Some(children[idx].as_str().trim().to_string());
        idx += 1;
    } else if idx < children.len()
        && children[idx].as_rule() == Rule::identifier
        && idx + 1 < children.len()
        && matches!(
            children[idx + 1].as_rule(),
            Rule::fn_script_attr | Rule::script_block
        )
    {
        return_type = Some(children[idx].as_str().trim().to_string());
        idx += 1;
    }

    let mut output = true;
    let mut fn_hint: Option<String> = None;
    let mut fn_display_name: Option<String> = None;
    let mut roles: Option<String> = None;
    let mut extra = std::collections::BTreeMap::new();
    for line in annotations.into_iter().flat_map(str::lines) {
        let Some(annotation) = line.trim().trim_start_matches('*').trim_start().strip_prefix('@') else {
            continue;
        };
        let (key, value) = annotation.split_once(char::is_whitespace).unwrap_or((annotation, ""));
        if key.is_empty() {
            continue;
        }
        let value = value.trim().to_owned();
        let (argument, label) = key.split_once('.').unwrap_or((key, "hint"));
        if let Some(arg) = args.iter_mut().find(|arg| arg.name.eq_ignore_ascii_case(argument)) {
            if label.eq_ignore_ascii_case("hint") {
                if arg.hint.is_none() {
                    arg.hint = Some(value);
                }
            } else {
                arg.extra.entry(label.to_ascii_lowercase()).or_insert(value);
            }
        } else if key.eq_ignore_ascii_case("hint") {
            fn_hint = Some(value);
        } else {
            extra.insert(key.to_ascii_lowercase(), value);
        }
    }
    while idx < children.len() && children[idx].as_rule() == Rule::fn_script_attr {
        let mut parts = children[idx].clone().into_inner();
        let key = parts
            .next()
            .map(|p| p.as_str().to_lowercase())
            .unwrap_or_default();
        let val_raw = parts.next().map(|p| p.as_str().to_string()).unwrap_or_default();
        let val_trim = val_raw.trim_matches('"').trim_matches('\'').to_string();
        let val = val_trim.to_lowercase();
        match key.as_str() {
            "output" => {
                output = matches!(val.as_str(), "true" | "yes" | "1");
                extra.insert(key, val_trim);
            }
            "returntype" => {
                return_type = Some(val_trim);
            }
            "hint" => {
                fn_hint = Some(val_trim);
            }
            "displayname" => {
                fn_display_name = Some(val_trim);
            }
            "roles" => {
                roles = Some(val_trim);
            }
            _ => {
                extra.insert(key, val_trim);
            }
        }
        idx += 1;
    }
    // Interface-style stubs end with `;` instead of a block.
    let body = if idx < children.len() && children[idx].as_rule() == Rule::script_block {
        lower_script_block(children[idx].clone(), file, diag)
    } else {
        vec![]
    };

    Statement::FunctionDecl {
        name,
        access,
        return_type,
        output,
        args,
        body,
        hint: fn_hint,
        display_name: fn_display_name,
        roles,
        is_static,
        is_final,
        is_abstract,
        is_async,
        extra,
        loc: l,
    }
}

pub(crate) fn lower_fn_param_list(pair: Pair<Rule>, file: &str) -> Vec<ArgumentDecl> {
    pair.into_inner()
        .filter(|p| p.as_rule() == Rule::fn_param)
        .map(|p| lower_fn_param(p, file))
        .collect()
}

fn lower_fn_param(pair: Pair<Rule>, file: &str) -> ArgumentDecl {
    // fn_param = required? (fn_type_name identifier | identifier) ("=" expression)? fn_script_attr*
    let children: Vec<_> = pair.into_inner().collect();

    let required = children.iter().any(|part| part.as_rule() == Rule::kw_required_a);

    let mut type_hint: Option<String> = None;
    let mut name = String::new();
    let mut default: Option<Expression> = None;
    let mut hint: Option<String> = None;
    let mut extra = std::collections::BTreeMap::new();

    for child in &children {
        match child.as_rule() {
            Rule::fn_type_name => type_hint = Some(child.as_str().trim().to_string()),
            Rule::identifier => name = child.as_str().to_string(),
            Rule::fn_script_attr => {
                let mut parts = child.clone().into_inner();
                let key = parts
                    .next()
                    .map(|p| p.as_str().to_lowercase())
                    .unwrap_or_default();
                let val_raw = parts.next().map(|p| p.as_str().to_string()).unwrap_or_default();
                let val = val_raw.trim_matches('"').trim_matches('\'').to_string();
                match key.as_str() {
                    "hint" => hint = Some(val),
                    "type" | "typehint" => {
                        if type_hint.is_none() {
                            type_hint = Some(val);
                        }
                    }
                    "required" => {
                        // already handled via kw; ignore attr form
                    }
                    _ => {
                        extra.insert(key, val);
                    }
                }
            }
            Rule::expression | Rule::expr_ternary | Rule::expr_or | Rule::expr_and
            | Rule::expr_not | Rule::expr_compare | Rule::expr_concat | Rule::expr_add
            | Rule::expr_mul | Rule::expr_unary | Rule::expr_power | Rule::expr_postfix
            | Rule::expr_primary | Rule::literal | Rule::function_call
            | Rule::new_expression | Rule::variable => {
                default = Some(lower_expr(child.clone(), file));
            }
            _ => {}
        }
    }

    ArgumentDecl {
        name,
        type_hint,
        required,
        default,
        hint,
        extra,
    }
}

pub fn lower_stmt_component_decl_pair(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Statement {
    let l = loc_of(&pair, file);
    lower_stmt_component_decl(pair, file, diag, l)
}

fn lower_stmt_component_decl(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    // stmt_component_decl = fn_access_mod* ~ component ~ component_attr* ~ script_block
    let mut is_final = false;
    let mut is_abstract = false;
    for child in pair.clone().into_inner() {
        if child.as_rule() == Rule::fn_access_mod {
            match child.as_str().to_lowercase().as_str() {
                "final" => is_final = true,
                "abstract" => is_abstract = true,
                _ => {}
            }
        }
    }
    let mut parts = lower_component_parts(pair, file, diag);
    if is_final {
        parts.extra.insert("final".into(), "true".into());
    }
    if is_abstract {
        parts.extra.insert("abstract".into(), "true".into());
    }
    Statement::ComponentDecl {
        name: parts
            .display_name
            .clone()
            .unwrap_or_else(|| "Component".to_string()),
        extends: parts.extends,
        implements: parts.implements,
        hint: parts.hint,
        display_name: parts.display_name,
        properties: parts.properties,
        init_body: parts.init_body,
        functions: parts.functions,
        static_body: parts.static_body,
        accessors: parts.accessors,
        output: parts.output,
        extra: parts.extra,
        loc: l,
    }
}

/// `interface [extends="A,B"] { function foo(); }`
pub fn lower_stmt_interface_decl_pair(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Statement {
    let l = loc_of(&pair, file);
    let parts = lower_component_parts(pair, file, diag);
    // Script interfaces list parents via `extends`; allow comma-separated.
    let extends = parts
        .extends
        .map(|s| {
            s.split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Statement::InterfaceDecl {
        name: parts
            .display_name
            .clone()
            .unwrap_or_else(|| "Interface".to_string()),
        extends,
        functions: parts.functions,
        hint: parts.hint,
        display_name: parts.display_name,
        extra: parts.extra,
        loc: l,
    }
}

fn lower_stmt_static_block(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
    l: SourceLocation,
) -> Statement {
    let body = pair
        .into_inner()
        .find(|p| p.as_rule() == Rule::script_block)
        .map(|p| lower_script_block(p, file, diag))
        .unwrap_or_default();
    Statement::StaticBlock { body, loc: l }
}

/// Shared fields from `component … { … }` / `new component { … }` bodies.
pub(crate) struct ComponentParts {
    pub extends: Option<String>,
    pub implements: Vec<String>,
    pub hint: Option<String>,
    pub display_name: Option<String>,
    pub properties: Vec<PropertyDecl>,
    pub init_body: Vec<Statement>,
    pub functions: Vec<Statement>,
    pub static_body: Vec<Statement>,
    pub accessors: bool,
    pub output: Option<bool>,
    pub extra: std::collections::BTreeMap<String, String>,
}

/// Lower `component_attr*` + `script_block` children (stmt or inline expression).
pub(crate) fn lower_component_parts(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> ComponentParts {
    let mut extends = None;
    let mut implements = Vec::new();
    let mut hint = None;
    let mut display_name = None;
    let mut accessors = None;
    let mut output = None;
    let mut extra = std::collections::BTreeMap::new();
    let mut body_block = None;

    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::component_attr => {
                let mut inner = child.into_inner();
                let key = inner
                    .next()
                    .map(|p| p.as_str().to_lowercase())
                    .unwrap_or_default();
                let val = Some(inner
                    .next()
                    .map(|p| p.as_str().trim_matches('"').trim_matches('\'').to_string())
                    .unwrap_or_default());
                match key.as_str() {
                    "extends" => extends = val,
                    "implements" => {
                        implements = val
                            .map(|s| s.split(',').map(|p| p.trim().to_string()).collect())
                            .unwrap_or_default();
                    }
                    "hint" => hint = val,
                    "displayname" | "name" => display_name = val,
                    "accessors" => {
                        accessors = Some(matches!(
                            val.as_deref().map(|v| v.trim().to_lowercase()).as_deref(),
                            Some("true" | "yes" | "1")
                        ));
                    }
                    "output" => {
                        output = val.as_deref().map(|v| {
                            matches!(v.trim().to_lowercase().as_str(), "true" | "yes" | "1")
                        });
                    }
                    _ => {
                        if let Some(v) = val {
                            extra.insert(key, v);
                        }
                    }
                }
            }
            Rule::script_block => body_block = Some(child),
            _ => {}
        }
    }

    let body_stmts = body_block
        .map(|p| lower_script_block(p, file, diag))
        .unwrap_or_default();

    let mut properties = Vec::new();
    let mut functions = Vec::new();
    let mut init_body = Vec::new();
    let mut static_body = Vec::new();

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
                extra: prop_extra,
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
                    extra: prop_extra,
                    loc: pl,
                });
            }
            Statement::StaticBlock { body, .. } => {
                static_body.extend(body);
            }
            Statement::FunctionDecl {
                name,
                access,
                return_type,
                output: mut fn_output,
                args,
                body,
                hint,
                display_name,
                roles,
                is_static,
                is_final,
                is_abstract,
                is_async,
                extra: fn_extra,
                loc: floc,
            } => {
                if let Some(false) = output {
                    if !fn_extra.contains_key("output") {
                        fn_output = false;
                    }
                }
                functions.push(Statement::FunctionDecl {
                    name,
                    access,
                    return_type,
                    output: fn_output,
                    args,
                    body,
                    hint,
                    display_name,
                    roles,
                    is_static,
                    is_final,
                    is_abstract,
                    is_async,
                    extra: fn_extra,
                    loc: floc,
                });
            }
            // Nested component/interface decls are not folded into the parent body.
            nested @ (Statement::ComponentDecl { .. } | Statement::InterfaceDecl { .. }) => {
                diag.warning(
                    codes::W001,
                    file,
                    nested.loc().start_line,
                    nested.loc().start_col,
                    "Nested component/interface declaration ignored inside outer type body",
                );
            }
            other => init_body.push(other),
        }
    }

    let accessors = accessors.unwrap_or_else(|| {
        extra.get("persistent").is_some_and(|value| {
            matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "yes" | "1")
        })
    });
    ComponentParts {
        extends,
        implements,
        hint,
        display_name,
        properties,
        init_body,
        functions,
        static_body,
        accessors,
        output,
        extra,
    }
}

// ─── param / property / include / abort ──────────────────────────────────────

fn lower_stmt_param(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let raw = pair.as_str();
    let mut attrs: Vec<(String, Option<Expression>)> = Vec::new();
    for child in pair.into_inner() {
        if matches!(child.as_rule(), Rule::param_typed | Rule::param_untyped) {
            let typed = child.as_rule() == Rule::param_typed;
            let mut fields = child.into_inner();
            let type_hint = typed.then(|| fields.next().unwrap().as_str().to_owned());
            let name = fields.next().unwrap().as_str().to_owned();
            let default = fields.next().map(|value| lower_expr(value, file));
            return Statement::Param {
                name,
                name_expr: None,
                type_hint,
                default,
                required: false,
                min: None,
                max: None,
                hint: None,
                extra: Default::default(),
                loc: l,
            };
        }
        if child.as_rule() != Rule::param_script_attr {
            continue;
        }
        let mut parts = child.into_inner();
        let key = parts
            .next()
            .map(|p| p.as_str().to_string())
            .unwrap_or_default();
        let val = parts.next().map(|p| lower_expr(p, file));
        attrs.push((key, val));
    }
    let name = get_attr(&attrs, "name").unwrap_or_default();
    let name_expr = get_attr_expr(&attrs, "name")
        .filter(|expr| !matches!(expr, Expression::StringLiteral { .. }));
    if name.trim().is_empty() && name_expr.is_none() {
        let message = "CFScript param requires a name attribute";
        diag.error(codes::E001, file, l.start_line, l.start_col, message);
        return Statement::ErrorNode {
            message: message.to_string(),
            raw: raw.replace("*/", "* /"),
            loc: l,
        };
    }
    let type_hint = get_attr(&attrs, "type");
    let default = get_attr_expr(&attrs, "default");
    let required = get_attr(&attrs, "required")
        .map(|v| v.to_lowercase() == "true")
        .unwrap_or(false);
    let min = get_attr_expr(&attrs, "min");
    let max = get_attr_expr(&attrs, "max");
    let extra = crate::parser::expr_parser::collect_extra_attrs(
        &attrs,
        &["name", "type", "default", "required", "min", "max", "hint"],
    );
    Statement::Param {
        name,
        name_expr,
        type_hint,
        default,
        required,
        min,
        max,
        hint: None,
        extra,
        loc: l,
    }
}

fn lower_stmt_property(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let children: Vec<_> = pair.into_inner().collect();
    if let Some(attrs_pair) = children
        .iter()
        .find(|p| matches!(p.as_rule(), Rule::prop_attr_list | Rule::attribute_list))
    {
        let attrs = lower_attribute_list(attrs_pair.clone(), file);
        let name = get_attr(&attrs, "name").unwrap_or_default();
        let type_hint = get_attr(&attrs, "type");
        let default = get_attr_expr(&attrs, "default");
        let extra = crate::parser::expr_parser::collect_extra_attrs(
            &attrs,
            &["name", "type", "default", "getter", "setter", "hint", "required"],
        );
        return Statement::Property {
            name,
            type_hint,
            default,
            getter: crate::parser::tag_parser::attr_bool(&attrs, "getter"),
            setter: crate::parser::tag_parser::attr_bool(&attrs, "setter"),
            hint: get_attr(&attrs, "hint"),
            required: crate::parser::tag_parser::attr_bool(&attrs, "required").unwrap_or(false),
            extra,
            loc: l,
        };
    }

    // Shorthand: `property string foo;` / `property foo = 1;` / `property pkg.Bar x;`
    let sh = children
        .into_iter()
        .find(|p| p.as_rule() == Rule::prop_shorthand);
    let mut type_hint = None;
    let mut name = String::new();
    let mut default = None;
    if let Some(sh) = sh {
        for child in sh.into_inner() {
            match child.as_rule() {
                Rule::fn_type_name => type_hint = Some(child.as_str().trim().to_string()),
                Rule::identifier => name = child.as_str().to_string(),
                Rule::expression
                | Rule::expr_ternary
                | Rule::expr_or
                | Rule::expr_and
                | Rule::expr_not
                | Rule::expr_compare
                | Rule::expr_concat
                | Rule::expr_add
                | Rule::expr_mul
                | Rule::expr_unary
                | Rule::expr_power
                | Rule::expr_postfix
                | Rule::expr_primary
                | Rule::literal
                | Rule::function_call
                | Rule::new_expression
                | Rule::variable => {
                    default = Some(lower_expr(child, file));
                }
                _ => {}
            }
        }
    }
    Statement::Property {
        name,
        type_hint,
        default,
        getter: None,
        setter: None,
        hint: None,
        required: false,
        extra: Default::default(),
        loc: l,
    }
}

fn lower_stmt_include(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    // Both `include path` and `include template=path` keep the path expression.
    let path_pair = pair.into_inner().nth(1).unwrap();
    let template = lower_expr(path_pair, file);
    Statement::Include { template, run_once: None, loc: l }
}

/// `import foo.bar;` / `import "pkg.*";` / `import foo.bar.*;`
fn lower_stmt_import(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let raw = pair.as_str().trim().trim_end_matches(';').trim();
    let body = raw["import".len()..].trim();
    let (path, wildcard) = if (body.starts_with('"') && body.ends_with('"'))
        || (body.starts_with('\'') && body.ends_with('\''))
    {
        let inner = &body[1..body.len() - 1];
        if let Some(p) = inner.strip_suffix(".*") {
            (p.to_string(), true)
        } else {
            (inner.to_string(), false)
        }
    } else if let Some(p) = body.strip_suffix(".*") {
        (p.trim().to_string(), true)
    } else {
        (body.to_string(), false)
    };
    let _ = file;
    Statement::Import {
        path,
        wildcard,
        loc: l,
    }
}




#[cfg(test)]
mod lowerer_body_tests {
    use super::*;
    use crate::diagnostics::DiagnosticCollector;
    use crate::parser::CfmlParser;
    use pest::Parser;

    fn parse_block(src: &str) -> Vec<Statement> {
        let wrapped = format!("{{{}}}", src);
        let pairs = CfmlParser::parse(Rule::script_block, &wrapped).expect("parse");
        let block = pairs.into_iter().next().unwrap();
        let mut diag = DiagnosticCollector::new();
        lower_script_block(block, "t.cfm", &mut diag)
    }

    #[test]
    fn script_if_else_keeps_else_body() {
        let stmts = parse_block(r#"if (1) { a=1; } else if (2) { b=2; } else { c=3; }"#);
        assert_eq!(stmts.len(), 1);
        match &stmts[0] {
            Statement::If {
                consequent,
                alternates,
                else_body,
                ..
            } => {
                assert!(!consequent.is_empty(), "consequent empty");
                assert_eq!(alternates.len(), 1, "expected one elseif");
                assert!(!alternates[0].body.is_empty(), "elseif body empty");
                let eb = else_body.as_ref().expect("else_body None");
                assert!(!eb.is_empty(), "else_body empty");
            }
            other => panic!("not if: {:?}", other),
        }
    }

    #[test]
    fn script_if_else_dynamic_instance_assign() {
        // Regression: bean setValue else branch must survive lowering.
        let stmts = parse_block(
            r##"if (isDefined("this.set#arguments.property#")) { x=1; } else { variables.instance["#arguments.property#"]=arguments.propertyValue; }"##,
        );
        match &stmts[0] {
            Statement::If { else_body, .. } => {
                let eb = else_body.as_ref().expect("else_body None");
                assert!(!eb.is_empty(), "else body dropped (stmt_semi clobber?)");
            }
            other => panic!("not if: {:?}", other),
        }
    }

    #[test]
    fn script_try_catch_finally_bodies() {
        let stmts = parse_block(r#"try { a=1; } catch (any e) { b=2; } finally { c=3; }"#);
        match &stmts[0] {
            Statement::Try {
                body,
                catches,
                finally,
                ..
            } => {
                assert!(!body.is_empty(), "try body empty");
                assert_eq!(catches.len(), 1);
                assert!(!catches[0].body.is_empty(), "catch body empty");
                let fb = finally.as_ref().expect("finally None");
                assert!(!fb.is_empty(), "finally body empty");
            }
            other => panic!("not try: {:?}", other),
        }
    }
}
