use crate::ast::nodes::*;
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
            if scope.is_none() && name.eq_ignore_ascii_case("cfcatch") && path.len() == 1 {
                if let PathSegment::Field(f) = &path[0] {
                    match f.to_lowercase().as_str() {
                        "message" => return "$e->getMessage()".to_string(),
                        "detail" => return "$e->getMessage()".to_string(),
                        "type" => return "get_class($e)".to_string(),
                        _ => {}
                    }
                }
            }
            let scope_str = scope.as_deref().unwrap_or("");
            let mut php = scope_map::map_scope(scope_str, name, file, loc.start_line, loc.start_col, diag);
            for seg in path {
                match seg {
                    PathSegment::Field(f) => php.push_str(&format!("['{}']", f)),
                    PathSegment::Index(i) => {
                        let idx = emit_expr(i, file, diag);
                        php.push_str(&format!("[{}]", idx));
                    }
                }
            }
            php
        }

        Expression::BinaryOp { op, lhs, rhs, .. } => {
            let l = emit_expr(lhs, file, diag);
            let r = emit_expr(rhs, file, diag);
            let op_str = match op {
                BinaryOperator::Add => "+",
                BinaryOperator::Sub => "-",
                BinaryOperator::Mul => "*",
                BinaryOperator::Div => "/",
                BinaryOperator::IntDiv => "(int)(/)",
                BinaryOperator::Mod => "%",
                BinaryOperator::Pow => "**",
                BinaryOperator::Concat => ".",
                BinaryOperator::Eq | BinaryOperator::Is => "==",
                BinaryOperator::Neq | BinaryOperator::IsNot => "!=",
                BinaryOperator::Lt => "<",
                BinaryOperator::Lte => "<=",
                BinaryOperator::Gt => ">",
                BinaryOperator::Gte => ">=",
                BinaryOperator::And => "&&",
                BinaryOperator::Or => "||",
                BinaryOperator::Xor => "xor", /* CF XOR → logical xor stub */
                BinaryOperator::Eqv => "===", /* CF EQV stub */
                BinaryOperator::Imp => "||",  /* CF IMP stub */
                BinaryOperator::Elvis => "??",
                BinaryOperator::Identical => "===",
                BinaryOperator::NotIdentical => "!==",
                BinaryOperator::Contains => {
                    return format!("str_contains({}, {})", l, r);
                }
                BinaryOperator::NotContains => {
                    return format!("!str_contains({}, {})", l, r);
                }
            };
            if matches!(op, BinaryOperator::IntDiv) {
                format!("intdiv({}, {})", l, r)
            } else {
                format!("({} {} {})", l, op_str, r)
            }
        }

        Expression::UnaryOp { op, expr, .. } => {
            let e = emit_expr(expr, file, diag);
            match op {
                UnaryOperator::Neg => format!("(-{})", e),
                UnaryOperator::Pos => format!("(+{})", e),
                UnaryOperator::Not => format!("(!{})", e),
            }
        }

        Expression::FunctionCall { name, args, loc } => {
            let php_args: Vec<String> = args
                .iter()
                .map(|a| match a {
                    Argument::Positional(e) => emit_expr(e, file, diag),
                    Argument::Named { name: n, value: v } => {
                        format!("{}: {}", n, emit_expr(v, file, diag))
                    }
                })
                .collect();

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
            } else {
                // User-defined function call (defined in current file, included file, or harness)
                format!("{}({})", name, php_args.join(", "))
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
            // Use array access for CF struct fields (most CF objects are arrays in PHP)
            format!("{}['{}']", obj, field)
        }

        Expression::Subscript { base, index, .. } => {
            let b = emit_expr(base, file, diag);
            let i = emit_expr(index, file, diag);
            format!("{}[{}]", b, i)
        }

        Expression::ArrayLiteral { elements, .. } => {
            let items: Vec<String> = elements.iter().map(|e| emit_expr(e, file, diag)).collect();
            format!("[{}]", items.join(", "))
        }

        Expression::StructLiteral { entries, .. } => {
            let pairs: Vec<String> = entries
                .iter()
                .map(|(k, v)| {
                    let key = emit_expr(k, file, diag);
                    let val = emit_expr(v, file, diag);
                    format!("{} => {}", key, val)
                })
                .collect();
            format!("[{}]", pairs.join(", "))
        }

        Expression::Ternary { cond, then_expr, else_expr, .. } => {
            let c = emit_expr(cond, file, diag);
            let t = emit_expr(then_expr, file, diag);
            let e = emit_expr(else_expr, file, diag);
            format!("({} ? {} : {})", c, t, e)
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
                    InterpolatedPart::Expr(e) => emit_expr(e, file, diag),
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
            format!("new {}({})", class_name, php_args.join(", "))
        }
    }
}
