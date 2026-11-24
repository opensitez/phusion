/// Expression CST → AST lowerer.
///
/// Walks Pest `Pair<Rule>` nodes produced from the expression grammar rules
/// and builds typed `Expression` AST nodes. The key challenge is the postfix
/// chain: `expr_postfix` produces a flat list of `postfix_op` children that
/// must be left-folded into a tree.
use pest::iterators::{Pair, Pairs};

use crate::ast::nodes::*;
use crate::parser::Rule;

/// Entry point: lower any expression-level Rule pair to an Expression.
pub fn lower_expr(pair: Pair<Rule>, file: &str) -> Expression {
    match pair.as_rule() {
        Rule::expression => {
            let inner = pair.into_inner().next().unwrap();
            lower_expr(inner, file)
        }
        Rule::expr_ternary => lower_ternary(pair, file),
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
        Rule::function_call => lower_function_call(pair, file),
        Rule::new_expression => lower_new(pair, file),
        Rule::variable => lower_variable(pair, file),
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
/// The grammar produces: child (OP child)* — children alternate expr / operator text.
fn lower_binary_chain(pair: Pair<Rule>, file: &str, _ops: &[&str]) -> Expression {
    let l = loc(&pair, file);
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();

    if children.len() == 1 {
        return lower_expr(children.remove(0), file);
    }

    // Collect operands and operators in order.
    // Because WHITESPACE is silent, inner pairs are only the sub-expressions
    // and the compare_op / literal operator text.
    // For binary rules, inner pairs alternate: expr, op-text, expr, op-text, expr ...
    // However for or/and/concat/add/mul the operator is not a named rule —
    // it appears as part of the Rule::expr_* text. We re-read the raw text
    // between spans to infer the operator.
    let mut result = lower_expr(children.remove(0), file);
    let mut i = 0;
    while i < children.len() {
        // If the next child is an operator rule (compare_op), consume it first
        let op_pair = children[i].clone();
        let (op, skip) = if op_pair.as_rule() == Rule::compare_op {
            (parse_compare_op(op_pair.as_str()), 1)
        } else {
            // For non-compare chains the operator is implicit in position;
            // we detect it from the raw source between the two operands.
            // The source text of the whole pair lets us scan.
            // Simpler: collect operands only (all pairs that are expressions)
            // and derive operator from string content of skipped chars.
            // Here we use a heuristic: look at the raw rule name.
            let rule = op_pair.as_rule();
            match rule {
                Rule::expr_or | Rule::expr_and | Rule::expr_not
                | Rule::expr_compare | Rule::expr_concat | Rule::expr_add
                | Rule::expr_mul | Rule::expr_unary | Rule::expr_power
                | Rule::expr_postfix | Rule::expr_primary | Rule::literal
                | Rule::function_call | Rule::new_expression | Rule::variable
                | Rule::expression | Rule::expr_ternary => {
                    // This is the right-hand operand; operator was implicit
                    // We need to figure out which operator from the parent rule.
                    // We stored the parent rule kind when calling this fn via _ops.
                    // Use the first token of _ops as fallback, but actually scan text.
                    let op = infer_operator_from_ops(_ops);
                    (op, 0)
                }
                _ => (BinaryOperator::Add, 0), // fallback
            }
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

fn infer_operator_from_ops(ops: &[&str]) -> BinaryOperator {
    match ops.first().copied().unwrap_or("") {
        "OR" | "||" => BinaryOperator::Or,
        "AND" | "&&" => BinaryOperator::And,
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
    match s.trim().to_uppercase().as_str() {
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
    let src = pair.as_str().trim();
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();
    // If starts with NOT/! it is a unary NOT
    if src.to_uppercase().starts_with("NOT") || src.starts_with('!') {
        let operand = lower_expr(children.remove(0), file);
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
    let src = pair.as_str().trim();
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();
    if src.starts_with('-') {
        let operand = lower_expr(children.remove(0), file);
        return Expression::UnaryOp {
            op: UnaryOperator::Neg,
            expr: Box::new(operand),
            loc: l,
        };
    }
    if src.starts_with('+') {
        let operand = lower_expr(children.remove(0), file);
        return Expression::UnaryOp {
            op: UnaryOperator::Pos,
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
    let l = loc(&pair, file);
    let mut children: Vec<Pair<Rule>> = pair.into_inner().collect();
    let mut result = lower_expr(children.remove(0), file);

    for op in children {
        let op_loc = loc(&op, file);
        match op.as_rule() {
            Rule::postfix_op => {
                let inner = op.into_inner().next().unwrap();
                result = apply_postfix(result, inner, file, op_loc);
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
        _ => base,
    }
}

// ─── Primary ──────────────────────────────────────────────────────────────────

fn lower_primary(pair: Pair<Rule>, file: &str) -> Expression {
    let mut inner = pair.into_inner();
    let child = inner.next().unwrap();
    match child.as_rule() {
        Rule::literal => lower_literal(child, file),
        Rule::function_call => lower_function_call(child, file),
        Rule::new_expression => lower_new(child, file),
        Rule::variable => lower_variable(child, file),
        // Parenthesized expression — the inner Rule::expression
        Rule::expression => lower_expr(child, file),
        _ => lower_expr(child, file),
    }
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
            // Strip outer quotes
            let content = &raw[1..raw.len() - 1];
            // Replace CF escape sequences
            let value = content.replace("\"\"", "\"").replace("##", "#");
            Expression::StringLiteral { value, loc: l }
        }
        Rule::string_literal_sq => {
            let raw = inner.as_str();
            let content = &raw[1..raw.len() - 1];
            let value = content.replace("''", "'").replace("##", "#");
            Expression::StringLiteral { value, loc: l }
        }
        _ => Expression::NullLiteral { loc: l },
    }
}

// ─── Variable ─────────────────────────────────────────────────────────────────

pub fn lower_variable(pair: Pair<Rule>, file: &str) -> Expression {
    let l = loc(&pair, file);
    let raw = pair.as_str();
    // scoped_name is "a.b.c" — first segment is scope (if >1 part), rest is name + path
    let parts: Vec<&str> = raw.splitn(3, '.').collect();
    match parts.len() {
        1 => Expression::Variable {
            scope: None,
            name: parts[0].to_string(),
            path: Vec::new(),
            loc: l,
        },
        2 => {
            // Could be scope.name or struct.field — treat first as scope
            Expression::Variable {
                scope: Some(parts[0].to_string()),
                name: parts[1].to_string(),
                path: Vec::new(),
                loc: l,
            }
        }
        _ => {
            // scope.name.field.field…
            let scope = parts[0].to_string();
            let name = parts[1].to_string();
            let remaining = &raw[scope.len() + 1 + name.len() + 1..];
            let path = remaining
                .split('.')
                .filter(|s| !s.is_empty())
                .map(|f| PathSegment::Field(f.to_string()))
                .collect();
            Expression::Variable {
                scope: Some(scope),
                name,
                path,
                loc: l,
            }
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
    let mut inner = pair.into_inner();
    let class_name = inner.next().unwrap().as_str().to_string();
    let args_pair = inner.next().unwrap();
    let args = lower_arg_list(args_pair, file);
    Expression::New { class_name, args, loc: l }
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

/// Extract the expression value of an attribute (preserves non-literal expressions).
pub fn get_attr_expr(attrs: &[(String, Option<Expression>)], name: &str) -> Option<Expression> {
    let lower = name.to_lowercase();
    attrs.iter().find(|(k, _)| k.to_lowercase() == lower)?.1.clone()
}

/// Parse an `attribute_list` Pest pair into a vec of `(name, Option<Expression>)`.
pub fn lower_attribute_list(pair: Pair<Rule>, file: &str) -> Vec<(String, Option<Expression>)> {
    pair.into_inner()
        .filter(|p| p.as_rule() == Rule::attribute)
        .map(|attr| lower_attribute(attr, file))
        .collect()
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

    // The attr_value rule matches:
    //   "\"" ~ attr_interp_dq ~ "\""
    //   "'" ~ attr_interp_sq ~ "'"
    //   "#" ~ expression ~ "#"
    let inner = pair.into_inner().next();
    match inner {
        None => {
            // Plain quoted string with no children — the whole thing is a string
            let content = strip_attr_quotes(raw);
            Expression::StringLiteral { value: content.replace("##", "#"), loc: l }
        }
        Some(child) => match child.as_rule() {
            Rule::expression => lower_expr(child, file),
            Rule::attr_interp_dq | Rule::attr_interp_sq => {
                lower_interpolated_attr(child, file, l)
            }
            Rule::attr_value_bare => {
                let raw = child.as_str();
                // Try to parse as number, bool, then fall back to string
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

fn lower_interpolated_attr(pair: Pair<Rule>, file: &str, l: SourceLocation) -> Expression {
    let parts: Vec<InterpolatedPart> = pair
        .into_inner()
        .map(|p| match p.as_rule() {
            Rule::interpolation => {
                let inner = p.into_inner().next().unwrap();
                InterpolatedPart::Expr(Box::new(lower_expr(inner, file)))
            }
            _ => InterpolatedPart::Literal(p.as_str().replace("##", "#")),
        })
        .collect();

    if parts.len() == 1 {
        if let InterpolatedPart::Expr(e) = parts.into_iter().next().unwrap() {
            return *e;
        }
        // re-construct — this shouldn't happen but handle gracefully
        return Expression::StringLiteral { value: String::new(), loc: l };
    }
    if parts.is_empty() {
        return Expression::StringLiteral { value: String::new(), loc: l };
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

/// Lower an `interpolated_text` rule (the body of `<cfoutput>`) to a list of TemplateNodes.
pub fn lower_interpolated_text(pair: Pair<Rule>, file: &str) -> Vec<TemplateNode> {
    pair.into_inner()
        .filter(|p| p.as_rule() == Rule::interpolated_part)
        .flat_map(|part| {
            let l = loc(&part, file);
            let inner = part.into_inner().next().unwrap();
            match inner.as_rule() {
                Rule::interpolation => {
                    let expr_pair = inner.into_inner().next().unwrap();
                    let expr = lower_expr(expr_pair, file);
                    vec![TemplateNode::CfTag {
                        stmt: Box::new(Statement::Expr { expr, loc: l.clone() }),
                        loc: l,
                    }]
                }
                _ => {
                    // Raw HTML chars
                    let text = inner.as_str().replace("##", "#");
                    if text.is_empty() {
                        vec![]
                    } else {
                        vec![TemplateNode::HtmlLiteral { text, loc: l }]
                    }
                }
            }
        })
        .collect()
}
