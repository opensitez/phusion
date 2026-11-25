use crate::ast::nodes::*;
use crate::codegen::emit_ctx;
use crate::codegen::fn_map;
use crate::codegen::scope_map;
use crate::diagnostics::{codes, DiagnosticCollector};

/// CF 1-based numeric list index folded to a PHP 0-based key at transpile time.
/// Only whole numbers ≥ 1; dynamic indexes still go through `\Cf\Access`.
pub fn fold_cf_list_index(index: &Expression) -> Option<i64> {
    match index {
        Expression::NumberLiteral { value, .. } => {
            if value.is_finite() && value.fract() == 0.0 && *value >= 1.0 {
                Some(*value as i64 - 1)
            } else {
                None
            }
        }
        Expression::StringLiteral { value, .. } => {
            let t = value.trim();
            if t.is_empty() {
                return None;
            }
            if let Ok(n) = t.parse::<i64>() {
                if n >= 1 {
                    return Some(n - 1);
                }
            }
            None
        }
        _ => None,
    }
}

/// Read: CF `arr[1]` → `\Cf\Access::phpGet($arr, 0)` (0-based fold + bounds throw);
/// `arr[i]` → `\Cf\Access::get($arr, $i)` (CF 1-based at runtime).
pub fn emit_index_get(
    container_php: &str,
    index: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    if let Some(php_i) = fold_cf_list_index(index) {
        // Keep fold proof (PHP 0-based key) but throw on OOR like CF — raw `$a[n]` only warns.
        format!("\\Cf\\Access::phpGet({}, {})", container_php, php_i)
    } else {
        let i = emit_expr(index, file, diag);
        format!("\\Cf\\Access::get({}, {})", container_php, i)
    }
}

/// PHP key inside `[...]`: folded literal `0`, or `\Cf\Access::key($c, $i)` for dynamics.
pub fn emit_index_key_expr(
    container_php: &str,
    index: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    if let Some(php_i) = fold_cf_list_index(index) {
        php_i.to_string()
    } else {
        let i = emit_expr(index, file, diag);
        format!("\\Cf\\Access::key({}, {})", container_php, i)
    }
}

/// L-value / write slot: `$arr[0]` or `$arr[\Cf\Access::key($arr, $i)]`.
pub fn emit_index_lvalue(
    container_php: &str,
    index: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    let key = emit_index_key_expr(container_php, index, file, diag);
    format!("{}[{}]", container_php, key)
}

/// Convert an `Expression` AST node to a PHP expression string.
pub fn emit_expr(expr: &Expression, file: &str, diag: &mut DiagnosticCollector) -> String {
    match expr {
        Expression::StringLiteral { value, .. } => {
            // Escape for PHP double-quoted string
            let escaped = value
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('$', "\\$");
            format!("\"{}\"", escaped)
        }
        Expression::NumberLiteral { value, .. } => {
            if value.fract() == 0.0 && value.abs() < 1e15 {
                format!("{}", *value as i64)
            } else {
                format!("{}", value)
            }
        }
        Expression::BoolLiteral { value, .. } => {
            if *value { "true".to_string() } else { "false".to_string() }
        }
        Expression::NullLiteral { .. } => "null".to_string(),

        Expression::Variable { scope, name, path, loc } => {
            if scope.is_none() && name.eq_ignore_ascii_case("cfcatch") {
                let mut php = "$cfcatch".to_string();
                if path.is_empty() {
                    return php;
                }
                for seg in path {
                    match seg {
                        PathSegment::Field(f) => {
                            php.push_str(&format!("['{}']", f.to_lowercase()));
                        }
                        PathSegment::Index(i) => {
                            let idx = emit_expr(i, file, diag);
                            php.push_str(&format!("[{}]", idx));
                        }
                    }
                }
                return php;
            }
            // `variables[...]` / `variables.foo` via path on bare name
            if scope.is_none() && name.eq_ignore_ascii_case("variables") {
                let mut php = if emit_ctx::in_class() {
                    "$this->variables".to_string()
                } else {
                    "$GLOBALS['variables']".to_string()
                };
                for seg in path {
                    match seg {
                        PathSegment::Field(f) => {
                            php.push_str(&format!("['{}']", f.to_lowercase()));
                        }
                        PathSegment::Index(i) => {
                            php = emit_index_lvalue(&php, i, file, diag);
                        }
                    }
                }
                return php;
            }
            if scope.is_none() && name.eq_ignore_ascii_case("arguments") {
                let mut php = "$arguments".to_string();
                for seg in path {
                    match seg {
                        PathSegment::Field(f) => {
                            php.push_str(&format!("['{}']", f.to_lowercase()));
                        }
                        PathSegment::Index(i) => {
                            php = emit_index_lvalue(&php, i, file, diag);
                        }
                    }
                }
                if path.is_empty() {
                    return "$arguments".to_string();
                }
                return php;
            }
            if scope.is_none() && name.eq_ignore_ascii_case("cfcatch") {
                // handled above for known fields; fall through for other paths
            }
            let scope_str = scope.as_deref().unwrap_or("");
            let mut php = scope_map::map_scope(scope_str, name, file, loc.start_line, loc.start_col, diag);
            for seg in path {
                match seg {
                    // `.field` may be struct key or CFC public property; preserve spelling for CS structs.
                    PathSegment::Field(f) => {
                        php = format!(
                            "\\Cf\\Access::property({}, '{}')",
                            php,
                            f.replace('\\', "\\\\").replace('\'', "\\'")
                        );
                    }
                    PathSegment::Index(i) => {
                        php = emit_index_get(&php, i, file, diag);
                    }
                }
            }
            php
        }

        Expression::BinaryOp { op, lhs, rhs, .. } => {
            let l = emit_expr(lhs, file, diag);
            let r = emit_expr(rhs, file, diag);
            match op {
                BinaryOperator::Add => format!("({} + {})", l, r),
                BinaryOperator::Sub => format!("({} - {})", l, r),
                BinaryOperator::Mul => format!("({} * {})", l, r),
                BinaryOperator::Div => format!(
                    "(function($a,$b){{ if ((float)$b == 0.0) throw new \\Cf\\ExpressionException('Division by zero'); return $a / $b; }})({}, {})",
                    l, r
                ),
                BinaryOperator::IntDiv => format!("intdiv({}, {})", l, r),
                BinaryOperator::Mod => format!("({} % {})", l, r),
                BinaryOperator::Pow => format!("({} ** {})", l, r),
                BinaryOperator::Concat => format!("(\\Cf\\Value::string({}) . \\Cf\\Value::string({}))", l, r),
                BinaryOperator::Eq | BinaryOperator::Is => format!("\\Cf\\Value::equals({}, {})", l, r),
                BinaryOperator::Neq | BinaryOperator::IsNot => format!("\\Cf\\Value::notEquals({}, {})", l, r),
                BinaryOperator::Lt => format!("({} < {})", l, r),
                BinaryOperator::Lte => format!("({} <= {})", l, r),
                BinaryOperator::Gt => format!("({} > {})", l, r),
                BinaryOperator::Gte => format!("({} >= {})", l, r),
                BinaryOperator::And => format!("({} && {})", l, r),
                BinaryOperator::Or => format!("({} || {})", l, r),
                BinaryOperator::Xor => format!("({} xor {})", l, r),
                BinaryOperator::Eqv => format!("((!{}) === (!{}))", l, r),
                BinaryOperator::Imp => format!("((!{}) || ({}))", l, r),
                BinaryOperator::Elvis => format!("({} ?? {})", l, r),
                BinaryOperator::Identical => format!("({} === {})", l, r),
                BinaryOperator::NotIdentical => format!("({} !== {})", l, r),
                BinaryOperator::Contains => format!("str_contains(\\Cf\\Value::string({}), \\Cf\\Value::string({}))", l, r),
                BinaryOperator::NotContains => {
                    format!("!str_contains(\\Cf\\Value::string({}), \\Cf\\Value::string({}))", l, r)
                }
            }
        }

        Expression::UnaryOp { op, expr, .. } => match op {
            UnaryOperator::Neg => format!("(-{})", emit_expr(expr, file, diag)),
            UnaryOperator::Pos => format!("(+{})", emit_expr(expr, file, diag)),
            UnaryOperator::Not => format!("(!\\Cf\\Value::asBool({}))", emit_expr(expr, file, diag)),
            UnaryOperator::PreIncrement => {
                format!("(++{})", emit_lvalue(expr.as_ref(), file, diag))
            }
            UnaryOperator::PreDecrement => {
                format!("(--{})", emit_lvalue(expr.as_ref(), file, diag))
            }
            UnaryOperator::PostIncrement => {
                format!("({}++)", emit_lvalue(expr.as_ref(), file, diag))
            }
            UnaryOperator::PostDecrement => {
                format!("({}--)", emit_lvalue(expr.as_ref(), file, diag))
            }
        },

        Expression::FunctionCall { name, args, loc } => {
            // CF argumentCollection → PHP 8 named unpacking (...$struct).
            let only_collection = args.len() == 1
                && matches!(
                    &args[0],
                    Argument::Named { name: n, .. }
                        if n.eq_ignore_ascii_case("argumentcollection")
                );
            let php_args: Vec<String> = if only_collection {
                match &args[0] {
                    Argument::Named { value: v, .. } => {
                        // Cast so ArrayObject / struct values unpack as named args.
                        vec![format!("...((array){})", emit_expr(v, file, diag))]
                    }
                    _ => unreachable!(),
                }
            } else {
                args.iter()
                    .map(|a| match a {
                        Argument::Positional(e) => emit_expr(e, file, diag),
                        Argument::Named { name: n, value: v } => {
                            format!("{}: {}", n.to_lowercase(), emit_expr(v, file, diag))
                        }
                    })
                    .collect()
            };

            if let Some(mapped) = fn_map::map_function(name, &php_args) {
                mapped
            } else if fn_map::is_known_unmapped_builtin(name) {
                diag.error(
                    codes::E003,
                    file,
                    loc.start_line,
                    loc.start_col,
                    &format!("Unmapped built-in function: {}", name),
                );
                format!("/* UNMAPPED: {}({}) */", name, php_args.join(", "))
            } else if emit_ctx::in_class() {
                // Inside a CFC, bare calls resolve to component methods first.
                let joined = php_args.join(", ");
                format!("$this->{}({})", name, joined)
            } else {
                // Prefer a callable variable (closure) when present; else a named function.
                let n = name.to_lowercase();
                let joined = php_args.join(", ");
                format!(
                    "(isset(${0}) && is_callable(${0}) ? ${0}({1}) : {2}({1}))",
                    n, joined, name
                )
            }
        }

        Expression::MethodCall { object, method, args, .. } => {
            let obj = emit_expr(object, file, diag);
            let php_args: Vec<String> = args
                .iter()
                .map(|a| match a {
                    Argument::Positional(e) => emit_expr(e, file, diag),
                    Argument::Named { name: n, value: v } => {
                        format!("{}: {}", n, emit_expr(v, file, diag))
                    }
                })
                .collect();
            format!("{}->{}({})", obj, method, php_args.join(", "))
        }

        Expression::FieldAccess { object, field, .. } => {
            let obj = emit_expr(object, file, diag);
            // Preserve declared spelling; \\Cf\\Access::property applies case policy per struct type.
            format!(
                "\\Cf\\Access::property({}, '{}')",
                obj,
                field.replace('\\', "\\\\").replace('\'', "\\'")
            )
        }

        Expression::Subscript { base, index, .. } => {
            let b = emit_expr(base, file, diag);
            emit_index_get(&b, index, file, diag)
        }

        Expression::ArrayLiteral { elements, .. } => {
            // ArrayObject keeps CF reference semantics without PHP by-ref params.
            let items: Vec<String> = elements.iter().map(|e| emit_expr(e, file, diag)).collect();
            format!("new \\ArrayObject([{}])", items.join(", "))
        }

        Expression::StructLiteral { entries, .. } => {
            // Cf\\Struct (not bare ArrayObject) so empty `{}` is not isArray()/array_is_list.
            // Preserve declared key spelling (case-sensitive structs / JSON / append).
            if entries.is_empty() {
                return "new \\Cf\\Struct([])".to_string();
            }
            let pairs: Vec<String> = entries
                .iter()
                .map(|(k, v)| {
                    let key = match k {
                        Expression::StringLiteral { value, .. } => {
                            let escaped = value
                                .replace('\\', "\\\\")
                                .replace('"', "\\\"")
                                .replace('$', "\\$");
                            format!("\"{}\"", escaped)
                        }
                        other => format!("(string)({})", emit_expr(other, file, diag)),
                    };
                    let val = emit_expr(v, file, diag);
                    format!("{} => {}", key, val)
                })
                .collect();
            format!("new \\Cf\\Struct([{}])", pairs.join(", "))
        }

        Expression::Ternary { cond, then_expr, else_expr, .. } => {
            let c = emit_expr(cond, file, diag);
            let t = emit_expr(then_expr, file, diag);
            let e = emit_expr(else_expr, file, diag);
            format!("(\\Cf\\Value::asBool({}) ? {} : {})", c, t, e)
        }

        Expression::Interpolated { parts, .. } => {
            if parts.is_empty() {
                return "\"\"".to_string();
            }
            let segments: Vec<String> = parts
                .iter()
                .map(|part| match part {
                    InterpolatedPart::Literal(s) => {
                        let escaped = s
                            .replace('\\', "\\\\")
                            .replace('"', "\\\"")
                            .replace('$', "\\$");
                        format!("\"{}\"", escaped)
                    }
                    InterpolatedPart::Expr(e) => format!("\\Cf\\Value::string({})", emit_expr(e, file, diag)),
                })
                .collect();
            if segments.len() == 1 {
                segments.into_iter().next().unwrap()
            } else {
                format!("({})", segments.join(" . "))
            }
        }

        Expression::New { class_name, args, .. } => {
            let php_args: Vec<String> = args
                .iter()
                .map(|a| match a {
                    Argument::Positional(e) => emit_expr(e, file, diag),
                    Argument::Named { name: n, value: v } => {
                        format!("{}: {}", n, emit_expr(v, file, diag))
                    }
                })
                .collect();
            // Resolve CFC by name/package path, then construct (CF `init` is separate).
            let joined = php_args.join(", ");
            if joined.is_empty() {
                format!(
                    "\\Cf\\create_object('component', '{}')",
                    class_name.replace('\'', "\\'")
                )
            } else {
                format!(
                    "\\Cf\\create_object('component', '{}', {})",
                    class_name.replace('\'', "\\'"),
                    joined
                )
            }
        }

        Expression::InlineComponent {
            extends,
            implements,
            properties,
            init_body,
            functions,
            ..
        } => emit_inline_component(
            extends.as_deref(),
            implements,
            properties,
            init_body,
            functions,
            file,
            diag,
        ),

        Expression::Closure { args, body, .. } => emit_closure(args, body, file, diag),
    }
}

/// Lucee `new component { … }` → PHP anonymous class expression.
fn emit_inline_component(
    extends: Option<&str>,
    implements: &[String],
    properties: &[PropertyDecl],
    init_body: &[Statement],
    functions: &[Statement],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    let ext = extends
        .map(|e| {
            let base = e.rsplit('.').next().unwrap_or(e);
            format!(" extends {}", base)
        })
        .unwrap_or_default();
    let imp = if implements.is_empty() {
        String::new()
    } else {
        let list: Vec<&str> = implements
            .iter()
            .map(|i| i.rsplit('.').next().unwrap_or(i.as_str()))
            .collect();
        format!(" implements {}", list.join(", "))
    };

    let mut w = crate::codegen::php_writer::PhpWriter::new(file, false);
    w.writeln(
        &format!("new #[\\AllowDynamicProperties] class{}{} {{", ext, imp),
        None,
    );
    w.indent();
    w.writeln("public $variables = [];", None);
    for p in properties {
        let default_str = p
            .default
            .as_ref()
            .map(|d| format!(" = {}", emit_expr(d, file, diag)))
            .unwrap_or_default();
        w.writeln(
            &format!("public ${}{};", p.name.to_lowercase(), default_str),
            Some(&p.loc),
        );
    }
    w.writeln("public function __construct(...$args) {", None);
    w.indent();
    emit_ctx::with_in_class(true, || {
        for s in init_body {
            crate::codegen::tag_gen::emit_statement_in_class(s, &mut w, file, diag);
        }
    });
    w.writeln(
        "if (count($args) > 0 && method_exists($this, 'init')) { $this->init(...$args); }",
        None,
    );
    w.dedent();
    w.writeln("}", None);
    emit_ctx::with_in_class(true, || {
        for f in functions {
            crate::codegen::tag_gen::emit_statement_in_class(f, &mut w, file, diag);
        }
    });
    w.dedent();
    w.write("}");
    let (code, _) = w.finish();
    format!("({})", code.trim())
}

/// Public l-value emitter for assignments into struct/object paths.
pub fn emit_lvalue_expr(
    expr: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    emit_lvalue(expr, file, diag)
}

/// L-value form for ++/-- and assignments into subscripts (not `\\Cf\\Access::get(...)` / `\\Cf\\Access::property(...)`).
fn emit_lvalue(expr: &Expression, file: &str, diag: &mut DiagnosticCollector) -> String {
    match expr {
        Expression::Subscript { base, index, .. } => {
            let b = emit_expr(base, file, diag);
            emit_index_lvalue(&b, index, file, diag)
        }
        Expression::FieldAccess { object, field, .. } => {
            // Preserve spelling for case-sensitive structs (++/-- path).
            let obj = emit_expr(object, file, diag);
            format!("{}['{}']", obj, field.replace('\\', "\\\\").replace('\'', "\\'"))
        }
        Expression::Variable {
            scope,
            name,
            path,
            loc,
        } if !path.is_empty() => {
            // Must not use \\Cf\\Access::property()/\\Cf\\Access::get() — those are rvalues only.
            let scope_str = scope.as_deref().unwrap_or("");
            let mut php =
                scope_map::map_scope(scope_str, name, file, loc.start_line, loc.start_col, diag);
            // Special-case bare `variables` / `arguments` roots (same as emit_expr).
            if scope.is_none() && name.eq_ignore_ascii_case("variables") {
                php = if emit_ctx::in_class() {
                    "$this->variables".to_string()
                } else {
                    "$GLOBALS['variables']".to_string()
                };
            } else if scope.is_none() && name.eq_ignore_ascii_case("arguments") {
                php = "$arguments".to_string();
            }
            for seg in path {
                match seg {
                    PathSegment::Field(f) => {
                        // Preserve spelling; callers that need case policy use \\Cf\\Access::setProperty.
                        php.push_str(&format!(
                            "['{}']",
                            f.replace('\\', "\\\\").replace('\'', "\\'")
                        ));
                    }
                    PathSegment::Index(i) => {
                            php = emit_index_lvalue(&php, i, file, diag);
                        }
                }
            }
            php
        }
        other => emit_expr(other, file, diag),
    }
}

fn emit_closure(
    args: &[ArgumentDecl],
    body: &[Statement],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    let param_names: Vec<String> = args.iter().map(|a| a.name.to_lowercase()).collect();
    let params = param_names
        .iter()
        .map(|n| format!("${}", n))
        .collect::<Vec<_>>()
        .join(", ");
    let mut free = Vec::new();
    collect_free_vars_stmts(body, &param_names, &mut free);
    free.sort();
    free.dedup();
    let use_clause = if free.is_empty() {
        String::new()
    } else {
        format!(
            " use ({})",
            free.iter()
                .map(|n| format!("&${}", n))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    let mut w = crate::codegen::php_writer::PhpWriter::new(file, false);
    w.indent();
    for s in body {
        crate::codegen::tag_gen::emit_statement(s, &mut w, file, diag);
    }
    let (code, _) = w.finish();
    format!("function({}){} {{\n{} }}", params, use_clause, code)
}

fn collect_free_vars_stmts(stmts: &[Statement], bound: &[String], out: &mut Vec<String>) {
    for s in stmts {
        match s {
            Statement::Set { target, value, .. } => {
                collect_free_vars_expr(value, bound, out);
                collect_free_vars_expr(target, bound, out);
            }
            Statement::Expr { expr, .. } => collect_free_vars_expr(expr, bound, out),
            Statement::Return { value, .. } | Statement::Return_ { value, .. } => {
                if let Some(v) = value {
                    collect_free_vars_expr(v, bound, out);
                }
            }
            Statement::If {
                condition,
                consequent,
                alternates,
                else_body,
                ..
            } => {
                collect_free_vars_expr(condition, bound, out);
                collect_free_vars_stmts(consequent, bound, out);
                for a in alternates {
                    collect_free_vars_expr(&a.condition, bound, out);
                    collect_free_vars_stmts(&a.body, bound, out);
                }
                if let Some(eb) = else_body {
                    collect_free_vars_stmts(eb, bound, out);
                }
            }
            Statement::Switch {
                discriminant,
                cases,
                default,
                ..
            } => {
                collect_free_vars_expr(discriminant, bound, out);
                for c in cases {
                    for val in &c.values {
                        collect_free_vars_expr(val, bound, out);
                    }
                    collect_free_vars_stmts(&c.body, bound, out);
                }
                if let Some(body) = default {
                    collect_free_vars_stmts(body, bound, out);
                }
            }
            Statement::Loop { body, .. } => collect_free_vars_stmts(body, bound, out),
            _ => {}
        }
    }
}

fn collect_free_vars_expr(expr: &Expression, bound: &[String], out: &mut Vec<String>) {
    match expr {
        Expression::Variable {
            scope, name, path, ..
        } if scope.is_none() && path.is_empty() => {
            let n = name.to_lowercase();
            if !bound.iter().any(|b| b == &n) && !out.iter().any(|b| b == &n) {
                out.push(n);
            }
        }
        Expression::BinaryOp { lhs, rhs, .. } => {
            collect_free_vars_expr(lhs, bound, out);
            collect_free_vars_expr(rhs, bound, out);
        }
        Expression::UnaryOp { expr, .. } => collect_free_vars_expr(expr, bound, out),
        Expression::FunctionCall { args, .. } => {
            for a in args {
                match a {
                    Argument::Positional(e) | Argument::Named { value: e, .. } => {
                        collect_free_vars_expr(e, bound, out);
                    }
                }
            }
        }
        Expression::Subscript { base, index, .. } => {
            collect_free_vars_expr(base, bound, out);
            collect_free_vars_expr(index, bound, out);
        }
        Expression::FieldAccess { object, .. } => collect_free_vars_expr(object, bound, out),
        Expression::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            collect_free_vars_expr(cond, bound, out);
            collect_free_vars_expr(then_expr, bound, out);
            collect_free_vars_expr(else_expr, bound, out);
        }
        Expression::ArrayLiteral { elements, .. } => {
            for e in elements {
                collect_free_vars_expr(e, bound, out);
            }
        }
        Expression::Closure { args, body, .. } => {
            let mut nested_bound = bound.to_vec();
            for a in args {
                nested_bound.push(a.name.to_lowercase());
            }
            collect_free_vars_stmts(body, &nested_bound, out);
        }
        _ => {}
    }
}

#[cfg(test)]
mod fold_tests {
    use super::*;
    use crate::diagnostics::DiagnosticCollector;

    fn gen_expr(src: &str) -> String {
        let mut diag = DiagnosticCollector::new();
        // Wrap in a cfset so we get a full document emit, then also test emit_expr via parse of expression side.
        let doc = crate::parser::parse(
            &format!("<cfset x = {src}>"),
            "t.cfm",
            &mut diag,
        )
        .expect("parse");
        let (php, _) = crate::codegen::generate(
            &doc,
            "t.cfm",
            &crate::cli::Options::default(),
            &mut diag,
        );
        php
    }

    #[test]
    fn literal_index_one_folds_to_php_zero() {
        let php = gen_expr("[10,20,30][1]");
        assert!(
            php.contains("Access::phpGet(") && php.contains(", 0)"),
            "expected folded phpGet(..., 0), got:\n{php}"
        );
        assert!(
            !php.contains("Access::get([10,20,30], 1)"),
            "literal read should not use CF-index Access::get, got:\n{php}"
        );
    }

    #[test]
    fn literal_index_three_folds_to_php_two() {
        let php = gen_expr("arr[3]");
        assert!(
            php.contains("Access::phpGet($arr, 2)") || php.contains("phpGet($arr, 2)"),
            "expected arr[3] folded to phpGet(..., 2), got:\n{php}"
        );
        assert!(
            !php.contains("Access::get($arr, 3)") && !php.contains("Access::get($arr,3)"),
            "literal should not call Access::get with CF index, got:\n{php}"
        );
    }

    #[test]
    fn dynamic_index_uses_access_get() {
        let php = gen_expr("arr[i]");
        assert!(
            php.contains("Access::get"),
            "dynamic index should use Access::get, got:\n{php}"
        );
    }

    #[test]
    fn array_delete_at_literal_one_emits_php_zero() {
        let php = gen_expr("arrayDeleteAt(arr, 1)");
        assert!(
            php.contains("array_delete_at($arr, 0)"),
            "CF position 1 must emit PHP offset 0, got:\n{php}"
        );
        assert!(
            !php.contains("array_delete_at($arr, 1)"),
            "must not pass CF 1 through unchanged, got:\n{php}"
        );
    }

    #[test]
    fn array_insert_at_literal_one_emits_php_zero() {
        let php = gen_expr("arrayInsertAt(arr, 1, \"x\")");
        assert!(
            php.contains("array_insert_at($arr, 0,"),
            "CF position 1 must emit PHP offset 0, got:\n{php}"
        );
    }

    #[test]
    fn array_slice_literal_one_emits_php_zero() {
        let php = gen_expr("arraySlice(arr, 1, 2)");
        assert!(
            php.contains("array_slice($arr, 0, 2)"),
            "CF offset 1 must emit PHP offset 0, got:\n{php}"
        );
    }

    #[test]
    fn array_set_literal_range_folds_to_php_zero_based() {
        let php = gen_expr("arraySet(arr, 1, 3, 0)");
        assert!(
            php.contains("array_set($arr, 0, 2, 0)"),
            "CF range 1..3 must emit PHP 0..2, got:\n{php}"
        );
    }

    #[test]
    fn array_swap_literal_one_and_two_fold() {
        let php = gen_expr("arraySwap(arr, 1, 2)");
        assert!(
            php.contains("array_swap($arr, 0, 1)"),
            "CF positions 1,2 must emit PHP 0,1, got:\n{php}"
        );
    }

    #[test]
    fn array_delete_at_dynamic_subtracts_one() {
        let php = gen_expr("arrayDeleteAt(arr, i)");
        assert!(
            php.contains("(($i) - 1)") || php.contains("(($i)-1)"),
            "dynamic CF position must convert with -1, got:\n{php}"
        );
    }
}
