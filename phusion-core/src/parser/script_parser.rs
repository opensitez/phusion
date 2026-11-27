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
        Rule::line_comment => return None,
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
        Rule::stmt_switch => lower_stmt_switch(inner, file, diag, l),
        Rule::stmt_return => lower_stmt_return(inner, file, l),
        Rule::stmt_break => Statement::Break { loc: l },
        Rule::stmt_continue => Statement::Continue { loc: l },
        Rule::stmt_try => lower_stmt_try(inner, file, diag, l),
        Rule::stmt_throw => lower_stmt_throw(inner, file, l),
        Rule::stmt_function_decl => lower_stmt_function_decl(inner, file, diag, l),
        Rule::stmt_component_decl => lower_stmt_component_decl(inner, file, diag, l),
        Rule::stmt_interface_decl => lower_stmt_interface_decl_pair(inner, file, diag),
        Rule::stmt_static_block => lower_stmt_static_block(inner, file, diag, l),
        Rule::stmt_import => lower_stmt_import(inner, file, l),
        Rule::stmt_param => lower_stmt_param(inner, file, l),
        Rule::stmt_property => lower_stmt_property(inner, file, l),
        Rule::stmt_include => lower_stmt_include(inner, file, l),
        Rule::stmt_abort => Statement::Abort { status_code: None, message: None, loc: l },
        Rule::stmt_rethrow => Statement::Rethrow { loc: l },
        Rule::stmt_exit => {
            // exit; / exit "loop"; / exit(method=...)
            let method = inner.into_inner().next().map(|p| {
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
    _diag: &mut DiagnosticCollector,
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
            Some(Rule::stmt_script_tag_query | Rule::stmt_script_tag_other)
        ) {
            children = children.remove(0).into_inner().collect();
        }
        if children.is_empty() {
            continue;
        }
        let tag_kw = children.remove(0).as_str().to_lowercase();
        let mut attrs = Vec::new();
        for child in children {
            if child.as_rule() == Rule::script_tag_attr {
                attrs.push(parse_script_tag_attr(child, file, &l));
            }
        }
        match tag_kw.as_str() {
            "procparam" => params.push(lower_procparam_from_script_attrs(&attrs, l)),
            "procresult" => results.push(lower_procresult_from_script_attrs(&attrs, l)),
            _ => {}
        }
    }
    (params, results)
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
    // stmt_script_tag_query / stmt_script_tag_other wrap the real children.
    if matches!(
        children.first().map(|c| c.as_rule()),
        Some(Rule::stmt_script_tag_query | Rule::stmt_script_tag_other)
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
    let kw = children.remove(0).as_str().to_lowercase();
    let mut attrs: Vec<(String, Option<Expression>)> = Vec::new();
    let mut body_stmts: Vec<Statement> = Vec::new();
    let mut body_nodes: Vec<TemplateNode> = Vec::new();
    let mut stored_params: Vec<ProcParamNode> = Vec::new();
    let mut stored_results: Vec<ProcResultNode> = Vec::new();

    for child in children {
        match child.as_rule() {
            Rule::script_tag_attr => {
                attrs.push(parse_script_tag_attr(child, file, &l));
            }
            Rule::script_block if kw == "storedproc" => {
                let (p, r) = lower_storedproc_script_body(child, file, diag);
                stored_params = p;
                stored_results = r;
            }
            Rule::script_block => {
                body_stmts = lower_script_block(child, file, diag);
            }
            Rule::script_raw_block => {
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

    match kw.as_str() {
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
            // `query name="q" { SELECT … }` — raw block becomes SqlLiteral.
            let sql_body: Vec<_> = body_nodes
                .iter()
                .filter_map(|n| match n {
                    TemplateNode::HtmlLiteral { text, .. } => {
                        Some(crate::ast::nodes::QueryBodyNode::SqlLiteral(text.clone()))
                    }
                    _ => None,
                })
                .collect();
            Statement::Query {
                name: get_attr(&attrs, "name"),
                datasource: get_attr_expr(&attrs, "datasource"),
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
            name: get_attr(&attrs, "name").unwrap_or_else(|| "dbinfo".into()),
            info_type: get_attr(&attrs, "type")
                .unwrap_or_else(|| "tables".into())
                .to_lowercase(),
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
            name: kw,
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
            let action = kw.clone();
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
        "http" => Statement::Http {
            method: get_attr(&attrs, "method").unwrap_or_else(|| "GET".to_string()),
            url: get_attr_expr(&attrs, "url").unwrap_or(Expression::StringLiteral {
                value: String::new(),
                loc: l.clone(),
            }),
            username: get_attr_expr(&attrs, "username"),
            password: get_attr_expr(&attrs, "password"),
            timeout: get_attr_expr(&attrs, "timeout"),
            result: get_attr(&attrs, "result"),
            params: Vec::new(),
            loc: l,
        },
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
        "file" => {
            let action = match get_attr(&attrs, "action").as_deref() {
                Some("write") => FileAction::Write,
                Some("append") => FileAction::Append,
                Some("delete") => FileAction::Delete,
                Some("upload") | Some("uploadall") => FileAction::Upload,
                Some("rename") => FileAction::Rename,
                Some("move") => FileAction::Move,
                Some("copy") => FileAction::Copy,
                _ => FileAction::Read,
            };
            Statement::File {
                action,
                file: get_attr_expr(&attrs, "file"),
                output: get_attr_expr(&attrs, "output"),
                source: get_attr_expr(&attrs, "source"),
                destination: get_attr_expr(&attrs, "destination"),
                variable: get_attr(&attrs, "variable"),
                result: get_attr(&attrs, "result"),
                filefield: get_attr(&attrs, "filefield"),
                nameconflict: get_attr(&attrs, "nameconflict"),
                accept: get_attr_expr(&attrs, "accept"),
                loc: l,
            }
        }
        _ => Statement::UnsupportedTag {
            name: kw,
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
    let span = pair.as_span();
    let (sl, sc) = span.start_pos().line_col();
    let (el, ec) = span.end_pos().line_col();
    SourceLocation::new(file, sl as u32, sc as u32, el as u32, ec as u32)
}

pub(crate) fn lower_script_block(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Vec<Statement> {
    match pair.as_rule() {
        Rule::script_body => {
            let inner = pair.into_inner().next().unwrap();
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

fn lower_stmt_var(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let children: Vec<_> = pair.into_inner().collect();
    // stmt_var = kw_var ~ identifier ~ "=" ~ expression ~ ";"
    let name = children
        .iter()
        .find(|p| p.as_rule() == Rule::identifier)
        .map(|p| p.as_str().to_string())
        .unwrap_or_default();
    let value = children
        .iter()
        .find(|p| is_expr_rule(p.as_rule()))
        .map(|p| lower_expr(p.clone(), file))
        .unwrap_or(Expression::NullLiteral { loc: l.clone() });
    Statement::Set {
        target: Expression::Variable {
            scope: Some("local".to_string()),
            name,
            path: vec![],
            loc: l.clone(),
        },
        value,
        loc: l,
    }
}

fn lower_stmt_compound_set(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let mut children: Vec<_> = pair.into_inner().collect();
    // stmt_compound_set = expression ~ compound_assign_op ~ expression ~ ";"
    if children.len() >= 3 {
        let target = lower_expr(children.remove(0), file);
        let op_pair = children.remove(0);
        let rhs = lower_expr(children.remove(0), file);
        let op = match op_pair.as_str().trim() {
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
            loc: l.clone(),
        };
        Statement::Set { target, value, loc: l }
    } else {
        Statement::ErrorNode {
            message: "stmt_compound_set: malformed".to_string(),
            raw: String::new(),
            loc: l,
        }
    }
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

fn lower_stmt_set(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let mut children: Vec<_> = pair.into_inner().collect();
    // stmt_set = expression ~ "=" ~ expression ~ ";"
    // Both sides are expression pairs — the first is the LHS
    if children.len() >= 2 {
        let target = lower_expr(children.remove(0), file);
        let value = lower_expr(children.remove(0), file);
        Statement::Set { target, value, loc: l }
    } else {
        Statement::ErrorNode {
            message: "stmt_set: expected two expressions".to_string(),
            raw: String::new(),
            loc: l,
        }
    }
}

fn lower_stmt_expr(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let expr = lower_expr(pair.into_inner().next().unwrap(), file);
    Statement::Expr { expr, loc: l }
}

// ─── if / else if / else ─────────────────────────────────────────────────────

fn lower_stmt_if(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let mut children: Vec<_> = pair.into_inner().collect();
    // stmt_if = "if" "(" expression ")" script_block
    //           ("else" "if" "(" expression ")" script_block)*
    //           ("else" script_block)?
    // The grammar captures: expression, script_block, (expression, script_block)*, (script_block)?

    let condition = lower_expr(children.remove(0), file);
    let consequent = lower_script_block(children.remove(0), file, diag);

    let mut alternates = Vec::new();
    let mut else_body = None;

    // Remaining children alternate: (expr, block)+ then optional block
    while !children.is_empty() {
        // peek: if the first remaining is an expression, it's an else-if pair
        let next = children[0].clone();
        if is_expr_rule(next.as_rule()) {
            let cond = lower_expr(children.remove(0), file);
            let body = lower_script_block(children.remove(0), file, diag);
            alternates.push(ElseIf { condition: cond, body });
        } else {
            // Final else block
            else_body = Some(lower_script_block(children.remove(0), file, diag));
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
    // stmt_for_index = "for" "(" kw_var? identifier "=" expression ";"
    //                            expression ";"
    //                            for_step ")" script_block
    let children: Vec<_> = pair
        .into_inner()
        .filter(|p| p.as_rule() != Rule::kw_var_a)
        .collect();
    let var = children[0].as_str().to_string();
    let from = lower_expr(children[1].clone(), file);
    let cond_expr = lower_expr(children[2].clone(), file);
    let step_pair = children[3].clone();
    let body = lower_script_block(children[4].clone(), file, diag);

    // Steps / conditions that don't fit Index semantics (`i *= 2`, `i > 0; i--`, …)
    // lower to a general script `for`.
    let cond_simple = matches!(
        cond_expr,
        Expression::BinaryOp { op: BinaryOperator::Lt | BinaryOperator::Lte, .. }
    );
    let bare_var = !var.is_empty() && var.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if bare_var {
        let step_value = for_step_general(&step_pair, file, &var, &l);
        if !cond_simple || step_value.is_some() {
            let step_value = step_value.unwrap_or_else(|| {
                // Simple step but non-`<`/`<=` condition: rebuild `var = var ± step`.
                let step = parse_for_step(step_pair.clone(), file, &l);
                Expression::BinaryOp {
                    op: BinaryOperator::Add,
                    lhs: Box::new(Expression::Variable { scope: None, name: var.clone(), path: vec![], loc: l.clone() }),
                    rhs: Box::new(step),
                    loc: l.clone(),
                }
            });
            return Statement::Loop {
                kind: LoopKind::ScriptFor { var, init: from, cond: cond_expr, step_value },
                body,
                loc: l,
            };
        }
    }

    // Derive upper bound `to` from standard `i <= N` or `i < N` condition
    let to = match cond_expr {
        Expression::BinaryOp { op: BinaryOperator::Lte, rhs, .. } => *rhs,
        Expression::BinaryOp { op: BinaryOperator::Lt, rhs, .. } => Expression::BinaryOp {
            op: BinaryOperator::Sub,
            lhs: rhs,
            rhs: Box::new(Expression::NumberLiteral { value: 1.0, loc: l.clone() }),
            loc: l.clone(),
        },
        other => other,
    };

    // Derive step expression from `for_step`
    let step = parse_for_step(step_pair, file, &l);

    Statement::Loop {
        kind: LoopKind::Index {
            var,
            from,
            to,
            step: Some(step),
        },
        body,
        loc: l,
    }
}

/// For steps that can't be modelled as a numeric Index increment, return the
/// new value of `var` (e.g. `i *= 2` → `i * 2`, `i = i - 1` → `i - 1`).
fn for_step_general(pair: &Pair<Rule>, file: &str, var: &str, l: &SourceLocation) -> Option<Expression> {
    let inner: Vec<_> = pair.clone().into_inner().collect();
    if inner.iter().any(|p| p.as_rule() == Rule::inc_dec_op) {
        return None;
    }
    let var_expr = || Expression::Variable { scope: None, name: var.to_string(), path: vec![], loc: l.clone() };
    if let Some(op) = inner.iter().find(|p| p.as_rule() == Rule::compound_assign_op) {
        let expr_p = inner.iter().find(|p| is_expr_rule(p.as_rule()))?;
        let op = match op.as_str().trim() {
            "+=" | "-=" => return None,
            "*=" => BinaryOperator::Mul,
            "/=" => BinaryOperator::Div,
            "\\=" => BinaryOperator::IntDiv,
            "%=" => BinaryOperator::Mod,
            "&=" => BinaryOperator::Concat,
            _ => return None,
        };
        return Some(Expression::BinaryOp {
            op,
            lhs: Box::new(var_expr()),
            rhs: Box::new(lower_expr(expr_p.clone(), file)),
            loc: l.clone(),
        });
    }
    // `identifier = expression` form (first child is the identifier).
    if inner.len() == 2 && inner[0].as_rule() == Rule::identifier && is_expr_rule(inner[1].as_rule()) {
        let e = lower_expr(inner[1].clone(), file);
        if let Expression::BinaryOp { op: BinaryOperator::Add, .. } = &e {
            return None;
        }
        return Some(e);
    }
    None
}

fn parse_for_step(pair: Pair<Rule>, file: &str, l: &SourceLocation) -> Expression {
    let inner: Vec<_> = pair.into_inner().collect();
    if let Some(op) = inner.iter().find(|p| p.as_rule() == Rule::inc_dec_op) {
        let v = if op.as_str().trim() == "--" { -1.0 } else { 1.0 };
        return Expression::NumberLiteral { value: v, loc: l.clone() };
    }
    if let Some(op) = inner.iter().find(|p| p.as_rule() == Rule::compound_assign_op) {
        if let Some(expr_p) = inner.iter().find(|p| is_expr_rule(p.as_rule())) {
            let e = lower_expr(expr_p.clone(), file);
            return if op.as_str().trim() == "-=" {
                Expression::UnaryOp { op: UnaryOperator::Neg, expr: Box::new(e), loc: l.clone() }
            } else {
                e
            };
        }
    }
    if let Some(expr_p) = inner.iter().find(|p| is_expr_rule(p.as_rule())) {
        let e = lower_expr(expr_p.clone(), file);
        // e.g. `i = i + 2` -> extract `2` if BinaryOp(Add/Sub, _, rhs)
        if let Expression::BinaryOp { op: BinaryOperator::Add, rhs, .. } = &e {
            return (**rhs).clone();
        }
        return e;
    }
    Expression::NumberLiteral { value: 1.0, loc: l.clone() }
}

fn lower_stmt_for_in(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    // stmt_for_in = "for" "(" kw_var? identifier kw_in expression ")" script_block
    let children: Vec<_> = pair
        .into_inner()
        .filter(|p| !matches!(p.as_rule(), Rule::kw_var_a | Rule::kw_in_a))
        .collect();
    let var = children[0].as_str().to_string();
    let collection = lower_expr(children[1].clone(), file);
    let body = lower_script_block(children[2].clone(), file, diag);
    // CF `for (k in collection)` binds keys for structs/arrays-as-structs.
    Statement::Loop {
        kind: LoopKind::Collection {
            item: var,
            collection,
        },
        body,
        loc: l,
    }
}

fn lower_stmt_while(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let mut children: Vec<_> = pair.into_inner().collect();
    let cond = lower_expr(children[0].clone(), file);
    let body = lower_script_block(children[1].clone(), file, diag);
    Statement::Loop {
        kind: LoopKind::Condition { cond },
        body,
        loc: l,
    }
}

fn lower_stmt_do_while(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let children: Vec<_> = pair.into_inner().collect();
    let body = lower_script_block(children[0].clone(), file, diag);
    let cond = lower_expr(children[1].clone(), file);
    Statement::Loop {
        kind: LoopKind::DoWhile { cond },
        body,
        loc: l,
    }
}

// ─── switch ──────────────────────────────────────────────────────────────────

fn lower_stmt_switch(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    let mut children: Vec<_> = pair.into_inner().collect();
    let discriminant = lower_expr(children.remove(0), file);

    let mut cases: Vec<SwitchCase> = Vec::new();
    let mut default_body: Option<Vec<Statement>> = None;

    for child in children {
        match child.as_rule() {
            Rule::switch_section => {
                let section = child.into_inner().next().unwrap();
                match section.as_rule() {
                    Rule::switch_case => {
                        let mut inner: Vec<_> = section.into_inner().collect();
                        // Pest still surfaces `kw_case_a` even though `kw_case` is silent.
                        let val_idx = inner
                            .iter()
                            .position(|p| p.as_rule() == Rule::expression)
                            .expect("switch case value expression");
                        let val = lower_expr(inner.remove(val_idx), file);
                        let stmts: Vec<Statement> = inner
                            .into_iter()
                            .filter(|p| p.as_rule() == Rule::script_statement)
                            .filter_map(|s| lower_script_statement(s, file, diag))
                            .collect();
                        // Empty body enables CFScript fall-through (`case 1: case 2: …`).
                        cases.push(SwitchCase {
                            values: vec![val],
                            body: stmts,
                        });
                    }
                    Rule::switch_default => {
                        let stmts = section
                            .into_inner()
                            .filter(|p| p.as_rule() == Rule::script_statement)
                            .filter_map(|s| lower_script_statement(s, file, diag))
                            .collect();
                        default_body = Some(stmts);
                    }
                    _ => {}
                }
            }
            // Legacy flat children (if grammar ever exposes them directly)
            Rule::switch_case => {
                let mut inner: Vec<_> = child.into_inner().collect();
                let val_idx = inner
                    .iter()
                    .position(|p| p.as_rule() == Rule::expression)
                    .expect("switch case value expression");
                let val = lower_expr(inner.remove(val_idx), file);
                let stmts = inner
                    .into_iter()
                    .filter(|p| p.as_rule() == Rule::script_statement)
                    .filter_map(|s| lower_script_statement(s, file, diag))
                    .collect();
                cases.push(SwitchCase {
                    values: vec![val],
                    body: stmts,
                });
            }
            Rule::switch_default => {
                let stmts = child
                    .into_inner()
                    .filter(|p| p.as_rule() == Rule::script_statement)
                    .filter_map(|s| lower_script_statement(s, file, diag))
                    .collect();
                default_body = Some(stmts);
            }
            _ => {}
        }
    }

    // Fold `case 1: case 2: body` empty fall-throughs into multi-value cases.
    let cases = coalesce_switch_cases(cases);

    Statement::Switch {
        discriminant,
        cases,
        default: default_body,
        loc: l,
    }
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
            body: c.body,
        });
    }
    if !pending.is_empty() {
        out.push(SwitchCase {
            values: pending,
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

    let children: Vec<_> = pair.into_inner().collect();
    let mut i = 0;
    while i < children.len() {
        match children[i].as_rule() {
            Rule::script_block => {
                if !seen_try_body {
                    body = lower_script_block(children[i].clone(), file, diag);
                    seen_try_body = true;
                } else {
                    finally = Some(lower_script_block(children[i].clone(), file, diag));
                }
            }
            Rule::catch_type_script => {
                let cf_type = children[i].as_str().trim().to_string();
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

    let args = if idx < children.len() && children[idx].as_rule() == Rule::fn_param_list {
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
    let mut output_set = false;
    let mut fn_hint: Option<String> = None;
    let mut fn_display_name: Option<String> = None;
    let mut roles: Option<String> = None;
    let mut extra = std::collections::BTreeMap::new();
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
                output_set = true;
                output = matches!(val.as_str(), "true" | "yes" | "1");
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
    let _ = output_set;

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
    let raw = pair.as_str().trim().to_string();
    let children: Vec<_> = pair.into_inner().collect();

    let required = raw.to_lowercase().starts_with("required");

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
    let mut accessors = false;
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
                let val = inner
                    .next()
                    .map(|p| p.as_str().trim_matches('"').trim_matches('\'').to_string());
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
                        accessors = matches!(
                            val.as_deref().map(|v| v.trim().to_lowercase()).as_deref(),
                            Some("true" | "yes" | "1")
                        );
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
            Statement::Param {
                name: n,
                type_hint,
                default,
                extra: param_extra,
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
                    extra: param_extra,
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

fn lower_stmt_param(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let mut attrs: Vec<(String, Option<Expression>)> = Vec::new();
    for child in pair.into_inner() {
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
        name_expr: None,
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
    // stmt_include = "include" (string_literal | expression) ";"
    // string_literal goes through lower_expr so include "#p#" interpolates.
    let path_pair = pair.into_inner().next().unwrap();
    let template = lower_expr(path_pair, file);
    Statement::Include { template, loc: l }
}

/// `import foo.bar;` / `import "pkg.*";` / `import foo.bar.*;`
fn lower_stmt_import(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let raw = pair.as_str().trim().trim_end_matches(';').trim();
    let body = raw
        .strip_prefix("import")
        .or_else(|| raw.strip_prefix("IMPORT"))
        .unwrap_or(raw)
        .trim();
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
