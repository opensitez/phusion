/// Expression CST → AST lowerer.
///
/// Walks Pest `Pair<Rule>` nodes produced from the expression grammar rules
/// and builds typed `Expression` AST nodes. The key challenge is the postfix
/// chain: `expr_postfix` produces a flat list of `postfix_op` children that
/// must be left-folded into a tree.
use pest::iterators::Pair;

use crate::ast::nodes::*;
use crate::diagnostics::DiagnosticCollector;
use crate::parser::Rule;

/// Entry point: lower any expression-level Rule pair to an Expression.
pub fn lower_expr(pair: Pair<Rule>, file: &str) -> Expression {
    match pair.as_rule() {
        Rule::expression => {
            let inner = pair.into_inner().next().unwrap();
            lower_expr(inner, file)
        }
        Rule::expr_ternary => lower_ternary(pair, file),
        Rule::expr_elvis => lower_binary_chain(pair, file, &["?:"]),
        Rule::expr_imp => lower_binary_chain(pair, file, &["IMP"]),
        Rule::expr_eqv => lower_binary_chain(pair, file, &["EQV"]),
        Rule::expr_xor => lower_binary_chain(pair, file, &["XOR"]),
        Rule::expr_or => lower_binary_chain(pair, file, &["OR", "||"]),
        Rule::expr_and => lower_binary_chain(pair, file, &["AND", "&&"]),
        Rule::expr_not => lower_not(pair, file),
        Rule::expr_compare => lower_compare(pair, file),
        Rule::expr_concat => lower_binary_chain(pair, file, &["&"]),
        Rule::expr_add => lower_binary_chain(pair, file, &["+", "-"]),
        Rule::expr_mul => lower_binary_chain(pair, file, &["*", "/", "\\", "MOD"]),
        Rule::expr_unary => lower_unary(pair, file),
        Rule::expr_power => lower_power(pair, file),
        Rule::expr_postfix => lower_postfix(pair, file),
        Rule::expr_primary => lower_primary(pair, file),
        Rule::literal => lower_literal(pair, file),
        // script_tag_attr_value / similar may surface bare string rules
        Rule::string_literal_dq | Rule::string_literal_sq => {
            let l = loc(&pair, file);
            let raw = pair.as_str();
            let quote = if pair.as_rule() == Rule::string_literal_dq { '"' } else { '\'' };
            let outer_start = pair.as_span().start();
            if let Some(child) = pair.into_inner().next() {
                lower_interpolated_attr(child, raw, outer_start, quote, file, l)
            } else {
                let content = &raw[1..raw.len() - 1];
                let value = if quote == '"' {
                    content.replace("\"\"", "\"").replace("##", "#")
                } else {
                    content.replace("''", "'").replace("##", "#")
                };
                Expression::StringLiteral { value, loc: l }
            }
        }
        Rule::function_call => lower_function_call(pair, file),
        Rule::inline_component_expression => {
            let mut diag = DiagnosticCollector::new();
            lower_inline_component(pair, file, &mut diag)
        }
        Rule::new_expression => lower_new(pair, file),
        Rule::variable => lower_variable(pair, file),
        Rule::anon_function => lower_anon_function(pair, file),
        Rule::arrow_function => lower_arrow_function(pair, file),
        Rule::odbc_date_literal => lower_odbc_date_literal(pair, file),
        _ => {
            // Delegate to inner for wrapper rules
            let mut inner = pair.into_inner();
            if let Some(child) = inner.next() {
                lower_expr(child, file)
            } else {
                Expression::NullLiteral { loc: SourceLocation::synthetic(file) }
            }
        }
    }
}

fn loc(pair: &Pair<Rule>, file: &str) -> SourceLocation {
    let span = pair.as_span();
    let (sl, sc) = span.start_pos().line_col();
    let (el, ec) = span.end_pos().line_col();
    SourceLocation::new(file, sl as u32, sc as u32, el as u32, ec as u32)
}

// ─── Ternary ──────────────────────────────────────────────────────────────────

fn lower_ternary(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();
    if children.len() == 1 {
        return lower_expr(children.remove(0), file);
    }
    // condition ? then : else  →  3 children
    let else_e = lower_expr(children.pop().unwrap(), file);
    let then_e = lower_expr(children.pop().unwrap(), file);
    let cond_e = lower_expr(children.pop().unwrap(), file);
    Expression::Ternary {
        cond: Box::new(cond_e),
        then_expr: Box::new(then_e),
        else_expr: Box::new(else_e),
        loc: l,
    }
}

// ─── Binary chain folding ─────────────────────────────────────────────────────

/// Lower a left-associative binary chain: `a OP b OP c` → `BinaryOp(BinaryOp(a,b),c)`.
fn lower_binary_chain(pair: Pair<Rule>, file: &str, ops: &[&str]) -> Expression {
    let l = loc(&pair, file);
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();

    if children.len() == 1 {
        return lower_expr(children.remove(0), file);
    }

    let mut result = lower_expr(children.remove(0), file);
    let mut i = 0;
    while i < children.len() {
        let op_pair = &children[i];
        let (op, skip) = match op_pair.as_rule() {
            Rule::compare_op => (parse_compare_op(op_pair.as_str()), 1),
            Rule::add_op => (parse_add_op(op_pair.as_str()), 1),
            Rule::mul_op => (parse_mul_op(op_pair.as_str()), 1),
            Rule::or_op => (BinaryOperator::Or, 1),
            Rule::and_op => (BinaryOperator::And, 1),
            Rule::xor_op => (BinaryOperator::Xor, 1),
            Rule::eqv_op => (BinaryOperator::Eqv, 1),
            Rule::imp_op => (BinaryOperator::Imp, 1),
            Rule::null_coalesce_op => (BinaryOperator::Elvis, 1),
            _ if matches!(op_pair.as_str().trim(), "?:" | "??") => (BinaryOperator::Elvis, 1),
            _ => (infer_operator_from_ops(ops), 0),
        };
        let rhs = lower_expr(children[i + skip].clone(), file);
        result = Expression::BinaryOp {
            op,
            lhs: Box::new(result),
            rhs: Box::new(rhs),
            loc: l.clone(),
        };
        i += skip + 1;
    }
    result
}

fn parse_add_op(s: &str) -> BinaryOperator {
    match s.trim() {
        "-" => BinaryOperator::Sub,
        _ => BinaryOperator::Add,
    }
}

fn parse_mul_op(s: &str) -> BinaryOperator {
    match s.trim().to_uppercase().as_str() {
        "/" => BinaryOperator::Div,
        "\\" => BinaryOperator::IntDiv,
        "MOD" => BinaryOperator::Mod,
        _ => BinaryOperator::Mul,
    }
}

fn infer_operator_from_ops(ops: &[&str]) -> BinaryOperator {
    match ops.first().copied().unwrap_or("") {
        "OR" | "||" => BinaryOperator::Or,
        "AND" | "&&" => BinaryOperator::And,
        "XOR" => BinaryOperator::Xor,
        "EQV" => BinaryOperator::Eqv,
        "IMP" => BinaryOperator::Imp,
        "?:" | "??" => BinaryOperator::Elvis,
        "&" => BinaryOperator::Concat,
        "+" => BinaryOperator::Add,
        "-" => BinaryOperator::Sub,
        "*" => BinaryOperator::Mul,
        "/" => BinaryOperator::Div,
        "\\" => BinaryOperator::IntDiv,
        "MOD" => BinaryOperator::Mod,
        _ => BinaryOperator::Add,
    }
}

fn parse_compare_op(s: &str) -> BinaryOperator {
    let raw = s.trim();
    if raw == "===" {
        return BinaryOperator::Identical;
    }
    if raw == "!==" {
        return BinaryOperator::NotIdentical;
    }
    match raw.to_uppercase().as_str() {
        "EQ" | "IS" | "==" => BinaryOperator::Eq,
        "NEQ" | "!=" => BinaryOperator::Neq,
        "IS NOT" => BinaryOperator::IsNot,
        "LT" | "<" => BinaryOperator::Lt,
        "LTE" | "<=" => BinaryOperator::Lte,
        "GT" | ">" => BinaryOperator::Gt,
        "GTE" | ">=" => BinaryOperator::Gte,
        "CONTAINS" => BinaryOperator::Contains,
        "DOES NOT CONTAIN" => BinaryOperator::NotContains,
        _ => BinaryOperator::Eq,
    }
}

// ─── Compare ──────────────────────────────────────────────────────────────────

fn lower_compare(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();
    if children.len() == 1 {
        return lower_expr(children.remove(0), file);
    }

    // Pattern: expr compare_op expr compare_op expr …
    let mut result = lower_expr(children.remove(0), file);
    while children.len() >= 2 {
        let op_pair = children.remove(0);
        let rhs_pair = children.remove(0);
        let op = parse_compare_op(op_pair.as_str());
        let rhs = lower_expr(rhs_pair, file);
        result = Expression::BinaryOp {
            op,
            lhs: Box::new(result),
            rhs: Box::new(rhs),
            loc: l.clone(),
        };
    }
    result
}

// ─── NOT / unary ─────────────────────────────────────────────────────────────

fn lower_not(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();
    if children.len() >= 2 && children[0].as_rule() == Rule::not_op {
        let operand = lower_expr(children.remove(1), file);
        return Expression::UnaryOp {
            op: UnaryOperator::Not,
            expr: Box::new(operand),
            loc: l,
        };
    }
    lower_expr(children.remove(0), file)
}

fn lower_unary(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();
    if children.len() >= 2 && children[0].as_rule() == Rule::inc_dec_op {
        let op = if children[0].as_str().trim() == "--" {
            UnaryOperator::PreDecrement
        } else {
            UnaryOperator::PreIncrement
        };
        let operand = lower_expr(children.remove(1), file);
        return Expression::UnaryOp {
            op,
            expr: Box::new(operand),
            loc: l,
        };
    }
    if children.len() >= 2 && children[0].as_rule() == Rule::sign_op {
        let op = if children[0].as_str().trim() == "-" {
            UnaryOperator::Neg
        } else {
            UnaryOperator::Pos
        };
        let operand = lower_expr(children.remove(1), file);
        return Expression::UnaryOp {
            op,
            expr: Box::new(operand),
            loc: l,
        };
    }
    lower_expr(children.remove(0), file)
}

// ─── Power ───────────────────────────────────────────────────────────────────

fn lower_power(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();
    if children.len() == 1 {
        return lower_expr(children.remove(0), file);
    }
    let base = lower_expr(children.remove(0), file);
    let exp = lower_expr(children.remove(0), file);
    Expression::BinaryOp {
        op: BinaryOperator::Pow,
        lhs: Box::new(base),
        rhs: Box::new(exp),
        loc: l,
    }
}

// ─── Postfix chain (left-fold) ────────────────────────────────────────────────

fn lower_postfix(pair: Pair<Rule>, file: &str) -> Expression {
    let _l = loc(&pair, file);
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();
    let mut result = lower_expr(children.remove(0), file);

    for op in children {
        let op_loc = loc(&op, file);
        match op.as_rule() {
            Rule::postfix_op => {
                let inner = op.into_inner().next().unwrap();
                result = apply_postfix(result, inner, file, op_loc);
            }
            // When `postfix_op` is flattened by pest, the concrete op appears directly.
            Rule::subscript
            | Rule::field_access
            | Rule::method_call
            | Rule::call_args
            | Rule::safe_field_access
            | Rule::safe_method_call
            | Rule::postfix_inc_dec => {
                result = apply_postfix(result, op, file, op_loc);
            }
            _ => {}
        }
    }
    result
}

fn apply_postfix(base: Expression, op: Pair<Rule>, file: &str, l: SourceLocation) -> Expression {
    match op.as_rule() {
        Rule::field_access => {
            let field = op.into_inner().next().unwrap().as_str().to_string();
            Expression::FieldAccess {
                object: Box::new(base),
                field,
                loc: l,
            }
        }
        Rule::subscript => {
            let index = lower_expr(op.into_inner().next().unwrap(), file);
            Expression::Subscript {
                base: Box::new(base),
                index: Box::new(index),
                loc: l,
            }
        }
        Rule::method_call => {
            let mut inner = op.into_inner();
            let method = inner.next().unwrap().as_str().to_string();
            let args_pair = inner.next().unwrap();
            let args = lower_arg_list(args_pair, file);
            Expression::MethodCall {
                object: Box::new(base),
                method,
                args,
                loc: l,
            }
        }
        Rule::call_args => {
            let args_pair = op.into_inner().next().unwrap();
            let args = lower_arg_list(args_pair, file);
            Expression::Invoke {
                callee: Box::new(base),
                args,
                loc: l,
            }
        }
        Rule::postfix_inc_dec => {
            let op = if op.as_str().trim() == "--" {
                UnaryOperator::PostDecrement
            } else {
                UnaryOperator::PostIncrement
            };
            Expression::UnaryOp {
                op,
                expr: Box::new(base),
                loc: l,
            }
        }
        Rule::safe_field_access => {
            let field = op.into_inner().next().unwrap().as_str().to_string();
            // Lower to: is_null(base) ? null : base[field]
            Expression::Ternary {
                cond: Box::new(Expression::FunctionCall {
                    name: "IsNull".to_string(),
                    args: vec![Argument::Positional(base.clone())],
                    loc: l.clone(),
                }),
                then_expr: Box::new(Expression::NullLiteral { loc: l.clone() }),
                else_expr: Box::new(Expression::FieldAccess {
                    object: Box::new(base),
                    field,
                    loc: l.clone(),
                }),
                loc: l,
            }
        }
        Rule::safe_method_call => {
            let mut inner = op.into_inner();
            let method = inner.next().unwrap().as_str().to_string();
            let args_pair = inner.next().unwrap();
            let args = lower_arg_list(args_pair, file);
            Expression::Ternary {
                cond: Box::new(Expression::FunctionCall {
                    name: "IsNull".to_string(),
                    args: vec![Argument::Positional(base.clone())],
                    loc: l.clone(),
                }),
                then_expr: Box::new(Expression::NullLiteral { loc: l.clone() }),
                else_expr: Box::new(Expression::MethodCall {
                    object: Box::new(base),
                    method,
                    args,
                    loc: l.clone(),
                }),
                loc: l,
            }
        }
        _ => base,
    }
}

// ─── Primary ──────────────────────────────────────────────────────────────────

fn lower_primary(pair: Pair<Rule>, file: &str) -> Expression {
    let mut inner = pair.into_inner();
    let child = inner.next().unwrap();
    match child.as_rule() {
        Rule::literal => lower_literal(child, file),
        Rule::ordered_struct_empty => Expression::StructLiteral {
            entries: vec![],
            loc: loc(&child, file),
        },
        Rule::ordered_struct_literal | Rule::struct_literal => lower_struct_literal(child, file),
        Rule::array_literal => lower_array_literal(child, file),
        Rule::function_call => lower_function_call(child, file),
        Rule::anon_function => lower_anon_function(child, file),
        Rule::arrow_function => lower_arrow_function(child, file),
        Rule::inline_component_expression => {
            let mut diag = DiagnosticCollector::new();
            lower_inline_component(child, file, &mut diag)
        }
        Rule::new_expression => lower_new(child, file),
        Rule::variable => lower_variable(child, file),
        // Parenthesized expression — the inner Rule::expression
        Rule::expression => lower_expr(child, file),
        _ => lower_expr(child, file),
    }
}

fn lower_array_literal(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let elements = pair
        .into_inner()
        .filter(|p| p.as_rule() == Rule::expression)
        .map(|p| lower_expr(p, file))
        .collect();
    Expression::ArrayLiteral { elements, loc: l }
}

fn lower_struct_literal(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let entries = pair
        .into_inner()
        .filter(|p| p.as_rule() == Rule::struct_entry)
        .map(|entry| {
            let el = loc(&entry, file);
            let mut parts = entry.into_inner();
            let key_pair = parts.next().unwrap();
            let key = match key_pair.as_rule() {
                Rule::string_literal_dq => {
                    let raw = key_pair.as_str();
                    let val = raw[1..raw.len() - 1].replace("\"\"", "\"").replace("##", "#");
                    Expression::StringLiteral { value: val, loc: el }
                }
                Rule::string_literal_sq => {
                    let raw = key_pair.as_str();
                    let val = raw[1..raw.len() - 1].replace("''", "'").replace("##", "#");
                    Expression::StringLiteral { value: val, loc: el }
                }
                _ => Expression::StringLiteral {
                    value: key_pair.as_str().to_string(),
                    loc: el,
                },
            };
            let val = lower_expr(parts.next().unwrap(), file);
            (key, val)
        })
        .collect();
    Expression::StructLiteral { entries, loc: l }
}

// ─── Literals ─────────────────────────────────────────────────────────────────

fn lower_literal(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let inner = pair.into_inner().next().unwrap();
    match inner.as_rule() {
        Rule::integer_literal => {
            let v: f64 = inner.as_str().parse().unwrap_or(0.0);
            Expression::NumberLiteral { value: v, loc: l }
        }
        Rule::float_literal => {
            let v: f64 = inner.as_str().parse().unwrap_or(0.0);
            Expression::NumberLiteral { value: v, loc: l }
        }
        Rule::boolean_literal => {
            let s = inner.as_str().to_lowercase();
            let v = s == "true" || s == "yes";
            Expression::BoolLiteral { value: v, loc: l }
        }
        Rule::null_literal => Expression::NullLiteral { loc: l },
        Rule::string_literal_dq => {
            let raw = inner.as_str();
            let outer_start = inner.as_span().start();
            if let Some(child) = inner.into_inner().next() {
                lower_interpolated_attr(child, raw, outer_start, '"', file, l)
            } else {
                let content = &raw[1..raw.len() - 1];
                let value = content.replace("\"\"", "\"").replace("##", "#");
                Expression::StringLiteral { value, loc: l }
            }
        }
        Rule::string_literal_sq => {
            let raw = inner.as_str();
            let outer_start = inner.as_span().start();
            if let Some(child) = inner.into_inner().next() {
                lower_interpolated_attr(child, raw, outer_start, '\'', file, l)
            } else {
                let content = &raw[1..raw.len() - 1];
                let value = content.replace("''", "'").replace("##", "#");
                Expression::StringLiteral { value, loc: l }
            }
        }
        Rule::odbc_date_literal => lower_odbc_date_literal(inner, file),
        _ => Expression::NullLiteral { loc: l },
    }
}

// ─── Variable ─────────────────────────────────────────────────────────────────

fn is_cf_scope(s: &str) -> bool {
    matches!(
        s.to_lowercase().as_str(),
        "variables"
            | "local"
            | "arguments"
            | "url"
            | "form"
            | "session"
            | "application"
            | "request"
            | "cookie"
            | "server"
            | "cgi"
            | "client"
            | "this"
            | "static"
            | "attributes"
            | "caller"
            | "thistag"
    )
}

pub fn lower_variable(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let raw = pair.as_str();
    let parts: Vec<&str> = raw.split('.').collect();
    if parts.len() == 1 {
        return Expression::Variable {
            scope: None,
            name: parts[0].to_string(),
            path: Vec::new(),
            loc: l,
        };
    }

    if is_cf_scope(parts[0]) {
        let scope = parts[0].to_string();
        let name = parts[1].to_string();
        let path = parts[2..]
            .iter()
            .filter(|s| !s.is_empty())
            .map(|f| PathSegment::Field(f.to_string()))
            .collect();
        Expression::Variable {
            scope: Some(scope),
            name,
            path,
            loc: l,
        }
    } else {
        // Struct/object field access: e.g. user.name -> $user['name']
        let name = parts[0].to_string();
        let path = parts[1..]
            .iter()
            .filter(|s| !s.is_empty())
            .map(|f| PathSegment::Field(f.to_string()))
            .collect();
        Expression::Variable {
            scope: None,
            name,
            path,
            loc: l,
        }
    }
}

// ─── Function call ────────────────────────────────────────────────────────────

fn lower_function_call(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let mut inner = pair.into_inner();
    let name = inner.next().unwrap().as_str().to_string();
    let args_pair = inner.next().unwrap();
    let args = lower_arg_list(args_pair, file);
    Expression::FunctionCall { name, args, loc: l }
}

// ─── New expression ───────────────────────────────────────────────────────────

fn lower_new(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let inner: Vec<Pair<Rule>> = pair.into_inner().collect();
    let class_name = inner
        .iter()
        .find(|p| {
            matches!(
                p.as_rule(),
                Rule::new_component_path | Rule::scoped_name | Rule::identifier
            )
        })
        .map(|p| p.as_str().to_string())
        .unwrap_or_default();
    let args = inner
        .into_iter()
        .find(|p| p.as_rule() == Rule::arg_list)
        .map(|p| lower_arg_list(p, file))
        .unwrap_or_default();
    Expression::New { class_name, args, loc: l }
}

/// Lucee: `new component [extends="…"] { function … }`
fn lower_inline_component(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Expression {
    let l = loc(&pair, file);
    let parts = crate::parser::script_parser::lower_component_parts(pair, file, diag);
    Expression::InlineComponent {
        extends: parts.extends,
        implements: parts.implements,
        properties: parts.properties,
        init_body: parts.init_body,
        functions: parts.functions,
        accessors: parts.accessors,
        hint: parts.hint,
        display_name: parts.display_name,
        output: parts.output,
        extra: parts.extra,
        static_body: parts.static_body,
        loc: l,
    }
}

// ─── Argument list ────────────────────────────────────────────────────────────

pub fn lower_arg_list(pair: Pair<Rule>, file: &str) -> Vec<Argument> {
    pair.into_inner()
        .filter(|p| p.as_rule() == Rule::argument)
        .map(|a| lower_argument(a, file))
        .collect()
}

fn lower_argument(pair: Pair<Rule>, file: &str) -> Argument {
    let inner = pair.into_inner().next().unwrap();
    match inner.as_rule() {
        Rule::named_arg => {
            let mut parts = inner.into_inner();
            let name = parts.next().unwrap().as_str().to_string();
            let value = lower_expr(parts.next().unwrap(), file);
            Argument::Named { name, value }
        }
        _ => Argument::Positional(lower_expr(inner, file)),
    }
}

// ─── Attribute helpers ────────────────────────────────────────────────────────

/// Extract the string value of an attribute from an attribute_list pair.
/// Returns `None` if the attribute is absent.
pub fn get_attr(attrs: &[(String, Option<Expression>)], name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    attrs.iter().find(|(k, _)| k.to_lowercase() == lower).and_then(|(_, v)| {
        v.as_ref().and_then(|e| match e {
            Expression::StringLiteral { value, .. } => Some(value.clone()),
            Expression::BoolLiteral { value, .. } => Some(value.to_string()),
            Expression::NumberLiteral { value, .. } => {
                if value.fract() == 0.0 {
                    Some((*value as i64).to_string())
                } else {
                    Some(value.to_string())
                }
            }
            _ => None,
        })
    })
}

/// Collect attribute string values whose names are not in `known` (lowercased).
/// Used for WireBox / REST extras → ctor DI, config/di.php, config/routes.php.
pub fn collect_extra_attrs(
    attrs: &[(String, Option<Expression>)],
    known: &[&str],
) -> std::collections::BTreeMap<String, String> {
    let known: std::collections::HashSet<String> =
        known.iter().map(|k| k.to_lowercase()).collect();
    let mut out = std::collections::BTreeMap::new();
    for (k, _) in attrs {
        let lk = k.to_lowercase();
        if known.contains(&lk) {
            continue;
        }
        if let Some(v) = get_attr(attrs, k) {
            out.insert(lk, v);
        }
    }
    out
}

/// Extract the expression value of an attribute (preserves non-literal expressions).
pub fn get_attr_expr(attrs: &[(String, Option<Expression>)], name: &str) -> Option<Expression> {
    let lower = name.to_lowercase();
    attrs.iter().find(|(k, _)| k.to_lowercase() == lower)?.1.clone()
}

/// Parse an `attribute_list` Pest pair into a vec of `(name, Option<Expression>)`.
pub fn lower_attribute_list(pair: Pair<Rule>, file: &str) -> Vec<(String, Option<Expression>)> {
    let mut out = Vec::new();
    for child in pair.into_inner() {
        match child.as_rule() {
            Rule::attribute => out.push(lower_attribute(child, file)),
            // `prop_name_attr` = name=… (required first attr of script property form).
            Rule::prop_name_attr => {
                let val = child
                    .into_inner()
                    .find(|p| p.as_rule() == Rule::attr_value)
                    .map(|v| lower_attr_value(v, file));
                out.push(("name".to_string(), val));
            }
            _ => {}
        }
    }
    out
}

fn lower_attribute(pair: Pair<Rule>, file: &str) -> (String, Option<Expression>) {
    let mut inner = pair.into_inner();
    let name = inner.next().unwrap().as_str().to_string();
    let value = inner.next().map(|v| lower_attr_value(v, file));
    (name, value)
}

fn lower_attr_value(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let raw = pair.as_str();
    let outer_start = pair.as_span().start();

    let inner = pair.into_inner().next();
    match inner {
        None => {
            // Plain quoted string with no children — the whole thing is a string
            let content = strip_attr_quotes(raw);
            Expression::StringLiteral { value: content.replace("##", "#"), loc: l }
        }
        Some(child) => match child.as_rule() {
            Rule::expression => lower_expr(child, file),
            Rule::attr_interp_dq => {
                lower_interpolated_attr(child, raw, outer_start, '"', file, l)
            }
            Rule::attr_interp_sq => {
                lower_interpolated_attr(child, raw, outer_start, '\'', file, l)
            }
            Rule::attr_value_bare => {
                let raw = child.as_str();
                if let Ok(n) = raw.parse::<f64>() {
                    Expression::NumberLiteral { value: n, loc: l }
                } else if raw.eq_ignore_ascii_case("true") || raw.eq_ignore_ascii_case("yes") {
                    Expression::BoolLiteral { value: true, loc: l }
                } else if raw.eq_ignore_ascii_case("false") || raw.eq_ignore_ascii_case("no") {
                    Expression::BoolLiteral { value: false, loc: l }
                } else if raw.eq_ignore_ascii_case("null") {
                    Expression::NullLiteral { loc: l }
                } else {
                    Expression::StringLiteral { value: raw.to_string(), loc: l }
                }
            }
            _ => lower_expr(child, file),
        },
    }
}

fn unescape_attr_lit(s: &str, quote_char: char) -> String {
    let s = s.replace("##", "#");
    if quote_char == '"' {
        s.replace("\"\"", "\"")
    } else {
        s.replace("''", "'")
    }
}

fn lower_interpolated_attr(
    pair: Pair<Rule>,
    raw_outer: &str,
    outer_start: usize,
    quote_char: char,
    file: &str,
    l: SourceLocation,
) -> Expression {
    let inner_str = if raw_outer.len() >= 2 {
        &raw_outer[1..raw_outer.len() - 1]
    } else {
        ""
    };
    let content_base = outer_start + 1;
    let mut cursor = 0usize;
    let mut parts: Vec<InterpolatedPart> = Vec::new();

    for p in pair.into_inner() {
        if p.as_rule() == Rule::interpolation {
            let rel_start = p.as_span().start().saturating_sub(content_base);
            let rel_end = p.as_span().end().saturating_sub(content_base);
            if rel_start > cursor && rel_start <= inner_str.len() {
                let lit = unescape_attr_lit(&inner_str[cursor..rel_start], quote_char);
                if !lit.is_empty() {
                    parts.push(InterpolatedPart::Literal(lit));
                }
            }
            let expr_pair = p.into_inner().next().unwrap();
            parts.push(InterpolatedPart::Expr(Box::new(lower_expr(expr_pair, file))));
            cursor = rel_end.min(inner_str.len());
        }
    }

    if cursor < inner_str.len() {
        let lit = unescape_attr_lit(&inner_str[cursor..], quote_char);
        if !lit.is_empty() {
            parts.push(InterpolatedPart::Literal(lit));
        }
    }

    if parts.is_empty() {
        return Expression::StringLiteral { value: String::new(), loc: l };
    }
    if parts.len() == 1 {
        return match parts.into_iter().next().unwrap() {
            InterpolatedPart::Expr(e) => *e,
            InterpolatedPart::Literal(s) => Expression::StringLiteral { value: s, loc: l },
        };
    }
    Expression::Interpolated { parts, loc: l }
}

fn strip_attr_quotes(s: &str) -> String {
    let s = s.trim();
    if (s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')) {
        s[1..s.len() - 1].to_string()
    } else {
        s.to_string()
    }
}

/// Lower an `interpolated_text` rule (the body of `<cfoutput>`) to a list of TemplateNodes,
/// preserving whitespace gaps using `body_raw` and `body_base` from `<cfoutput>`.
pub fn lower_interpolated_text_with_span(
    pair: Pair<Rule>,
    body_raw: &str,
    body_base: usize,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Vec<TemplateNode> {
    let l_default = loc(&pair, file);
    let mut cursor = 0usize;
    let mut nodes: Vec<TemplateNode> = Vec::new();

    for part in pair.into_inner() {
        if part.as_rule() != Rule::interpolated_part {
            continue;
        }
        let l = loc(&part, file);
        let inner = part.into_inner().next().unwrap();
        match inner.as_rule() {
            Rule::interpolation | Rule::cf_tag => {
                let rel_start = inner.as_span().start().saturating_sub(body_base);
                let rel_end = inner.as_span().end().saturating_sub(body_base);
                if rel_start > cursor && rel_start <= body_raw.len() {
                    let text = body_raw[cursor..rel_start].replace("##", "#");
                    if !text.is_empty() {
                        nodes.push(TemplateNode::HtmlLiteral { text, loc: l.clone() });
                    }
                }
                if inner.as_rule() == Rule::interpolation {
                    let expr_pair = inner.into_inner().next().unwrap();
                    let expr = lower_expr(expr_pair, file);
                    nodes.push(TemplateNode::CfTag {
                        stmt: Box::new(Statement::Expr { expr, loc: l.clone() }),
                        loc: l,
                    });
                } else {
                    let stmt = crate::parser::tag_parser::lower_tag(inner, file, diag);
                    nodes.push(TemplateNode::CfTag {
                        stmt: Box::new(stmt),
                        loc: l,
                    });
                }
                cursor = rel_end.min(body_raw.len());
            }
            _ => {}
        }
    }

    if cursor < body_raw.len() {
        let text = body_raw[cursor..].replace("##", "#");
        if !text.is_empty() {
            nodes.push(TemplateNode::HtmlLiteral { text, loc: l_default });
        }
    }

    nodes
}

/// Lower an `interpolated_text` rule directly.
pub fn lower_interpolated_text(
    pair: Pair<Rule>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Vec<TemplateNode> {
    let raw = pair.as_str().to_string();
    let base = pair.as_span().start();
    lower_interpolated_text_with_span(pair, &raw, base, file, diag)
}

/// `function(a, b) { ... }` expression form.
fn lower_anon_function(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let children: Vec<_> = pair.into_inner().collect();
    let mut args = Vec::new();
    let mut body = Vec::new();
    let mut diag = DiagnosticCollector::new();
    for child in children {
        match child.as_rule() {
            Rule::fn_param_list => {
                args = crate::parser::script_parser::lower_fn_param_list(child, file);
            }
            Rule::script_block => {
                body = crate::parser::script_parser::lower_script_block(child, file, &mut diag);
            }
            _ => {}
        }
    }
    Expression::Closure { args, body, loc: l }
}

/// Arrow form: `x => x+1`, `(a,b) => { return a+b; }`, `(a) => a`.
fn lower_arrow_function(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let children: Vec<_> = pair.into_inner().collect();
    let mut args = Vec::new();
    let mut body = Vec::new();
    let mut diag = DiagnosticCollector::new();

    for child in children {
        match child.as_rule() {
            Rule::arrow_params => {
                args = lower_arrow_params(child, file);
            }
            Rule::script_block => {
                body = crate::parser::script_parser::lower_script_block(child, file, &mut diag);
            }
            // Expression body — wrap as `return <expr>;`
            Rule::expression
            | Rule::expr_ternary
            | Rule::expr_elvis
            | Rule::expr_imp
            | Rule::expr_eqv
            | Rule::expr_xor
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
            | Rule::expr_primary => {
                let expr = lower_expr(child, file);
                body = vec![Statement::Return {
                    value: Some(expr),
                    loc: l.clone(),
                }];
            }
            _ => {}
        }
    }

    Expression::Closure { args, body, loc: l }
}

fn lower_arrow_params(pair: Pair<Rule>, file: &str) -> Vec<ArgumentDecl> {
    let children: Vec<_> = pair.into_inner().collect();
    if children.is_empty() {
        return Vec::new();
    }
    // `(` fn_param_list `)`  or bare identifier
    for child in &children {
        match child.as_rule() {
            Rule::fn_param_list => {
                return crate::parser::script_parser::lower_fn_param_list(child.clone(), file);
            }
            Rule::identifier => {
                return vec![ArgumentDecl {
                    name: child.as_str().to_string(),
                    type_hint: None,
                    required: false,
                    default: None,
                    hint: None,
                    extra: Default::default(),
                }];
            }
            _ => {}
        }
    }
    Vec::new()
}

/// `{d 'yyyy-mm-dd'}`, `{t 'hh:mm:ss'}`, `{ts 'yyyy-mm-dd hh:mm:ss'}`.
fn lower_odbc_date_literal(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let raw = pair.as_str().trim();
    let inner = raw
        .trim_start_matches('{')
        .trim_end_matches('}')
        .trim();
    let (kind, rest) = if inner.len() >= 2 && inner[..2].eq_ignore_ascii_case("ts") {
        ("ts", inner[2..].trim())
    } else if !inner.is_empty() {
        (&inner[..1], inner[1..].trim())
    } else {
        ("d", "")
    };
    let value = rest
        .trim()
        .trim_matches('\'')
        .replace("''", "'");
    let fname = match kind.to_ascii_lowercase().as_str() {
        "t" => "CreateODBCTime",
        "ts" => "CreateODBCDateTime",
        _ => "CreateODBCDate",
    };
    Expression::FunctionCall {
        name: fname.to_string(),
        args: vec![Argument::Positional(Expression::StringLiteral {
            value,
            loc: l.clone(),
        })],
        loc: l,
    }
}
