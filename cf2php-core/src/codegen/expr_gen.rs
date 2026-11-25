use crate::ast::nodes::*;
use crate::codegen::emit_ctx;
use crate::codegen::fn_map;
use crate::codegen::scope_map;
use crate::diagnostics::{codes, DiagnosticCollector};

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
                    "$this->__cf_vars".to_string()
                } else {
                    "$GLOBALS['variables']".to_string()
                };
                for seg in path {
                    match seg {
                        PathSegment::Field(f) => {
                            php.push_str(&format!("['{}']", f.to_lowercase()));
                        }
                        PathSegment::Index(i) => {
                            let idx = emit_expr(i, file, diag);
                            php.push_str(&format!("[__cf_i({})]", idx));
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
                            let idx = emit_expr(i, file, diag);
                            php.push_str(&format!("[__cf_i({})]", idx));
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
                    // `.field` may be struct key or CFC public property
                    PathSegment::Field(f) => {
                        php = format!(
                            "__cf_dot({}, '{}')",
                            php,
                            f.to_lowercase().replace('\'', "\\'")
                        );
                    }
                    PathSegment::Index(i) => {
                        let idx = emit_expr(i, file, diag);
                        php = format!("__cf_aget({}, {})", php, idx);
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
                    "(function($__a,$__b){{ if ((float)$__b == 0.0) throw new \\CfExpressionException('Division by zero'); return $__a / $__b; }})({}, {})",
                    l, r
                ),
                BinaryOperator::IntDiv => format!("intdiv({}, {})", l, r),
                BinaryOperator::Mod => format!("({} % {})", l, r),
                BinaryOperator::Pow => format!("({} ** {})", l, r),
                BinaryOperator::Concat => format!("(__cf_str({}) . __cf_str({}))", l, r),
                BinaryOperator::Eq | BinaryOperator::Is => format!("__cf_eq({}, {})", l, r),
                BinaryOperator::Neq | BinaryOperator::IsNot => format!("__cf_neq({}, {})", l, r),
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
                BinaryOperator::Contains => format!("str_contains(__cf_str({}), __cf_str({}))", l, r),
                BinaryOperator::NotContains => {
                    format!("!str_contains(__cf_str({}), __cf_str({}))", l, r)
                }
            }
        }

        Expression::UnaryOp { op, expr, .. } => match op {
            UnaryOperator::Neg => format!("(-{})", emit_expr(expr, file, diag)),
            UnaryOperator::Pos => format!("(+{})", emit_expr(expr, file, diag)),
            UnaryOperator::Not => format!("(!__cf_bool({}))", emit_expr(expr, file, diag)),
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
            // CF `.` is struct key or object property (case-insensitive)
            format!("__cf_dot({}, '{}')", obj, field.to_lowercase().replace('\'', "\\'"))
        }

        Expression::Subscript { base, index, .. } => {
            let b = emit_expr(base, file, diag);
            let i = emit_expr(index, file, diag);
            // Read path: validate 1-based list indexes / preserve struct string keys.
            format!("__cf_aget({}, {})", b, i)
        }

        Expression::ArrayLiteral { elements, .. } => {
            // ArrayObject keeps CF reference semantics without PHP by-ref params.
            let items: Vec<String> = elements.iter().map(|e| emit_expr(e, file, diag)).collect();
            format!("new \\ArrayObject([{}])", items.join(", "))
        }

        Expression::StructLiteral { entries, .. } => {
            // CfStruct (not bare ArrayObject) so empty `{}` is not isArray()/array_is_list.
            if entries.is_empty() {
                return "new \\CfStruct([])".to_string();
            }
            let pairs: Vec<String> = entries
                .iter()
                .map(|(k, v)| {
                    let key = match k {
                        Expression::StringLiteral { value, .. } => {
                            let escaped = value
                                .to_lowercase()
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
            format!("new \\CfStruct([{}])", pairs.join(", "))
        }

        Expression::Ternary { cond, then_expr, else_expr, .. } => {
            let c = emit_expr(cond, file, diag);
            let t = emit_expr(then_expr, file, diag);
            let e = emit_expr(else_expr, file, diag);
            format!("(__cf_bool({}) ? {} : {})", c, t, e)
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
                    InterpolatedPart::Expr(e) => format!("__cf_str({})", emit_expr(e, file, diag)),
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
                    "__cf_create_object('component', '{}')",
                    class_name.replace('\'', "\\'")
                )
            } else {
                format!(
                    "__cf_create_object('component', '{}', {})",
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
    w.writeln("public $__cf_vars = [];", None);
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
    w.writeln("public function __construct(...$__cf_ctor_args) {", None);
    w.indent();
    emit_ctx::with_in_class(true, || {
        for s in init_body {
            crate::codegen::tag_gen::emit_statement_in_class(s, &mut w, file, diag);
        }
    });
    w.writeln(
        "if (count($__cf_ctor_args) > 0 && method_exists($this, 'init')) { $this->init(...$__cf_ctor_args); }",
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

/// L-value form for ++/-- and assignments into subscripts (not `__cf_aget(...)` / `__cf_dot(...)`).
fn emit_lvalue(expr: &Expression, file: &str, diag: &mut DiagnosticCollector) -> String {
    match expr {
        Expression::Subscript { base, index, .. } => {
            let b = emit_expr(base, file, diag);
            let i = emit_expr(index, file, diag);
            format!("{}[__cf_idx({}, {})]", b, b, i)
        }
        Expression::FieldAccess { object, field, .. } => {
            // Mutable array/struct slot (CFC property writes go through __cf_dot_set in Set).
            let obj = emit_expr(object, file, diag);
            format!("{}['{}']", obj, field.to_lowercase().replace('\'', "\\'"))
        }
        Expression::Variable {
            scope,
            name,
            path,
            loc,
        } if !path.is_empty() => {
            // Must not use __cf_dot()/__cf_aget() — those are rvalues only.
            let scope_str = scope.as_deref().unwrap_or("");
            let mut php =
                scope_map::map_scope(scope_str, name, file, loc.start_line, loc.start_col, diag);
            // Special-case bare `variables` / `arguments` roots (same as emit_expr).
            if scope.is_none() && name.eq_ignore_ascii_case("variables") {
                php = if emit_ctx::in_class() {
                    "$this->__cf_vars".to_string()
                } else {
                    "$GLOBALS['variables']".to_string()
                };
            } else if scope.is_none() && name.eq_ignore_ascii_case("arguments") {
                php = "$arguments".to_string();
            }
            for seg in path {
                match seg {
                    PathSegment::Field(f) => {
                        php.push_str(&format!("['{}']", f.to_lowercase().replace('\'', "\\'")));
                    }
                    PathSegment::Index(i) => {
                        let idx = emit_expr(i, file, diag);
                        php = format!("{}[__cf_idx({}, {})]", php, php, idx);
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
