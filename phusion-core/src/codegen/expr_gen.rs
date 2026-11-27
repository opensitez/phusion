use crate::ast::nodes::*;
use crate::codegen::emit_ctx;
use crate::codegen::fn_map;
use crate::codegen::scope_map;
use crate::diagnostics::{codes, DiagnosticCollector};
use std::path::Path;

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

/// Read: CF `arr[1]` → `$arr[0]`; string keys → `$arr['key']`; other indexes → `$arr[$i]`
/// (numeric CF 1-based still goes through `Access::get` when the index isn't a folded literal).
pub fn emit_index_get(
    container_php: &str,
    index: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    if let Some(php_i) = fold_cf_list_index(index) {
        format!("{}[{}]", container_php, php_i)
    } else if let Expression::StringLiteral { value, .. } = index {
        let key = emit_ctx::php_struct_key(value);
        let esc = key.replace('\\', "\\\\").replace('\'', "\\'");
        format!("{}['{}']", container_php, esc)
    } else if index_looks_like_string_key(index) {
        // Dynamic struct key — Struct ArrayAccess handles CI; plain arrays use
        // transpile-lowercased keys (call sites that need CI should be Struct).
        let i = emit_expr(index, file, diag);
        format!("{}[{}]", container_php, i)
    } else {
        let i = emit_expr(index, file, diag);
        format!("\\Cf\\Access::get({}, {})", container_php, i)
    }
}

/// Heuristic: indexes that are clearly string keys (not CF 1-based list positions).
/// Bare variables are NOT included — they are often numeric (`tracePointID`, loop index)
/// and must go through `Access::get` for 1-based list semantics.
fn index_looks_like_string_key(index: &Expression) -> bool {
    matches!(
        index,
        Expression::FieldAccess { .. }
            | Expression::Interpolated { .. }
            | Expression::BinaryOp {
                op: BinaryOperator::Concat,
                ..
            }
    )
}

/// PHP key inside `[...]`: folded literal `0`, string `'key'`, or expression / `Access::key`.
pub fn emit_index_key_expr(
    container_php: &str,
    index: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    if let Some(php_i) = fold_cf_list_index(index) {
        php_i.to_string()
    } else if let Expression::StringLiteral { value, .. } = index {
        let key = emit_ctx::php_struct_key(value);
        let esc = key.replace('\\', "\\\\").replace('\'', "\\'");
        format!("'{}'", esc)
    } else if index_looks_like_string_key(index) {
        emit_expr(index, file, diag)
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
            // Transpile-time: CF template paths in strings → .php (folder convert siblings).
            let value = rewrite_cf_template_ext(value);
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
            // `variables.foo` / `variables[k]` → page `$foo` or CFC `$this->foo` (no bag).
            if scope.is_none() && name.eq_ignore_ascii_case("variables") && !path.is_empty() {
                if emit_ctx::in_class() {
                    let mut php = "$this".to_string();
                    for (si, seg) in path.iter().enumerate() {
                        match seg {
                            PathSegment::Field(f) => {
                                if si == 0 {
                                    php = format!("$this->{}", f.to_lowercase());
                                } else {
                                    php = emit_property_get(&php, f);
                                }
                            }
                            PathSegment::Index(i) => {
                                php = emit_index_get(&php, i, file, diag);
                            }
                        }
                    }
                    return php;
                }
                // Page: first segment is the PHP variable name.
                match &path[0] {
                    PathSegment::Field(f) => {
                        let mut php = format!("${}", f.to_lowercase());
                        for seg in &path[1..] {
                            match seg {
                                PathSegment::Field(ff) => {
                                    php = emit_property_get(&php, ff);
                                }
                                PathSegment::Index(i) => {
                                    php = emit_index_get(&php, i, file, diag);
                                }
                            }
                        }
                        return php;
                    }
                    PathSegment::Index(i) => {
                        let idx = emit_expr(i, file, diag);
                        return format!("${{\\strtolower((string)({}))}}", idx);
                    }
                }
            }
            if scope.is_none() && name.eq_ignore_ascii_case("arguments") {
                // `arguments.foo` → `$foo` when `foo` is a declared formal.
                if path.len() == 1 {
                    if let PathSegment::Field(f) = &path[0] {
                        if let Some(sp) = emit_ctx::formal_spelling(f) {
                            return format!("${}", sp);
                        }
                    }
                }
                if path.is_empty() {
                    return "$arguments".to_string();
                }
                let mut php = "$arguments".to_string();
                for seg in path {
                    match seg {
                        PathSegment::Field(f) => {
                            if php == "$arguments" {
                                if let Some(sp) = emit_ctx::formal_spelling(f) {
                                    php = format!("${}", sp);
                                    continue;
                                }
                            }
                            php.push_str(&format!("['{}']", emit_ctx::php_ident(f)));
                        }
                        PathSegment::Index(i) => {
                            if let Some(zero) = fold_cf_list_index(i) {
                                return format!("\\Cf\\arg_at($arguments, {})", zero + 1);
                            }
                            let idx = emit_expr(i, file, diag);
                            return format!("\\Cf\\arg_at($arguments, {})", idx);
                        }
                    }
                }
                return php;
            }
            if scope.is_none() && name.eq_ignore_ascii_case("cfcatch") {
                // handled above for known fields; fall through for other paths
            }
            // Bare UDF name as a value (`action = greet`) → PHP callable.
            if scope.is_none() && path.is_empty() {
                if let Some(php_name) = emit_ctx::lookup_udf(name) {
                    return format!("\\Closure::fromCallable('{}')", php_name);
                }
            }
            let scope_str = scope.as_deref().unwrap_or("");
            let mut php = scope_map::map_scope(scope_str, name, file, loc.start_line, loc.start_col, diag);
            // `q.col[row]` as Variable path Field+Index → query-aware columnAt.
            let mut i = 0;
            while i < path.len() {
                match &path[i] {
                    PathSegment::Field(f)
                        if i + 1 < path.len()
                            && matches!(&path[i + 1], PathSegment::Index(_)) =>
                    {
                        if let PathSegment::Index(idx) = &path[i + 1] {
                            let row = if let Some(zero) = fold_cf_list_index(idx) {
                                (zero + 1).to_string()
                            } else {
                                emit_expr(idx, file, diag)
                            };
                            php = format!(
                                "\\Cf\\Access::columnAt({}, '{}', {})",
                                php,
                                f.replace('\\', "\\\\").replace('\'', "\\'"),
                                row
                            );
                            i += 2;
                            continue;
                        }
                    }
                    // doc.el.xmlAttributes.id → getAttribute('id')
                    PathSegment::Field(f)
                        if f.eq_ignore_ascii_case("xmlattributes")
                            && i + 1 < path.len()
                            && matches!(&path[i + 1], PathSegment::Field(_)) =>
                    {
                        if let PathSegment::Field(attr) = &path[i + 1] {
                            let a = attr.replace('\\', "\\\\").replace('\'', "\\'");
                            php = format!("\\Cf\\xml_attr({}, '{}')", php, a);
                            i += 2;
                            continue;
                        }
                    }
                    PathSegment::Field(f) => {
                        php = emit_property_get(&php, f);
                    }
                    PathSegment::Index(idx) => {
                        php = emit_index_get(&php, idx, file, diag);
                    }
                }
                i += 1;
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
                BinaryOperator::Concat => format!("({} . {})", l, r),
                BinaryOperator::Eq | BinaryOperator::Is => format!("({} == {})", l, r),
                BinaryOperator::Neq | BinaryOperator::IsNot => format!("({} != {})", l, r),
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
                BinaryOperator::Contains => format!("str_contains((string)({}), (string)({}))", l, r),
                BinaryOperator::NotContains => {
                    format!("!str_contains((string)({}), (string)({}))", l, r)
                }
            }
        }

        Expression::UnaryOp { op, expr, .. } => match op {
            UnaryOperator::Neg => format!("(-{})", emit_expr(expr, file, diag)),
            UnaryOperator::Pos => format!("(+{})", emit_expr(expr, file, diag)),
            UnaryOperator::Not => format!("(!{})", emit_expr(expr, file, diag)),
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
            // valueList(q.col[, delim]) / quotedValueList(q.col) — rewrite column ref.
            let upper_name = name.to_uppercase();

            // Inlined includes keep the include's loc.file — emit that path under PHUSION_APP
            // so Masa `left(getDirectoryFromPath(…), len-13)` still strips `/core/appcfc/`.
            if upper_name == "GETCURRENTTEMPLATEPATH" {
                if let Some(rel) = emit_ctx::app_rel_template_path(&loc.file) {
                    let esc = rel.replace('\\', "\\\\").replace('\'', "\\'");
                    return format!("(PHUSION_APP . '/{}')", esc);
                }
                return "(__FILE__)".to_string();
            }

            // Evaluate / DE: fold string-literal CF expressions → readable PHP.
            if upper_name == "EVALUATE" {
                return emit_evaluate_call(args, file, diag);
            }
            if upper_name == "DE" {
                return emit_de_call(args, file, diag);
            }
            // IIF(c, DE("a"), DE("b")) → ternary with folded bodies
            if upper_name == "IIF" {
                if let Some(folded) = try_fold_iif_de(args, file, diag) {
                    return folded;
                }
            }
            // createObject("component", "pkg.Foo") with static names → `new \App\…`
            if upper_name == "CREATEOBJECT" {
                if let Some(folded) = try_fold_create_object(args, file, diag) {
                    return folded;
                }
            }

            if matches!(upper_name.as_str(), "VALUELIST" | "QUOTEDVALUELIST") {
                if let Some(Argument::Positional(col_expr)) = args.first() {
                    if let Some((q, col_name)) =
                        extract_query_column_php(col_expr, file, diag)
                    {
                        let col_lit = format!(
                            "'{}'",
                            col_name.replace('\\', "\\\\").replace('\'', "\\'")
                        );
                        let delim = args.get(1).map(|a| match a {
                            Argument::Positional(e) => emit_expr(e, file, diag),
                            Argument::Named { value: v, .. } => emit_expr(v, file, diag),
                        });
                        let fn_php = if upper_name == "QUOTEDVALUELIST" {
                            "\\Cf\\quoted_value_list"
                        } else {
                            "\\Cf\\value_list"
                        };
                        let call = if let Some(d) = delim {
                            format!("{}({}, {}, {})", fn_php, q, col_lit, d)
                        } else {
                            format!("{}({}, {})", fn_php, q, col_lit)
                        };
                        return call;
                    }
                }
            }

            // CF argumentCollection → lowercase keys then PHP 8 named unpacking.
            let only_collection = args.len() == 1
                && matches!(
                    &args[0],
                    Argument::Named { name: n, .. }
                        if n.eq_ignore_ascii_case("argumentcollection")
                );
            let has_named = args.iter().any(|a| matches!(a, Argument::Named { .. }));
            let php_args: Vec<String> = if only_collection {
                match &args[0] {
                    Argument::Named { value: v, .. } => {
                        vec![format!("...\\Cf\\arg_collection({})", emit_expr(v, file, diag))]
                    }
                    _ => unreachable!(),
                }
            } else {
                args.iter()
                    .map(|a| match a {
                        Argument::Positional(e) => emit_expr(e, file, diag),
                        // Named CF args → values in call order (readable positional PHP).
                        Argument::Named { value: v, .. } => emit_expr(v, file, diag),
                    })
                    .collect()
            };

            // Declared page UDFs → apply(name, …) for CF→PHP arg coercion.
            if let Some(php_name) = emit_ctx::lookup_udf(name) {
                let bag = emit_apply_args_bag(args, file, diag);
                let lit = php_name.replace('\\', "\\\\").replace('\'', "\\'");
                return format!("\\Cf\\apply('{}', {})", lit, bag);
            }

            // Named args to builtins: resolve CF names → positional before mapping.
            let mapped_args = if has_named && !only_collection {
                let pairs: Vec<(String, String)> = args
                    .iter()
                    .filter_map(|a| match a {
                        Argument::Named { name: n, value: v } => {
                            Some((n.to_lowercase(), emit_expr(v, file, diag)))
                        }
                        Argument::Positional(_) => None,
                    })
                    .collect();
                fn_map::resolve_named_args(name, &pairs).unwrap_or_else(|| php_args.clone())
            } else {
                php_args.clone()
            };

            if let Some(mapped) = fn_map::map_function(name, &mapped_args) {
                // Idiomatic: emit the mapped PHP call directly (no isset-shadow ternary).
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
                // Canonical lowercase method name (matches FunctionDecl emit).
                let m = emit_ctx::php_ident(name);
                if php_args.is_empty() {
                    format!("$this->{}()", m)
                } else {
                    format!("$this->{}({})", m, php_args.join(", "))
                }
            } else {
                // Closure / dynamic callable variable, else a bare function name.
                let n = name.to_lowercase();
                let bag = emit_apply_args_bag(args, file, diag);
                format!(
                    "(isset(${0}) && is_callable(${0}) ? \\Cf\\apply(${0}, {1}) : \\Cf\\apply('{0}', {1}))",
                    n, bag
                )
            }
        }

        Expression::MethodCall { object, method, args, .. } => {
            let obj = emit_expr(object, file, diag);
            // Named CF args → positional values in call order (readable PHP, matches Masa style).
            let php_args: Vec<String> = args
                .iter()
                .map(|a| match a {
                    Argument::Positional(e) => emit_expr(e, file, diag),
                    Argument::Named { name: n, value: v } if n.eq_ignore_ascii_case("argumentcollection") => {
                        format!("...\\Cf\\arg_collection({})", emit_expr(v, file, diag))
                    }
                    Argument::Named { value: v, .. } => emit_expr(v, file, diag),
                })
                .collect();
            // `super.method(args)` inside a CFC → PHP `parent::method(args)`.
            if let Expression::Variable { scope: None, name, path, .. } = object.as_ref() {
                if path.is_empty() && name.eq_ignore_ascii_case("super") && emit_ctx::in_class() {
                    return format!(
                        "parent::{}({})",
                        emit_ctx::php_ident(method),
                        php_args.join(", ")
                    );
                }
            }
            // CFC/PHP objects → `$obj->method()`. String/array member fns still need Member::call.
            if method_call_is_object_receiver(object) {
                let m = emit_ctx::php_ident(method);
                if php_args.is_empty() {
                    format!("{}->{}()", obj, m)
                } else {
                    format!("{}->{}({})", obj, m, php_args.join(", "))
                }
            } else {
                let method_lit = method.replace('\\', "\\\\").replace('\'', "\\'");
                if php_args.is_empty() {
                    format!("\\Cf\\Member::call({}, '{}')", obj, method_lit)
                } else {
                    format!(
                        "\\Cf\\Member::call({}, '{}', {})",
                        obj,
                        method_lit,
                        php_args.join(", ")
                    )
                }
            }
        }

        Expression::Invoke { callee, args, .. } => {
            let c = emit_expr(callee, file, diag);
            let bag = emit_apply_args_bag(args, file, diag);
            format!("\\Cf\\apply(({}), {})", c, bag)
        }

        Expression::FieldAccess { object, field, .. } => {
            // el.xmlAttributes.id → getAttribute('id')
            if let Expression::FieldAccess {
                object: inner,
                field: mid,
                ..
            } = object.as_ref()
            {
                if mid.eq_ignore_ascii_case("xmlattributes") {
                    let el = emit_expr(inner, file, diag);
                    let a = field.replace('\\', "\\\\").replace('\'', "\\'");
                    return format!("\\Cf\\xml_attr({}, '{}')", el, a);
                }
            }
            let obj = emit_expr(object, file, diag);
            emit_property_get(&obj, field)
        }

        Expression::Subscript { base, index, .. } => {
            // `arguments[n]` / `arguments[name]` → arg_at (1-based or named bag).
            if let Expression::Variable {
                scope,
                name,
                path,
                ..
            } = base.as_ref()
            {
                if path.is_empty()
                    && scope.is_none()
                    && name.eq_ignore_ascii_case("arguments")
                {
                    if let Some(zero) = fold_cf_list_index(index) {
                        return format!("\\Cf\\arg_at($arguments, {})", zero + 1);
                    }
                    let idx = emit_expr(index, file, diag);
                    return format!("\\Cf\\arg_at($arguments, {})", idx);
                }
            }
            // `q.col[row]` — FieldAccess then subscript (query column cell).
            if let Expression::FieldAccess { object, field, .. } = base.as_ref() {
                let obj = emit_expr(object, file, diag);
                let idx = if let Some(zero) = fold_cf_list_index(index) {
                    (zero + 1).to_string()
                } else {
                    emit_expr(index, file, diag)
                };
                return format!(
                    "\\Cf\\Access::columnAt({}, '{}', {})",
                    obj,
                    field.replace('\\', "\\\\").replace('\'', "\\'"),
                    idx
                );
            }
            // `q.col[row]` when `q.col` was lowered as Variable path (scoped_name).
            if let Expression::Variable {
                scope,
                name,
                path,
                loc: vloc,
            } = base.as_ref()
            {
                if let Some(PathSegment::Field(f)) = path.last() {
                    let obj = if path.len() == 1 {
                        let scope_str = scope.as_deref().unwrap_or("");
                        scope_map::map_scope(
                            scope_str,
                            name,
                            file,
                            vloc.start_line,
                            vloc.start_col,
                            diag,
                        )
                    } else {
                        emit_expr(
                            &Expression::Variable {
                                scope: scope.clone(),
                                name: name.clone(),
                                path: path[..path.len() - 1].to_vec(),
                                loc: vloc.clone(),
                            },
                            file,
                            diag,
                        )
                    };
                    let idx = if let Some(zero) = fold_cf_list_index(index) {
                        (zero + 1).to_string()
                    } else {
                        emit_expr(index, file, diag)
                    };
                    return format!(
                        "\\Cf\\Access::columnAt({}, '{}', {})",
                        obj,
                        f.replace('\\', "\\\\").replace('\'', "\\'"),
                        idx
                    );
                }
            }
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
                            let canon = emit_ctx::php_struct_key(value);
                            let escaped = canon
                                .replace('\\', "\\\\")
                                .replace('"', "\\\"")
                                .replace('$', "\\$");
                            format!("\"{}\"", escaped)
                        }
                        // Dynamic keys: Struct CI matches any case; keep expression as-is.
                        other => emit_expr(other, file, diag),
                    };
                    let val = emit_expr(v, file, diag);
                    format!("{} => {}", key, val)
                })
                .collect();
            // Default CI Struct — caseSensitive=true only via structNew("casesensitive").
            format!("new \\Cf\\Struct([{}])", pairs.join(", "))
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
                        let s = rewrite_cf_template_ext(s);
                        let escaped = s
                            .replace('\\', "\\\\")
                            .replace('"', "\\\"")
                            .replace('$', "\\$");
                        format!("\"{}\"", escaped)
                    }
                    // PHP concat coerces — no `(string)` noise.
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
            let joined = php_args.join(", ");
            // Static dotted/bare names → idiomatic `new \App\…` (autoload loads the CFC).
            // Dynamic names still go through create_object.
            let is_static_name = !class_name.is_empty()
                && class_name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '\\' || c == '/');
            if is_static_name {
                let fqcn = crate::codegen::emit_ctx::app_type_fqcn(class_name, file);
                emit_ctx::cf_use("app");
                if joined.is_empty() {
                    format!("new {}()", fqcn)
                } else {
                    format!("new {}({})", fqcn, joined)
                }
            } else if joined.is_empty() {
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
            static_body,
            ..
        } => emit_inline_component(
            extends.as_deref(),
            implements,
            properties,
            init_body,
            functions,
            static_body,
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
    static_body: &[Statement],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    let ext = extends
        .map(|e| format!(" extends {}", emit_ctx::app_type_in_file(e, file)))
        .unwrap_or_default();
    let imp = if implements.is_empty() {
        String::new()
    } else {
        let list: Vec<String> = implements
            .iter()
            .map(|i| emit_ctx::app_type_in_file(i, file))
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
        let native_ty = p
            .type_hint
            .as_deref()
            .map(|t| match t.to_lowercase().as_str() {
                "string" => "string".to_string(),
                "void" | "any" | "" => String::new(),
                "numeric" | "number" | "float" | "integer" | "int" | "boolean" | "bool"
                | "array" | "struct" | "query" => String::new(),
                _ => emit_ctx::app_type_fqcn(t, file),
            })
            .filter(|t| !t.is_empty());
        let type_prefix = native_ty
            .as_ref()
            .map(|t| format!("{} ", t))
            .unwrap_or_default();
        let default_str = p
            .default
            .as_ref()
            .map(|d| format!(" = {}", emit_expr(d, file, diag)))
            .unwrap_or_default();
        w.writeln(
            &format!(
                "public {}${}{};",
                type_prefix,
                p.name.to_lowercase(),
                default_str
            ),
            Some(&p.loc),
        );
    }
    let has_static = !static_body.is_empty();
    emit_ctx::with_static_init(has_static, || {
        if has_static {
            w.writeln("private static function __cfEnsureStatic(): void {", None);
            w.indent();
            w.writeln("static $done = false;", None);
            w.writeln("if ($done) { return; }", None);
            w.writeln("$done = true;", None);
            emit_ctx::with_in_class(true, || {
                emit_ctx::with_in_function(|| {
                    for s in static_body {
                        crate::codegen::tag_gen::emit_statement_in_class(s, &mut w, file, diag);
                    }
                });
            });
            w.dedent();
            w.writeln("}", None);
        }
        w.writeln("public function __construct(...$args) {", None);
        w.indent();
        if has_static {
            w.writeln("self::__cfEnsureStatic();", None);
        }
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
    });
    w.dedent();
    w.write("}");
    let (code, _) = w.finish();
    format!("({})", code.trim())
}

/// `q.col` as a query-column reference for valueList / quotedValueList.
fn extract_query_column_php(
    expr: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Option<(String, String)> {
    match expr {
        Expression::FieldAccess { object, field, .. } => {
            Some((emit_expr(object, file, diag), field.clone()))
        }
        Expression::Variable {
            scope,
            name,
            path,
            loc,
        } if path.len() == 1 => {
            if let PathSegment::Field(field) = &path[0] {
                let base = Expression::Variable {
                    scope: scope.clone(),
                    name: name.clone(),
                    path: vec![],
                    loc: loc.clone(),
                };
                Some((emit_expr(&base, file, diag), field.clone()))
            } else {
                None
            }
        }
        _ => None,
    }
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
            if let Expression::Variable {
                scope,
                name,
                path,
                ..
            } = base.as_ref()
            {
                if path.is_empty()
                    && scope.is_none()
                    && name.eq_ignore_ascii_case("arguments")
                {
                    if let Some(zero) = fold_cf_list_index(index) {
                        return format!("$arguments[{}]", zero + 1);
                    }
                    let idx = emit_expr(index, file, diag);
                    return format!("$arguments[{}]", idx);
                }
            }
            let b = emit_expr(base, file, diag);
            emit_index_lvalue(&b, index, file, diag)
        }
        Expression::FieldAccess { object, field, .. } => {
            let obj = emit_expr(object, file, diag);
            let key = emit_ctx::php_struct_key(field);
            format!(
                "{}['{}']",
                obj,
                key.replace('\\', "\\\\").replace('\'', "\\'")
            )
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
            // Bare `variables.x…` lvalues → `$x…` / `$this->x` (no variables bag).
            if scope.is_none() && name.eq_ignore_ascii_case("variables") && !path.is_empty() {
                if emit_ctx::in_class() {
                    // First field is the property; deeper path uses ArrayAccess spelling.
                    if let PathSegment::Field(f) = &path[0] {
                        php = format!("$this->{}", emit_ctx::php_ident(f));
                        for seg in &path[1..] {
                            match seg {
                                PathSegment::Field(ff) => {
                                    let key = emit_ctx::php_struct_key(ff);
                                    php.push_str(&format!(
                                        "['{}']",
                                        key.replace('\\', "\\\\").replace('\'', "\\'")
                                    ));
                                }
                                PathSegment::Index(i) => {
                                    php = emit_index_lvalue(&php, i, file, diag);
                                }
                            }
                        }
                        return php;
                    }
                } else if let PathSegment::Field(f) = &path[0] {
                    php = format!("${}", emit_ctx::php_ident(f));
                    for seg in &path[1..] {
                        match seg {
                            PathSegment::Field(ff) => {
                                let key = emit_ctx::php_struct_key(ff);
                                php.push_str(&format!(
                                    "['{}']",
                                    key.replace('\\', "\\\\").replace('\'', "\\'")
                                ));
                            }
                            PathSegment::Index(i) => {
                                php = emit_index_lvalue(&php, i, file, diag);
                            }
                        }
                    }
                    return php;
                }
            } else if scope.is_none() && name.eq_ignore_ascii_case("arguments") {
                php = "$arguments".to_string();
            }
            let args_root = scope.is_none() && name.eq_ignore_ascii_case("arguments");
            for seg in path {
                match seg {
                    PathSegment::Field(f) => {
                        let key = emit_ctx::php_struct_key(f);
                        php.push_str(&format!(
                            "['{}']",
                            key.replace('\\', "\\\\").replace('\'', "\\'")
                        ));
                    }
                    PathSegment::Index(i) => {
                        if args_root {
                            // L-value into arguments[n]: resolve name at runtime via ordered bag.
                            if let Some(zero) = fold_cf_list_index(i) {
                                php = format!(
                                    "$arguments[\\Cf\\arg_name_at($arguments, {})]",
                                    zero + 1
                                );
                            } else {
                                let idx = emit_expr(i, file, diag);
                                php = format!("$arguments[\\Cf\\arg_name_at($arguments, {})]", idx);
                            }
                        } else {
                            php = emit_index_lvalue(&php, i, file, diag);
                        }
                    }
                }
            }
            php
        }
        other => emit_expr(other, file, diag),
    }
}

/// Property read: CF XML members → PHP DOM equivalents; else `$obj['field']` /
/// `$this->field` with transpile-time lowercase keys (no runtime case-fold).
fn emit_property_get(object: &str, field: &str) -> String {
    let key = emit_ctx::php_struct_key(field);
    let esc = key.replace('\\', "\\\\").replace('\'', "\\'");
    match key.as_str() {
        "xmlroot" => format!("\\Cf\\xml_root({})", object),
        "xmlname" => format!("\\Cf\\xml_name({})", object),
        "xmltext" => format!("\\Cf\\xml_text({})", object),
        "xmlvalue" => format!("\\Cf\\xml_value({})", object),
        "xmlattributes" => format!("\\Cf\\xml_attributes({})", object),
        "xmlchildren" => format!("\\Cf\\xml_children({})", object),
        _ if object == "$this" => format!("$this->{}", emit_ctx::php_ident(field)),
        _ => format!("{}['{}']", object, esc),
    }
}

/// Build `[...]` for `\\Cf\\apply($fn, …)` — positional list or named assoc bag.
fn emit_apply_args_bag(args: &[Argument], file: &str, diag: &mut DiagnosticCollector) -> String {
    if args.is_empty() {
        return "[]".into();
    }
    let has_named = args.iter().any(|a| matches!(a, Argument::Named { .. }));
    if !has_named {
        let parts: Vec<String> = args
            .iter()
            .map(|a| match a {
                Argument::Positional(e) => emit_expr(e, file, diag),
                Argument::Named { .. } => unreachable!(),
            })
            .collect();
        return format!("[{}]", parts.join(", "));
    }
    let mut parts = Vec::new();
    for a in args {
        match a {
            Argument::Named { name: n, value: v }
                if n.eq_ignore_ascii_case("argumentcollection") =>
            {
                parts.push(format!("...\\Cf\\arg_collection({})", emit_expr(v, file, diag)));
            }
            Argument::Named { name: n, value: v } => {
                let key = n.to_lowercase().replace('\\', "\\\\").replace('\'', "\\'");
                parts.push(format!("'{}' => {}", key, emit_expr(v, file, diag)));
            }
            Argument::Positional(e) => {
                // Rare mix: keep insertion order with numeric keys left to PHP.
                parts.push(emit_expr(e, file, diag));
            }
        }
    }
    format!("[{}]", parts.join(", "))
}

fn emit_closure(
    args: &[ArgumentDecl],
    body: &[Statement],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    let param_names: Vec<String> = args.iter().map(|a| crate::codegen::emit_ctx::php_ident(&a.name)).collect();
    let use_clause = closure_use_clause(body, &param_names);
    let plan = crate::codegen::udf_emit::plan_udf(
        args, body, file, diag, /* relax_required */ false, /* in_class */ false,
    );
    let mut w = crate::codegen::php_writer::PhpWriter::new(file, false);
    w.indent();
    crate::codegen::udf_emit::emit_prologue(&mut w, args, &plan, file, diag);
    for s in body {
        crate::codegen::tag_gen::emit_statement(s, &mut w, file, diag);
    }
    let (code, _) = w.finish();
    format!("function({}){} {{\n{} }}", plan.signature, use_clause, code)
}

/// `use (&$a, &$b)` clause for nested closures / nested FunctionDecls.
pub fn closure_use_clause(body: &[Statement], param_names: &[String]) -> String {
    let mut free = Vec::new();
    collect_free_vars_stmts(body, param_names, &mut free);
    free.sort();
    free.dedup();
    if free.is_empty() {
        String::new()
    } else {
        format!(
            " use ({})",
            free.iter()
                .map(|n| format!("&${}", n))
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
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
        } if scope.is_none() => {
            let n = name.to_lowercase();
            // Root of `data.value` / `data[1]` must be captured even when path is non-empty.
            if !bound.iter().any(|b| b == &n) && !out.iter().any(|b| b == &n) {
                out.push(n);
            }
            for seg in path {
                if let PathSegment::Index(i) = seg {
                    collect_free_vars_expr(i, bound, out);
                }
            }
        }
        Expression::BinaryOp { lhs, rhs, .. } => {
            collect_free_vars_expr(lhs, bound, out);
            collect_free_vars_expr(rhs, bound, out);
        }
        Expression::UnaryOp { expr, .. } => collect_free_vars_expr(expr, bound, out),
        Expression::FunctionCall { name, args, .. } => {
            // `callback(v)` inside a closure must capture `$callback` when it's a param.
            let n = name.to_lowercase();
            if !bound.iter().any(|b| b == &n)
                && crate::codegen::fn_map::map_function(name, &[]).is_none()
                && !crate::codegen::fn_map::is_known_unmapped_builtin(name)
            {
                out.push(n);
            }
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
                nested_bound.push(crate::codegen::emit_ctx::php_ident(&a.name));
            }
            collect_free_vars_stmts(body, &nested_bound, out);
        }
        Expression::StructLiteral { entries, .. } => {
            for (_, v) in entries {
                collect_free_vars_expr(v, bound, out);
            }
        }
        Expression::MethodCall { object, args, .. } => {
            collect_free_vars_expr(object, bound, out);
            for a in args {
                match a {
                    Argument::Positional(e) | Argument::Named { value: e, .. } => {
                        collect_free_vars_expr(e, bound, out);
                    }
                }
            }
        }
        Expression::Invoke { callee, args, .. } => {
            collect_free_vars_expr(callee, bound, out);
            for a in args {
                match a {
                    Argument::Positional(e) | Argument::Named { value: e, .. } => {
                        collect_free_vars_expr(e, bound, out);
                    }
                }
            }
        }
        _ => {}
    }
}

/// Fold a CF string-literal expression to PHP via the expression parser.
fn try_fold_cf_string_expr(
    expr: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Option<String> {
    match expr {
        Expression::StringLiteral { value, .. } => {
            let parsed = crate::parser::parse_expression_str(value, file)?;
            Some(emit_expr(&parsed, file, diag))
        }
        _ => None,
    }
}

fn string_literal_value(expr: &Expression) -> Option<&str> {
    match expr {
        Expression::StringLiteral { value, .. } => Some(value.as_str()),
        _ => None,
    }
}

/// At transpile time, rewrite `*.cfm` / `*.cfc` path strings to the converted `.php`
/// path (uses folder-convert include map when a .cfm/.cfc stem clash produced `.page.php`).
/// Also rewrites mid-string URL paths like `/index.cfm/site/foo` → `/index.php/site/foo`.
pub fn rewrite_cf_template_ext(value: &str) -> String {
    let lower = value.to_lowercase();
    if !lower.contains(".cfm") && !lower.contains(".cfc") {
        return value.to_string();
    }
    rewrite_cf_paths_in_text(value)
}

/// Rewrite every `.cfm`/`.cfc` path segment in markup or URL text (href, SES paths, etc.).
pub fn rewrite_cf_paths_in_text(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '.' {
            if let Some(ext_len) = cf_ext_len(&chars, i) {
                if cf_ext_boundary_ok(&chars, i, ext_len) {
                    let stem_start = cf_path_stem_start(&chars, i);
                    let token: String = chars[stem_start..i + ext_len].iter().collect();
                    out = chars[..stem_start].iter().collect();
                    out.push_str(&rewrite_one_cf_path(&token));
                    i += ext_len;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn cf_ext_len(chars: &[char], dot: usize) -> Option<usize> {
    let rest: String = chars[dot + 1..].iter().take(3).collect::<String>().to_lowercase();
    if rest.starts_with("cfm") {
        Some(4)
    } else if rest.starts_with("cfc") {
        Some(4)
    } else {
        None
    }
}

fn cf_ext_boundary_ok(chars: &[char], dot: usize, ext_len: usize) -> bool {
    // Need a filename char before the dot.
    if dot == 0 || !chars[dot - 1].is_ascii_alphanumeric() {
        return false;
    }
    let after = dot + ext_len;
    if after >= chars.len() {
        return true;
    }
    matches!(
        chars[after],
        '/' | '\\' | '?' | '#' | '"' | '\'' | ' ' | '\t' | '\n' | '\r' | '>' | '&' | ';'
    )
}

fn cf_path_stem_start(chars: &[char], dot: usize) -> usize {
    let mut s = dot;
    while s > 0 {
        let c = chars[s - 1];
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.' || c == '/' || c == '\\' || c == ':'
        {
            s -= 1;
            continue;
        }
        break;
    }
    s
}

fn rewrite_one_cf_path(value: &str) -> String {
    let lower = value.to_lowercase();
    if !(lower.ends_with(".cfm") || lower.ends_with(".cfc")) {
        return value.to_string();
    }
    if let Some(mapped) = emit_ctx::lookup_include(value) {
        if value.contains('/') || value.contains('\\') {
            let norm = value.replace('\\', "/");
            if let Some((prefix, _)) = norm.rsplit_once('/') {
                if let Some(file) = Path::new(&mapped).file_name() {
                    return format!("{}/{}", prefix, file.to_string_lossy());
                }
            }
        }
        if let Some(file) = Path::new(&mapped).file_name() {
            return file.to_string_lossy().into_owned();
        }
        return mapped;
    }
    format!("{}.php", &value[..value.len() - 4])
}

/// Prefer `$obj->method()` for anything that isn't a clear string/list member-fn receiver.
fn method_call_is_object_receiver(object: &Expression) -> bool {
    !matches!(
        object,
        Expression::StringLiteral { .. }
            | Expression::NumberLiteral { .. }
            | Expression::BoolLiteral { .. }
            | Expression::NullLiteral { .. }
            | Expression::ArrayLiteral { .. }
            | Expression::StructLiteral { .. }
            | Expression::Interpolated { .. }
    )
}

/// Static `createObject("component", "pkg.Foo")` / `createObject("Foo")` → `new \App\…`.
/// Dynamic names and non-component types fall through to `\Cf\create_object`.
fn try_fold_create_object(
    args: &[Argument],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Option<String> {
    let lit = |i: usize| positional_arg(args, i).and_then(string_literal_value);
    let (comp_path, ctor_start) = match args.len() {
        0 => return None,
        1 => {
            // createObject("pkg.Foo") — CF defaults type to component
            (lit(0)?, 1)
        }
        _ => {
            let type_s = lit(0)?;
            if !type_s.eq_ignore_ascii_case("component") {
                return None;
            }
            (lit(1)?, 2)
        }
    };
    // Same static-name guard as Expression::New
    if comp_path.is_empty()
        || !comp_path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '\\' || c == '/')
    {
        return None;
    }
    // Dotted paths often go through CF mappings (mura.IniFile → core/mura), so
    // App\mura\IniFile would be wrong — keep runtime create_object resolution.
    if comp_path.contains('.') || comp_path.contains('/') || comp_path.contains('\\') {
        return None;
    }
    let fqcn = emit_ctx::app_type_fqcn(comp_path, file);
    emit_ctx::cf_use("app");
    let mut ctor: Vec<String> = Vec::new();
    for i in ctor_start..args.len() {
        let e = positional_arg(args, i)?;
        ctor.push(emit_expr(e, file, diag));
    }
    // Silence unused if somehow empty path — already guarded
    let _ = comp_path;
    if ctor.is_empty() {
        Some(format!("new {}()", fqcn))
    } else {
        Some(format!("new {}({})", fqcn, ctor.join(", ")))
    }
}

fn positional_arg(args: &[Argument], i: usize) -> Option<&Expression> {
    match args.get(i) {
        Some(Argument::Positional(e)) => Some(e),
        Some(Argument::Named { value, .. }) => Some(value),
        None => None,
    }
}

/// `Evaluate("…")` with string literals → folded PHP; else `\Cf\evaluate(...)`.
fn emit_evaluate_call(
    args: &[Argument],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    let mut folded: Vec<String> = Vec::new();
    let mut all_ok = !args.is_empty();
    for a in args {
        let e = match a {
            Argument::Positional(e) | Argument::Named { value: e, .. } => e,
        };
        if let Some(php) = try_fold_cf_string_expr(e, file, diag) {
            folded.push(php);
        } else {
            all_ok = false;
            break;
        }
    }
    if all_ok && !folded.is_empty() {
        if folded.len() == 1 {
            return format!("({})", folded[0]);
        }
        // CF evaluates left→right; return rightmost (PHP comma operator).
        return format!("({})", folded.join(", "));
    }
    let php_args: Vec<String> = args
        .iter()
        .map(|a| match a {
            Argument::Positional(e) | Argument::Named { value: e, .. } => emit_expr(e, file, diag),
        })
        .collect();
    format!("\\Cf\\evaluate({})", php_args.join(", "))
}

/// `DE("…")` → delayed wrapper (runtime); literals stay as strings for `\Cf\de`.
fn emit_de_call(args: &[Argument], file: &str, diag: &mut DiagnosticCollector) -> String {
    let php = match positional_arg(args, 0) {
        Some(e) => emit_expr(e, file, diag),
        None => "''".to_string(),
    };
    format!("\\Cf\\de({})", php)
}

/// Detect `DE("literal")` / `de('literal')` and return the inner string expr.
fn de_string_literal(expr: &Expression) -> Option<&str> {
    match expr {
        Expression::FunctionCall { name, args, .. }
            if name.eq_ignore_ascii_case("de") =>
        {
            match positional_arg(args, 0) {
                Some(Expression::StringLiteral { value, .. }) => Some(value.as_str()),
                _ => None,
            }
        }
        _ => None,
    }
}

/// `IIF(c, DE("a"), DE("b"))` → `(cond ? folded_a : folded_b)`.
fn try_fold_iif_de(
    args: &[Argument],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Option<String> {
    if args.len() < 3 {
        return None;
    }
    let cond = positional_arg(args, 0)?;
    let t_expr = positional_arg(args, 1)?;
    let f_expr = positional_arg(args, 2)?;
    let t_src = de_string_literal(t_expr)?;
    let f_src = de_string_literal(f_expr)?;
    let t_ast = crate::parser::parse_expression_str(t_src, file)?;
    let f_ast = crate::parser::parse_expression_str(f_src, file)?;
    let cond_php = emit_expr(cond, file, diag);
    let t_php = emit_expr(&t_ast, file, diag);
    let f_php = emit_expr(&f_ast, file, diag);
    Some(format!("({} ? ({}) : ({}))", cond_php, t_php, f_php))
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
    fn arrow_function_emits_closure() {
        let php = gen_expr("x => x + 1");
        assert!(
            php.contains("function(") && php.contains("return"),
            "arrow should lower to closure, got:\n{php}"
        );
    }

    #[test]
    fn member_call_uses_member_dispatcher() {
        let php = gen_expr("\"hi\".len()");
        assert!(
            php.contains("Member::call") && php.contains("'len'"),
            "member call should use Member::call, got:\n{php}"
        );
    }

    #[test]
    fn catalogue_builtins_map_not_e003() {
        let php = gen_expr("directoryCopy(a, b)");
        assert!(
            php.contains("directory_copy") && !php.contains("UNMAPPED"),
            "directoryCopy should map, got:\n{php}"
        );
        let php2 = gen_expr("encryptBinary(a, b)");
        assert!(
            php2.contains("encrypt_binary") && !php2.contains("UNMAPPED"),
            "encryptBinary should map, got:\n{php2}"
        );
        // Unknown UDF names fall through to apply (not E003)
        let php3 = gen_expr("definitelyNotACfBuiltin_xyz(y)");
        assert!(
            php3.contains("apply") || php3.contains("definitelyNotACfBuiltin"),
            "expected UDF fallthrough, got:\n{php3}"
        );
    }

    #[test]
    fn create_object_static_component_folds_to_new() {
        let php = gen_expr(r#"createObject("component", "pkg.Greeter")"#);
        assert!(
            php.contains("$x = new \\App\\pkg\\Greeter();"),
            "static createObject should fold to new, got:\n{php}"
        );
        let php2 = gen_expr(r#"createObject("Counter")"#);
        assert!(
            php2.contains("$x = new ") && php2.contains("Counter();"),
            "single-arg createObject should fold to new, got:\n{php2}"
        );
        let php3 = gen_expr(r#"createObject("java", "java.lang.String")"#);
        assert!(
            php3.contains("$x = \\Cf\\create_object("),
            "java createObject should stay as factory, got:\n{php3}"
        );
    }

    #[test]
    fn literal_index_one_folds_to_php_zero() {
        let php = gen_expr("[10,20,30][1]");
        assert!(
            php.contains("[0]") && !php.contains("Access::get([10,20,30], 1)"),
            "expected folded [0] index, got:\n{php}"
        );
    }

    #[test]
    fn literal_index_three_folds_to_php_two() {
        let php = gen_expr("arr[3]");
        assert!(
            php.contains("$arr[2]") && !php.contains("Access::get($arr, 3)"),
            "expected arr[3] folded to $arr[2], got:\n{php}"
        );
    }

    #[test]
    fn dynamic_index_uses_access_get() {
        let php = gen_expr("arr[i]");
        // Full generate() may inline runtime that also mentions Access::get — assert the call site.
        assert!(
            php.contains("Access::get($arr, $i)") || php.contains("\\Cf\\Access::get($arr, $i)"),
            "dynamic index should use Access::get($arr, $i), got:\n{php}"
        );
        assert!(
            !php.contains("echo $arr[$i]") && !php.contains("$x = $arr[$i]"),
            "must not use raw PHP list indexing for dynamic CF indexes, got:\n{php}"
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

    #[test]
    fn evaluate_string_literal_folds_to_php() {
        let php = gen_expr(r#"evaluate("1 + 2")"#);
        assert!(
            php.contains("1") && php.contains("2") && php.contains('+'),
            "evaluate literal should fold to PHP arithmetic, got:\n{php}"
        );
        assert!(
            !php.contains("\\Cf\\evaluate"),
            "folded evaluate must not call runtime, got:\n{php}"
        );
    }

    #[test]
    fn evaluate_dynamic_uses_runtime() {
        let php = gen_expr("evaluate(dyn)");
        assert!(
            php.contains("\\Cf\\evaluate"),
            "dynamic evaluate should use runtime, got:\n{php}"
        );
    }

    #[test]
    fn iif_de_literals_fold_to_ternary() {
        let php = gen_expr(r#"iif(x GT 0, de("y + 1"), de("y - 1"))"#);
        assert!(
            php.contains('?') && php.contains(':'),
            "iif+de should become ternary, got:\n{php}"
        );
        assert!(
            !php.contains("\\Cf\\iif") && !php.contains("\\Cf\\de"),
            "folded iif+de must not call runtime iif/de, got:\n{php}"
        );
    }
}
