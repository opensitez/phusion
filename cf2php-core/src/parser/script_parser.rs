/// CFScript CST → AST lowerer.
///
/// Walks Pest `Pair<Rule>` nodes produced from `script_statement*` rules and
/// builds typed `Statement` AST nodes.
use pest::iterators::Pair;

use crate::ast::nodes::*;
use crate::diagnostics::DiagnosticCollector;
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
        .map(|s| lower_script_statement(s, file, diag))
        .collect()
}

/// Lower a single `script_statement` pair.
fn lower_script_statement(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Statement {
    let inner = pair.into_inner().next().unwrap();
    let l = loc_of(&inner, file);

    match inner.as_rule() {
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
        Rule::stmt_param => lower_stmt_param(inner, file, l),
        Rule::stmt_property => lower_stmt_property(inner, file, l),
        Rule::stmt_include => lower_stmt_include(inner, file, l),
        Rule::stmt_abort => Statement::Abort { status_code: None, message: None, loc: l },
        _ => Statement::ErrorNode {
            message: format!("Unknown script statement rule: {:?}", inner.as_rule()),
            raw: inner.as_str().to_string(),
            loc: l,
        },
    }
}

fn loc_of(pair: &Pair<Rule>, file: &str) -> SourceLocation {
    let span = pair.as_span();
    let (sl, sc) = span.start_pos().line_col();
    let (el, ec) = span.end_pos().line_col();
    SourceLocation::new(file, sl as u32, sc as u32, el as u32, ec as u32)
}

fn lower_script_block(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Vec<Statement> {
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
        Rule::script_statement => vec![lower_script_statement(pair, file, diag)],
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
        target: Expression::Variable { scope: None, name, path: vec![], loc: l.clone() },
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
    Statement::Loop {
        kind: LoopKind::Array { var, array: collection },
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
    // do { } while (cond); — emit as while with body first
    let mut children: Vec<_> = pair.into_inner().collect();
    let body = lower_script_block(children[0].clone(), file, diag);
    let cond = lower_expr(children[1].clone(), file);
    // PHP doesn't have a direct "run once then loop" in LoopKind; emit as a Condition loop.
    // The codegen will emit `while ($cond) { }` — close enough for a first pass.
    Statement::Loop {
        kind: LoopKind::Condition { cond },
        body,
        loc: l,
    }
}

// ─── switch ──────────────────────────────────────────────────────────────────

fn lower_stmt_switch(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    // We don't have a Switch AST node — lower to a chain of If/ElseIf.
    let mut children: Vec<_> = pair.into_inner().collect();
    let discriminant = lower_expr(children.remove(0), file);

    let mut cases: Vec<(Expression, Vec<Statement>)> = Vec::new();
    let mut default_body: Option<Vec<Statement>> = None;

    for child in children {
        match child.as_rule() {
            Rule::switch_case => {
                let mut inner: Vec<_> = child.into_inner().collect();
                let val = lower_expr(inner.remove(0), file);
                let stmts = inner.into_iter()
                    .filter(|p| p.as_rule() == Rule::script_statement)
                    .map(|s| lower_script_statement(s, file, diag))
                    .filter(|s| !matches!(s, Statement::Break { .. }))
                    .collect();
                cases.push((val, stmts));
            }
            Rule::switch_default => {
                let stmts = child.into_inner()
                    .filter(|p| p.as_rule() == Rule::script_statement)
                    .map(|s| lower_script_statement(s, file, diag))
                    .filter(|s| !matches!(s, Statement::Break { .. }))
                    .collect();
                default_body = Some(stmts);
            }
            _ => {}
        }
    }

    // Build If/ElseIf chain: if (disc == case1) { } else if (disc == case2) { } else { default }
    if cases.is_empty() {
        return Statement::If {
            condition: Expression::BoolLiteral { value: false, loc: l.clone() },
            consequent: vec![],
            alternates: vec![],
            else_body: default_body,
            loc: l,
        };
    }

    let (first_val, first_body) = cases.remove(0);
    let condition = Expression::BinaryOp {
        op: BinaryOperator::Eq,
        lhs: Box::new(discriminant.clone()),
        rhs: Box::new(first_val),
        loc: l.clone(),
    };

    let alternates = cases.into_iter().map(|(val, body)| {
        ElseIf {
            condition: Expression::BinaryOp {
                op: BinaryOperator::Eq,
                lhs: Box::new(discriminant.clone()),
                rhs: Box::new(val),
                loc: l.clone(),
            },
            body,
        }
    }).collect();

    Statement::If { condition, consequent: first_body, alternates, else_body: default_body, loc: l }
}

// ─── return / break / continue ───────────────────────────────────────────────

fn lower_stmt_return(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let value = pair.into_inner().next().map(|e| lower_expr(e, file));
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
                let cf_type = children[i].as_str().to_string();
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
    let inner = pair.into_inner().next().unwrap();
    if inner.as_rule() == Rule::arg_list {
        let args = lower_arg_list(inner, file);
        let mut cf_type = "Application".to_string();
        let mut message = None;
        let mut detail = None;
        let mut error_code = None;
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
                    _ => {}
                },
                Argument::Positional(value) => {
                    if idx == 0 && message.is_none() {
                        message = Some(value);
                    }
                }
            }
        }
        return Statement::Throw { cf_type, message, detail, error_code, loc: l };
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
        loc: l,
    }
}

// ─── function / component declarations ───────────────────────────────────────

fn lower_stmt_function_decl(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    // stmt_function_decl = fn_access_mod? kw_function identifier "(" fn_param_list ")" (":" identifier)? script_block
    let children: Vec<_> = pair
        .into_inner()
        .filter(|p| p.as_rule() != Rule::kw_function_a)
        .collect();
    let mut idx = 0;

    let access = if children[idx].as_rule() == Rule::fn_access_mod {
        let a = match children[idx].as_str().to_lowercase().as_str() {
            "private" => AccessModifier::Private,
            "protected" => AccessModifier::Protected,
            "remote" => AccessModifier::Remote,
            _ => AccessModifier::Public,
        };
        idx += 1;
        a
    } else {
        AccessModifier::Public
    };

    let name = children[idx].as_str().to_string();
    idx += 1;

    let args = if children[idx].as_rule() == Rule::fn_param_list {
        let params = lower_fn_param_list(children[idx].clone(), file);
        idx += 1;
        params
    } else {
        vec![]
    };

    // Optional return type after ":"
    let return_type = if idx < children.len() && children[idx].as_rule() == Rule::identifier {
        let rt = children[idx].as_str().to_string();
        idx += 1;
        Some(rt)
    } else {
        None
    };

    // script_block is last
    let body = lower_script_block(children[idx].clone(), file, diag);

    Statement::FunctionDecl { name, access, return_type, output: false, args, body, loc: l }
}

fn lower_fn_param_list(pair: Pair<Rule>, file: &str) -> Vec<ArgumentDecl> {
    pair.into_inner()
        .filter(|p| p.as_rule() == Rule::fn_param)
        .map(|p| lower_fn_param(p, file))
        .collect()
}

fn lower_fn_param(pair: Pair<Rule>, file: &str) -> ArgumentDecl {
    // fn_param = ("required")? identifier? identifier ("=" expression)?
    let raw = pair.as_str().trim().to_string();
    let mut children: Vec<_> = pair.into_inner().collect();

    let required = raw.to_lowercase().starts_with("required");

    // Find identifiers and optional default
    let mut identifiers: Vec<String> = Vec::new();
    let mut default: Option<Expression> = None;

    for child in &children {
        match child.as_rule() {
            Rule::identifier => identifiers.push(child.as_str().to_string()),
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

    // Last identifier is the param name; first (if two) is the type hint
    let (type_hint, name) = if identifiers.len() >= 2 {
        (Some(identifiers[0].clone()), identifiers[1].clone())
    } else {
        (None, identifiers.into_iter().next().unwrap_or_default())
    };

    ArgumentDecl { name, type_hint, required, default, hint: None }
}

pub fn lower_stmt_component_decl_pair(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector) -> Statement {
    let l = loc_of(&pair, file);
    lower_stmt_component_decl(pair, file, diag, l)
}

fn lower_stmt_component_decl(pair: Pair<Rule>, file: &str, diag: &mut DiagnosticCollector, l: SourceLocation) -> Statement {
    // stmt_component_decl = "component" component_attr* script_block
    let mut extends = None;
    let mut implements = Vec::new();
    let mut hint = None;
    let mut display_name = None;
    let mut body_block = None;

    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::component_attr => {
                let mut inner = child.into_inner();
                let key = inner.next().map(|p| p.as_str().to_lowercase()).unwrap_or_default();
                let val = inner.next().map(|p| p.as_str().trim_matches('"').trim_matches('\'').to_string());
                match key.as_str() {
                    "extends" => extends = val,
                    "implements" => {
                        implements = val.map(|s| s.split(',').map(|p| p.trim().to_string()).collect()).unwrap_or_default();
                    }
                    "hint" => hint = val,
                    "displayname" => display_name = val,
                    _ => {}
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

    for stmt in body_stmts {
        match stmt {
            Statement::Param { name: n, type_hint, default, loc: pl, .. } => {
                properties.push(PropertyDecl { name: n, type_hint, default, hint: None, loc: pl });
            }
            f @ Statement::FunctionDecl { .. } => functions.push(f),
            _ => {}
        }
    }

    Statement::ComponentDecl {
        name: display_name.clone().unwrap_or_else(|| "Component".to_string()),
        extends,
        implements,
        hint,
        display_name,
        properties,
        functions,
        loc: l,
    }
}

// ─── param / property / include / abort ──────────────────────────────────────

fn lower_stmt_param(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let attrs = lower_attribute_list(
        pair.into_inner().find(|p| p.as_rule() == Rule::attribute_list).unwrap(),
        file,
    );
    let name = get_attr(&attrs, "name").unwrap_or_default();
    let type_hint = get_attr(&attrs, "type");
    let default = get_attr_expr(&attrs, "default");
    let required = get_attr(&attrs, "required")
        .map(|v| v.to_lowercase() == "true")
        .unwrap_or(false);
    Statement::Param { name, type_hint, default, required, loc: l }
}

fn lower_stmt_property(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    let attrs = lower_attribute_list(
        pair.into_inner().find(|p| p.as_rule() == Rule::attribute_list).unwrap(),
        file,
    );
    let name = get_attr(&attrs, "name").unwrap_or_default();
    let type_hint = get_attr(&attrs, "type");
    let default = get_attr_expr(&attrs, "default");
    Statement::Param { name, type_hint, default, required: false, loc: l }
}

fn lower_stmt_include(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Statement {
    // stmt_include = "include" string_literal ";"
    let path_pair = pair.into_inner().next().unwrap();
    let raw = path_pair.as_str();
    let content = &raw[1..raw.len() - 1]; // strip quotes
    let template = Expression::StringLiteral {
        value: content.to_string(),
        loc: l.clone(),
    };
    Statement::Include { template, loc: l }
}
