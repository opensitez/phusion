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
            if let Ok(n) = value.parse::<i64>() {
                // Keep noncanonical spellings like "01" for struct keys.
                if n >= 1 && *value == n.to_string() {
                    return Some(n - 1);
                }
            }
            None
        }
        _ => None,
    }
}

pub(super) fn argument_formal(index: &Expression) -> Option<String> {
    if let Some(zero_based) = fold_cf_list_index(index) {
        return emit_ctx::formal_at(zero_based as usize);
    }
    if let Expression::StringLiteral { value, .. } = index {
        if value == "$" || value.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return emit_ctx::formal_spelling(value);
        }
    }
    None
}

pub(super) fn is_bare_arguments(expr: &Expression) -> bool {
    let Expression::Variable { scope, name, path, .. } = expr else { return false };
    path.is_empty() && match scope {
        None => name.eq_ignore_ascii_case("arguments"),
        Some(scope) => scope.eq_ignore_ascii_case("arguments") && name.is_empty(),
    }
}

fn has_argument_collection(args: &[Argument]) -> bool {
    args.iter().any(|arg| matches!(arg,
        Argument::Named { name, .. } if name.eq_ignore_ascii_case("argumentcollection")))
}

fn emit_argument_index(index: &Expression, write: bool, file: &str, diag: &mut DiagnosticCollector) -> String {
    if let Some(formal) = argument_formal(index) {
        return format!("${formal}");
    }
    let key = emit_expr(index, file, diag);
    let scope = emit_ctx::arguments_scope_php();
    if write {
        format!("{scope}[\\Cf\\arg_name_at({scope}, {key})]")
    } else {
        format!("\\Cf\\arg_at({scope}, {key})")
    }
}

/// Use native string offsets for known names and let Cf distinguish list positions from numeric keys.
pub fn emit_index_get(
    container_php: &str,
    index: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    if matches!(container_php, "get_object_vars($this)"
        | "\\Cf\\Access::componentVariables($this, get_object_vars($this), get_class_methods($this))") {
        let key = emit_expr(index, file, diag);
        return format!("\\Cf\\Access::componentVariable($this, {key}, get_object_vars($this), get_class_methods($this))");
    }
    // CF `this["setX"]` / `this["set#property#"]` → method callable (not ArrayAccess on $this).
    if container_php == "$this"
        && (matches!(index, Expression::StringLiteral { .. }) || index_looks_like_string_key(index))
    {
        let i = if let Expression::StringLiteral { value, .. } = index {
            if let Some(property) = emit_ctx::declared_component_property(value) {
                return format!("$this->{property}");
            }
            format!(
                "'{}'",
                emit_ctx::current_component_method(value).unwrap_or_else(|| emit_ctx::php_ident(value))
                    .replace('\\', "\\\\")
                    .replace('\'', "\\'")
            )
        } else {
            emit_expr(index, file, diag)
        };
        return format!("\\Closure::fromCallable([$this, (string)({})])", i);
    }
    if let Expression::StringLiteral { value, .. } = index {
        if value.trim().parse::<i64>().is_ok() || emit_ctx::php_struct_key(value) != *value {
            return format!("\\Cf\\Access::get({}, {})", container_php, php_field_literal(value));
        }
        format!("{}[{}]", container_php, php_field_literal(value))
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

/// PHP key inside `[...]`: a literal name or a receiver-aware CF index.
pub fn emit_index_key_expr(
    container_php: &str,
    index: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    if let Expression::StringLiteral { value, .. } = index {
        if value.trim().parse::<i64>().is_ok() || emit_ctx::php_struct_key(value) != *value {
            return format!("\\Cf\\Access::key({} ?? null, {})", container_php, php_field_literal(value));
        }
        // `$` is a literal struct key (MasaScope); do not backslash-escape inside '...'.
        if value == "$" {
            return "'$'".to_string();
        }
        php_field_literal(value)
    } else {
        let i = emit_expr(index, file, diag);
        format!("\\Cf\\Access::key({} ?? null, {})", container_php, i)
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

pub fn emit_condition(expr: &Expression, file: &str, diag: &mut DiagnosticCollector) -> String {
    if let Expression::FunctionCall { name, args, .. } = expr {
        if matches!(name.to_ascii_lowercase().as_str(), "len" | "length")
            && is_unshadowed_builtin(name)
        {
            if let [Argument::Positional(value)] = args.as_slice() {
                if is_native_string(value) {
                    return format!("({} !== '')", emit_expr(value, file, diag));
                }
            }
        }
    }
    let php = emit_expr(expr, file, diag);
    match builtin_result(expr) {
        Some(BuiltinResult::Boolean) => return php,
        Some(BuiltinResult::Integer) => return format!("({php} !== 0)"),
        None => {}
    }
    match expr {
        Expression::BoolLiteral { .. } | Expression::NumberLiteral { .. }
        | Expression::UnaryOp { op: UnaryOperator::Not, .. }
        | Expression::BinaryOp {
            op: BinaryOperator::Eq | BinaryOperator::Neq | BinaryOperator::Is | BinaryOperator::IsNot
                | BinaryOperator::Identical | BinaryOperator::NotIdentical | BinaryOperator::Lt
                | BinaryOperator::Lte | BinaryOperator::Gt | BinaryOperator::Gte | BinaryOperator::And
                | BinaryOperator::Or | BinaryOperator::Xor | BinaryOperator::Eqv | BinaryOperator::Imp
                | BinaryOperator::Contains | BinaryOperator::NotContains,
            ..
        } => php,
        _ => format!("\\Cf\\Value::asBool({})", php),
    }
}

fn is_unshadowed_builtin(name: &str) -> bool {
    emit_ctx::lookup_udf(name).is_none()
        && super::page_functions::lookup(name).is_none()
        && emit_ctx::current_component_method(name).is_none()
        && !emit_ctx::is_formal(name)
        && !emit_ctx::is_local(name)
}

#[derive(Copy, Clone, PartialEq)]
enum BuiltinResult {
    Boolean,
    Integer,
}

fn builtin_result(expr: &Expression) -> Option<BuiltinResult> {
    let Expression::FunctionCall { name, .. } = expr else { return None; };
    let result = match name.to_ascii_lowercase().as_str() {
        "structkeyexists" | "structhaskey" | "isdefined" | "isvalid" | "isarray" | "isstruct"
        | "isobject" | "isnull" | "isquery" | "isnumeric" | "isboolean" | "fileexists"
        | "directoryexists" => BuiltinResult::Boolean,
        "len" | "length" | "arraylen" | "arraylength" | "listlen" | "listlength"
        | "find" | "findnocase" | "findoneof" | "listfind" | "listfindnocase" => BuiltinResult::Integer,
        _ => return None,
    };
    is_unshadowed_builtin(name).then_some(result)
}

fn is_numeric_literal_or_builtin(expr: &Expression) -> bool {
    matches!(expr, Expression::NumberLiteral { .. }) || builtin_result(expr) == Some(BuiltinResult::Integer)
}

fn is_native_string(expr: &Expression) -> bool {
    match expr {
        Expression::StringLiteral { .. } | Expression::Interpolated { .. }
        | Expression::BinaryOp { op: BinaryOperator::Concat, .. } => true,
        Expression::FunctionCall { name, args, .. } if is_unshadowed_builtin(name) => {
            match name.to_ascii_lowercase().as_str() {
                "getcontextroot" | "getbasetemplatepath" | "getcurrenttemplatepath" => args.is_empty(),
                "left" | "right" => args.len() == 2,
                "mid" => args.len() == 3,
                "trim" | "ltrim" | "rtrim" | "lcase" | "ucase" | "getdirectoryfrompath" => args.len() == 1,
                _ => false,
            }
        }
        _ => false,
    }
}

fn native_page_request_member(receiver: &Expression, method: &str) -> Option<&'static str> {
    let Expression::MethodCall { object, method: accessor, args, null_safe: false, .. } = receiver else {
        return None;
    };
    if !accessor.eq_ignore_ascii_case("getRequest") || !args.is_empty() {
        return None;
    }
    if !matches!(object.as_ref(), Expression::FunctionCall { name, args, .. }
        if name.eq_ignore_ascii_case("getPageContext") && args.is_empty() && is_unshadowed_builtin(name))
    {
        return None;
    }
    match method {
        "getrequesturi" => Some("((string) ($_SERVER['REQUEST_URI'] ?? ''))"),
        "getmethod" => Some("((string) ($_SERVER['REQUEST_METHOD'] ?? 'GET'))"),
        "getremoteaddr" => Some("((string) ($_SERVER['REMOTE_ADDR'] ?? '127.0.0.1'))"),
        "getcookies" => Some("($_COOKIE ?? [])"),
        _ => None,
    }
}

fn emit_array_values(elements: &[Expression], file: &str, diag: &mut DiagnosticCollector) -> String {
    let values: Vec<String> = elements.iter().map(|element| emit_expr(element, file, diag)).collect();
    format!("[{}]", values.join(", "))
}

fn emit_static_length(value: &Expression, string_length: bool, file: &str, diag: &mut DiagnosticCollector) -> Option<String> {
    match value {
        Expression::StringLiteral { value, .. } if string_length => {
            Some(rewrite_cf_template_ext(value).encode_utf16().count().to_string())
        }
        Expression::ArrayLiteral { elements, .. } if elements.is_empty() => Some("0".into()),
        Expression::ArrayLiteral { elements, .. } => Some(format!("count({})", emit_array_values(elements, file, diag))),
        _ => None,
    }
}

pub fn emit_string(expr: &Expression, file: &str, diag: &mut DiagnosticCollector) -> String {
    let php = emit_expr(expr, file, diag);
    if is_native_string(expr) || matches!(expr, Expression::NumberLiteral { .. }) {
        php
    } else {
        format!("\\Cf\\Value::string({})", php)
    }
}

/// Convert an `Expression` AST node to a PHP expression string.
pub(super) fn emit_set_variable(name: &str, value: &str) -> String {
    let slot = if emit_ctx::in_class() && !emit_ctx::in_static_method() {
        concat!(", function &($name, $private) { return $this->{",
            "\\Cf\\component_slot_name($this, $name, get_object_vars($this), $private)}; }")
    } else {
        ""
    };
    format!("\\Cf\\set_variable({name}, {value}{slot})")
}

pub fn emit_expr(expr: &Expression, file: &str, diag: &mut DiagnosticCollector) -> String {
    emit_access_expr(expr, false, file, diag)
}

/// An XML member in an access chain signals a possible transition from a struct
/// to a DOM node. Ordinary offset expressions stay PHP offsets.
fn emit_access_expr(
    expr: &Expression,
    xml_chain: bool,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    match expr {
        Expression::StringLiteral { value, .. } => {
            // Component filenames are also metadata and directory-filter values.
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
            if emit_ctx::in_class() && !emit_ctx::in_static_method() && scope.is_none()
                && name.eq_ignore_ascii_case("variables") && path.is_empty() {
                return "\\Cf\\Access::componentVariables($this, get_object_vars($this), get_class_methods($this))".to_owned();
            }
            let xml_chain = xml_chain || path.iter().any(|part| {
                matches!(part, PathSegment::Field(field) if xml_member_helper(field).is_some())
            });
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
                                    php = format!("$this->{}", emit_ctx::current_component_property(f));
                                } else {
                                    php = emit_property_get(&php, f, loc, xml_chain);
                                }
                            }
                            PathSegment::Index(i) => {
                                php = emit_chain_index(&php, i, xml_chain, file, diag);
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
                                    php = emit_property_get(&php, ff, loc, xml_chain);
                                }
                                PathSegment::Index(i) => {
                                    php = emit_chain_index(&php, i, xml_chain, file, diag);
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
                let args_scope = emit_ctx::arguments_scope_php();
                let mut php = args_scope.clone();
                for seg in path {
                    match seg {
                        PathSegment::Field(f) => {
                            if php == args_scope {
                                if let Some(sp) = emit_ctx::formal_spelling(f) {
                                    php = format!("${}", sp);
                                    continue;
                                }
                            }
                            php = emit_property_get(&php, f, loc, xml_chain && php != args_scope);
                        }
                        PathSegment::Index(i) if php == args_scope =>
                            php = emit_argument_index(i, false, file, diag),
                        PathSegment::Index(i) => php = emit_chain_index(&php, i, xml_chain, file, diag),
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
            let component_lookup = matches!(scope_str.to_ascii_lowercase().as_str(), "this" | "variables")
                || (scope.is_none() && !emit_ctx::is_local(name) && emit_ctx::formal_spelling(name).is_none());
            if emit_ctx::in_class() && component_lookup && path.is_empty()
                && emit_ctx::declared_component_property(name).is_none()
            {
                if let Some(method) = emit_ctx::current_component_method(name) {
                    let callable = if emit_ctx::current_component_exports_method(name) {
                        format!("$this->__cfMethodValue_{method}()")
                    } else {
                        format!("$this->{method}(...)")
                    };
                    let field = emit_ctx::current_component_property(name);
                    return format!("($this->{field} ?? {callable})");
                }
            }
            let mut php = scope_map::map_scope(scope_str, name, file, loc.start_line, loc.start_col, diag);
            let key = name.to_ascii_lowercase();
            if scope.is_none()
                && !scope_map::is_scope_root(&key)
                && !(emit_ctx::in_function()
                    && (emit_ctx::formal_spelling(name).is_some() || emit_ctx::local_spelling(name).is_some()))
            {
                php = emit_ctx::query_variable(&key, php);
            }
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
                                "\\Cf\\Access::columnAt({}, '{}', {}{})",
                                php,
                                f.replace('\\', "\\\\").replace('\'', "\\'"),
                                row,
                                preserve_key_case_argument(loc)
                            );
                            i += 2;
                            continue;
                        }
                    }
                    PathSegment::Field(f) => {
                        php = emit_property_get(&php, f, loc, xml_chain);
                    }
                    PathSegment::Index(idx) => {
                        php = emit_chain_index(&php, idx, xml_chain, file, diag);
                    }
                }
                i += 1;
            }
            if scope_str.eq_ignore_ascii_case("cookie") && path.is_empty() {
                return format!("({} ?? '')", php);
            }
            php
        }

        Expression::BinaryOp { op, lhs, rhs, .. } => {
            let emit_operand = match op {
                BinaryOperator::Concat => emit_string,
                BinaryOperator::And | BinaryOperator::Or | BinaryOperator::Xor
                | BinaryOperator::Eqv | BinaryOperator::Imp => emit_condition,
                _ => emit_expr,
            };
            let l = if *op == BinaryOperator::Assign {
                emit_lvalue(lhs, file, diag)
            } else {
                emit_operand(lhs, file, diag)
            };
            let r = emit_operand(rhs, file, diag);
            if is_numeric_literal_or_builtin(lhs) && is_numeric_literal_or_builtin(rhs) {
                let relation = match op {
                    BinaryOperator::Eq | BinaryOperator::Is => Some("=="),
                    BinaryOperator::Neq | BinaryOperator::IsNot => Some("!="),
                    BinaryOperator::Lt => Some("<"),
                    BinaryOperator::Lte => Some("<="),
                    BinaryOperator::Gt => Some(">"),
                    BinaryOperator::Gte => Some(">="),
                    _ => None,
                };
                if let Some(relation) = relation {
                    return format!("({} {} {})", l, relation, r);
                }
            }
            match op {
                BinaryOperator::Assign => format!("({} = {})", l, r),
                // CF coerces DateTime in arithmetic to a numeric; PHP cannot
                // do `new DateTime() + 0`. Route through cf_add/cf_sub.
                BinaryOperator::Add => format!("\\Cf\\cf_add({}, {})", l, r),
                BinaryOperator::Sub => format!("\\Cf\\cf_sub({}, {})", l, r),
                BinaryOperator::Mul => format!("({} * {})", l, r),
                BinaryOperator::Div => format!(
                    "(function($a,$b){{ if ((float)$b == 0.0) throw new \\Cf\\ExpressionException('Division by zero'); return $a / $b; }})({}, {})",
                    l, r
                ),
                BinaryOperator::IntDiv => format!("intdiv({}, {})", l, r),
                BinaryOperator::Mod => format!("({} % {})", l, r),
                BinaryOperator::Pow => format!("({} ** {})", l, r),
                BinaryOperator::Concat => format!("({} . {})", l, r),
                BinaryOperator::Eq | BinaryOperator::Is => format!("\\Cf\\Value::equals({}, {})", l, r),
                BinaryOperator::Neq | BinaryOperator::IsNot => format!("!\\Cf\\Value::equals({}, {})", l, r),
                BinaryOperator::Lt | BinaryOperator::Lte | BinaryOperator::Gt | BinaryOperator::Gte => {
                    let relation = match op {
                        BinaryOperator::Lt => "<",
                        BinaryOperator::Lte => "<=",
                        BinaryOperator::Gt => ">",
                        _ => ">=",
                    };
                    format!("(\\Cf\\Value::compare({}, {}) {} 0)", l, r, relation)
                }
                BinaryOperator::And => format!("({} && {})", l, r),
                BinaryOperator::Or => format!("({} || {})", l, r),
                BinaryOperator::Xor => format!("({} xor {})", l, r),
                BinaryOperator::Eqv => format!("((!{}) === (!{}))", l, r),
                BinaryOperator::Imp => format!("((!{}) || ({}))", l, r),
                BinaryOperator::Elvis => format!("({} ?? {})", l, r),
                BinaryOperator::Identical => format!("({} === {})", l, r),
                BinaryOperator::NotIdentical => format!("({} !== {})", l, r),
                BinaryOperator::Contains => format!("\\Cf\\Value::contains({}, {})", l, r),
                BinaryOperator::NotContains => {
                    format!("!\\Cf\\Value::contains({}, {})", l, r)
                }
            }
        }

        Expression::UnaryOp { op, expr, .. } => match op {
            UnaryOperator::Neg => format!("(-{})", emit_expr(expr, file, diag)),
            UnaryOperator::Pos => format!("(+{})", emit_expr(expr, file, diag)),
            UnaryOperator::Not => format!("(!{})", emit_condition(expr, file, diag)),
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
            if !emit_ctx::in_class() {
                if let Some(function) = super::page_functions::lookup(name) {
                    if let Some(local) = emit_ctx::formal_spelling(name).or_else(|| emit_ctx::local_spelling(name)) {
                        let fallback = function.callable();
                        let arguments = emit_apply_args_bag(args, file, diag);
                        return format!("\\Cf\\apply(is_callable(${local}) ? ${local} : {fallback}, {arguments})");
                    }
                    if let Some(direct) = function.direct_call(args, file, diag) {
                        return direct;
                    }
                    let callable = function.callable();
                    let arguments = emit_apply_args_bag(args, file, diag);
                    return format!("\\Cf\\apply({callable}, {arguments})");
                }
            }
            // valueList(q.col[, delim]) / quotedValueList(q.col) — rewrite column ref.
            let upper_name = name.to_uppercase();
            if matches!(upper_name.as_str(), "ARRAYISEMPTY" | "ISARRAY" | "SERIALIZEJSON")
                && is_unshadowed_builtin(name)
            {
                if let [Argument::Positional(Expression::ArrayLiteral { elements, .. })] = args.as_slice() {
                    let items = emit_array_values(elements, file, diag);
                    return fn_map::map_function(name, &[items]).unwrap();
                }
            }
            if matches!(upper_name.as_str(), "LEN" | "LENGTH" | "ARRAYLEN" | "ARRAYLENGTH" | "GETDIRECTORYFROMPATH")
                && is_unshadowed_builtin(name)
            {
                if let [Argument::Positional(value)] = args.as_slice() {
                    if matches!(upper_name.as_str(), "LEN" | "LENGTH" | "ARRAYLEN" | "ARRAYLENGTH") {
                        let string_length = matches!(upper_name.as_str(), "LEN" | "LENGTH");
                        if let Some(length) = emit_static_length(value, string_length, file, diag) {
                            return length;
                        }
                    }
                    if upper_name == "GETDIRECTORYFROMPATH" {
                        if let Some(path) = string_literal_value(value) {
                            let path = rewrite_cf_template_ext(path);
                            return path.rfind(['/', '\\']).map_or_else(
                                || "\\DIRECTORY_SEPARATOR".to_string(),
                                |separator| php_field_literal(&path[..=separator]),
                            );
                        }
                    }
                }
            }
            if matches!(upper_name.as_str(), "STRUCTKEYEXISTS" | "STRUCTHASKEY")
                && (emit_ctx::in_class() || !emit_ctx::in_function()) && is_unshadowed_builtin(name)
            {
                if let [
                    Argument::Positional(Expression::Variable { scope: None, name, path, .. }),
                    Argument::Positional(key),
                ] = args.as_slice() {
                    if path.is_empty() && name.eq_ignore_ascii_case("variables") {
                        if emit_ctx::in_class() {
                            let key = emit_expr(key, file, diag);
                            return format!("\\Cf\\component_scope_key_exists(get_object_vars($this), get_class_methods($this), {key})");
                        }
                        let key = match key {
                            Expression::StringLiteral { value, .. } => php_field_literal(&value.to_lowercase()),
                            _ => format!("strtolower((string) ({}))", emit_expr(key, file, diag)),
                        };
                        return format!("array_key_exists({key}, get_defined_vars())");
                    }
                }
            }
            if upper_name == "STRUCTDELETE" && emit_ctx::in_class() && is_unshadowed_builtin(name) {
                if let [Argument::Positional(Expression::Variable { scope: None, name, path, .. }), rest @ ..] = args.as_slice() {
                    if path.is_empty() && name.eq_ignore_ascii_case("variables") && matches!(rest.len(), 1 | 2) {
                        let rest = emit_native_call_args(rest, file, diag);
                        return format!("\\Cf\\component_scope_delete($this, {rest})");
                    }
                }
            }
            if upper_name == "HASH" && emit_ctx::lookup_udf(name).is_none()
                && emit_ctx::current_component_method(name).is_none()
            {
                if let [Argument::Positional(value)] = args.as_slice() {
                    if is_native_string(value) {
                        return format!("md5({})", emit_expr(value, file, diag));
                    }
                }
            }
            if upper_name == "ISDEFINED" && emit_ctx::in_class() && emit_ctx::lookup_udf(name).is_none() {
                if let [Argument::Positional(Expression::StringLiteral { value, .. })] = args.as_slice() {
                    if let Some((scope, path)) = value.split_once('.') {
                        let component_scope = scope.eq_ignore_ascii_case("variables") || scope.eq_ignore_ascii_case("this");
                        if component_scope && path.split('.').all(|segment| {
                            !segment.is_empty() && segment.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
                        }) {
                            if let Some(target @ Expression::Variable { .. }) = crate::parser::parse_expression_str(value, file) {
                                return format!("isset({})", emit_lvalue(&target, file, diag));
                            }
                        }
                    }
                }
            }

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
            if upper_name == "EVALUATE" && emit_ctx::lookup_udf(name).is_none() {
                return emit_evaluate_call(args, file, diag);
            }
            if upper_name == "DE" && emit_ctx::lookup_udf(name).is_none() {
                return emit_de_call(args, file, diag);
            }
            if upper_name == "IIF" && emit_ctx::lookup_udf(name).is_none() {
                if let Some(folded) = try_fold_iif(args, file, diag) {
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

            // CF argumentCollection uses PHP named unpacking with normalized keys.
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

            if is_unshadowed_builtin(name)
                && matches!(upper_name.as_str(), "STRUCTCLEAR" | "STRUCTAPPEND")
                && matches!(args.first(), Some(Argument::Positional(
                    Expression::FunctionCall { .. } | Expression::MethodCall { .. }
                    | Expression::New { .. } | Expression::StructLiteral { .. }
                )))
            {
                let mut mapped_args = mapped_args;
                let receiver = std::mem::replace(&mut mapped_args[0], "$__cf_collection".to_owned());
                let mut params = vec!["$__cf_collection".to_owned()];
                let mut values = vec![receiver];
                for (index, value) in mapped_args.iter_mut().enumerate().skip(1) {
                    let param = format!("$__cf_arg_{index}");
                    values.push(std::mem::replace(value, param.clone()));
                    params.push(param);
                }
                let call = fn_map::map_function(name, &mapped_args).unwrap();
                return format!("(static fn({}) => {call})({})", params.join(", "), values.join(", "));
            }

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
                let m = emit_ctx::current_component_method(name).unwrap_or_else(|| emit_ctx::php_ident(name));
                let call_args = emit_native_call_args(args, file, diag);
                // CF `var tempFunc = this["setX"]; tempFunc(args)` — local callable, not $this->tempfunc().
                if emit_ctx::is_local(&m)
                    || emit_ctx::is_formal(&m)
                    || emit_ctx::local_spelling(name).is_some()
                {
                    let sp = emit_ctx::formal_spelling(name)
                        .or_else(|| emit_ctx::local_spelling(name))
                        .unwrap_or(m);
                    format!("${}({})", sp, call_args)
                } else if emit_ctx::in_static_method() {
                    if has_argument_collection(args) {
                        format!("\\Cf\\apply(self::{m}(...), {})", emit_apply_args_bag(args, file, diag))
                    } else {
                        format!("self::{m}({call_args})")
                    }
                } else if has_argument_collection(args) {
                    format!("\\Cf\\apply($this->{m}(...), {})", emit_apply_args_bag(args, file, diag))
                } else {
                    format!("$this->{}({})", m, call_args)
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

        Expression::StaticMethodCall { class_name, method, args, .. } => {
            let class = static_access_class(class_name, file);
            let method = emit_ctx::component_method(&class, method)
                .unwrap_or_else(|| emit_ctx::php_declared_ident(method));
            format!("{class}::{method}({})", emit_native_call_args(args, file, diag))
        }
        Expression::StaticFieldAccess { class_name, field, .. } => {
            let class = static_access_class(class_name, file);
            let field = php_field_literal(&emit_ctx::php_ident(field));
            format!("\\Cf\\read_component_static({class}::class, {field})")
        }

        Expression::MethodCall { object, method, args, null_safe, .. } => {
            let method_key = emit_ctx::php_ident(method);
            if let Expression::Variable { scope: None, name, path, .. } = object.as_ref() {
                if path.is_empty() && name.eq_ignore_ascii_case("variables") && emit_ctx::in_class() {
                    let declared = emit_ctx::current_component_method(method);
                    if declared.is_some() || method_call_is_object_receiver(object, &method_key) {
                        let method = declared.unwrap_or_else(|| emit_ctx::php_declared_ident(method));
                        return format!("$this->{method}({})", emit_native_call_args(args, file, diag));
                    }
                }
                if path.is_empty() && matches!(name.to_ascii_lowercase().as_str(), "arguments" | "local") {
                    let scope = emit_expr(object, file, diag);
                    let key = php_field_literal(&method.to_ascii_lowercase());
                    let bag = emit_apply_args_bag(args, file, diag);
                    return format!("\\Cf\\Member::callWithArgs({scope}, {key}, {bag})");
                }
            }
            if !null_safe && args.is_empty() {
                if let Some(native) = native_page_request_member(object, &method_key) {
                    return native.to_string();
                }
                if matches!(method_key.as_str(), "len" | "length") {
                    if let Some(length) = emit_static_length(object, true, file, diag) {
                        return length;
                    }
                    if is_native_string(object) {
                        return format!("\\Cf\\len({})", emit_expr(object, file, diag));
                    }
                }
            }
            let resolved = exact_component_receiver(object, file)
                .and_then(|class| emit_ctx::linked_instance_method(&class, method));
            let linked_method = match object.as_ref() {
                Expression::Variable { scope: None, name, path, .. }
                    if path.is_empty() && name.eq_ignore_ascii_case("this") => emit_ctx::current_component_method(method),
                Expression::New { class_name, dynamic_name: None, .. } => {
                    let class = emit_ctx::app_type_fqcn(class_name, file);
                    emit_ctx::component_method(&class, method)
                }
                _ => None,
            };
            let obj = emit_expr(object, file, diag);
            let obj = if obj.starts_with("new ") { format!("({})", obj) } else { obj };
            if !null_safe && method_key == "split" && is_native_string(object)
                && matches!(args.as_slice(), [Argument::Positional(_)] | [Argument::Positional(_), Argument::Positional(_)])
            {
                return format!("\\Cf\\java_string_split({obj}, {})", emit_native_call_args(args, file, diag));
            }
            // Lucee evaluates argument expressions even on a null receiver.
            if let Some(resolved) = resolved.filter(|_| !*null_safe || args.is_empty()) {
                if let Some(arguments) = resolved.signature.bind(args, file, diag) {
                    let operator = if *null_safe { "?->" } else { "->" };
                    return format!("{obj}{operator}{}({arguments})", resolved.name);
                }
                // A computed collection or an unproven coercion still requires CF binding.
                let bag = emit_apply_args_bag(args, file, diag);
                let dispatch = if *null_safe { "callSafely" } else { "callWithArgs" };
                return format!("\\Cf\\Member::{dispatch}({obj}, '{}', {bag})", resolved.name);
            }
            if !null_safe && args.is_empty() {
                let native = match object.as_ref() {
                    Expression::StringLiteral { .. } | Expression::Interpolated { .. } => {
                        match method_key.as_str() {
                            "trim" => Some("trim"),
                            "ltrim" => Some("ltrim"),
                            "rtrim" => Some("rtrim"),
                            "lcase" => Some("strtolower"),
                            "ucase" => Some("strtoupper"),
                            _ => None,
                        }
                    }
                    Expression::ArrayLiteral { .. } | Expression::StructLiteral { .. }
                        if matches!(method_key.as_str(), "len" | "count") => Some("count"),
                    _ => None,
                };
                if let Some(native) = native {
                    return format!("{}({})", native, obj);
                }
            }
            let native_receiver = method_call_is_object_receiver(object, &method_key);
            // `super.method(args)` inside a CFC → PHP `parent::method(args)`.
            if let Expression::Variable { scope: None, name, path, .. } = object.as_ref() {
                if path.is_empty() && name.eq_ignore_ascii_case("super") && emit_ctx::in_class() {
                    let target = emit_ctx::parent_component_method(method)
                        .unwrap_or_else(|| emit_ctx::php_declared_ident(method));
                    return if has_argument_collection(args) {
                        format!("\\Cf\\apply(parent::{target}(...), {})", emit_apply_args_bag(args, file, diag))
                    } else {
                        format!("parent::{target}({})", emit_native_call_args(args, file, diag))
                    };
                }
            }
            // CFC/PHP objects → `$obj->method()`. String/array member fns still need Member::call.
            if *null_safe && !args.is_empty() && obj != "$this" {
                let bag = emit_apply_args_bag(args, file, diag);
                let method = method.replace('\\', "\\\\").replace('\'', "\\'");
                return format!("\\Cf\\Member::callSafely({} ?? null, '{}', {})", obj, method, bag);
            }
            if native_receiver {
                if has_argument_collection(args) {
                    let bag = emit_apply_args_bag(args, file, diag);
                    let method_name = linked_method.unwrap_or_else(|| emit_ctx::php_declared_ident(method));
                    if obj == "$this" {
                        return format!("\\Cf\\apply($this->{method_name}(...), {bag})");
                    }
                    return format!("\\Cf\\Member::callWithArgs({obj}, {}, {bag})", php_field_literal(&method_name));
                }
                let (receiver, operator) = if *null_safe {
                    (format!("({} ?? null)", obj), "?->")
                } else {
                    (obj, "->")
                };
                let method = linked_method.unwrap_or_else(|| emit_ctx::php_declared_ident(method));
                let args = emit_native_call_args(args, file, diag);
                format!("{receiver}{operator}{method}({args})")
            } else {
                let method_lit = method.replace('\\', "\\\\").replace('\'', "\\'");
                if *null_safe {
                    format!("\\Cf\\Member::callSafely({} ?? null, '{}', [])", obj, method_lit)
                } else if args.iter().any(|arg| matches!(arg, Argument::Named { .. })) {
                    let args = emit_apply_args_bag(args, file, diag);
                    format!("\\Cf\\Member::callWithArgs({obj}, '{method_lit}', {args})")
                } else {
                    let args = if args.is_empty() { String::new() } else {
                        format!(", {}", emit_native_call_args(args, file, diag))
                    };
                    format!("\\Cf\\Member::call({}, '{}'{})", obj, method_lit, args)
                }
            }
        }

        Expression::Invoke { callee, args, .. } => {
            let c = emit_expr(callee, file, diag);
            let bag = emit_apply_args_bag(args, file, diag);
            format!("\\Cf\\apply(({}), {})", c, bag)
        }

        Expression::FieldAccess { object, field, null_safe, loc } => {
            let xml_chain = xml_chain || xml_member_helper(field).is_some();
            if let Expression::New { class_name, dynamic_name: None, args, .. } = object.as_ref() {
                let class = emit_ctx::app_type_fqcn(class_name, file);
                if !args.is_empty() || emit_ctx::can_construct_without_init(&class) {
                    if let Some(property) = emit_ctx::component_property(&class, field) {
                        let receiver = emit_expr(object, file, diag);
                        return format!("({receiver})->{property}");
                    }
                }
            }
            if !null_safe && is_xml_constructor(object) {
                let receiver = emit_expr(object, file, diag);
                if let Some(helper) = xml_member_helper(field) {
                    return format!("\\Cf\\{helper}({receiver})");
                }
                return format!("\\Cf\\xml_child({receiver}, {})", php_field_literal(field));
            }
            let obj = emit_access_expr(object, xml_chain, file, diag);
            if *null_safe {
                let tmp = emit_ctx::next_loop_tmp("$__cf_receiver");
                format!("(({} = ({} ?? null)) === null ? null : {})",
                    tmp, obj, emit_property_get(&tmp, field, loc, xml_chain))
            } else {
                emit_property_get(&obj, field, loc, xml_chain)
            }
        }

        Expression::Subscript { base, index, .. } => {
            // `arguments[n]` / `arguments[name]` → arg_at (1-based or named bag).
            if is_bare_arguments(base) {
                return emit_argument_index(index, false, file, diag);
            }
            // `q.col[row]` — FieldAccess then subscript (query column cell).
            if let Expression::FieldAccess { object, field, null_safe: false, loc: field_loc } = base.as_ref() {
                let obj = emit_access_expr(object, xml_chain || xml_member_helper(field).is_some(), file, diag);
                let idx = if let Some(zero) = fold_cf_list_index(index) {
                    (zero + 1).to_string()
                } else {
                    emit_expr(index, file, diag)
                };
                return format!(
                    "\\Cf\\Access::columnAt({}, '{}', {}{})",
                    obj,
                    field.replace('\\', "\\\\").replace('\'', "\\'"),
                    idx,
                    preserve_key_case_argument(field_loc)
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
                        emit_access_expr(
                            &Expression::Variable {
                                scope: scope.clone(),
                                name: name.clone(),
                                path: path[..path.len() - 1].to_vec(),
                                loc: vloc.clone(),
                            },
                            xml_chain || xml_member_helper(f).is_some(),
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
                        "\\Cf\\Access::columnAt({}, '{}', {}{})",
                        obj,
                        f.replace('\\', "\\\\").replace('\'', "\\'"),
                        idx,
                        preserve_key_case_argument(vloc)
                    );
                }
            }
            if let Expression::ArrayLiteral { elements, .. } = base.as_ref() {
                if let Some(index) = fold_cf_list_index(index).filter(|i| *i < elements.len() as i64) {
                    let array = emit_array_values(elements, file, diag);
                    return format!("{array}[{index}]");
                }
            }
            let b = emit_access_expr(base, xml_chain, file, diag);
            emit_chain_index(&b, index, xml_chain, file, diag)
        }

        Expression::ArrayLiteral { elements, .. } => {
            if elements.is_empty() {
                "\\Cf\\array_value()".to_string()
            } else {
                format!("\\Cf\\array_value({})", emit_array_values(elements, file, diag))
            }
        }

        Expression::StructLiteral { entries, .. } => {
            // Preserve the distinction between empty CF structs and lists.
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
            let c = emit_condition(cond, file, diag);
            let t = emit_expr(then_expr, file, diag);
            let e = emit_expr(else_expr, file, diag);
            format!("({} ? {} : {})", c, t, e)
        }

        Expression::Interpolated { parts, .. } => {
            if parts.is_empty() {
                return "\"\"".to_string();
            }
            let preserve_path = match parts.first() {
                Some(InterpolatedPart::Expr(_)) => true,
                Some(InterpolatedPart::Literal(value)) => is_absolute_http_url(value),
                None => false,
            };
            let segments: Vec<String> = parts
                .iter()
                .map(|part| match part {
                    InterpolatedPart::Literal(s) => {
                        let s = if preserve_path { s.clone() } else { rewrite_cf_template_ext(s) };
                        let escaped = s
                            .replace('\\', "\\\\")
                            .replace('"', "\\\"")
                            .replace('$', "\\$");
                        format!("\"{}\"", escaped)
                    }
                    InterpolatedPart::Expr(e) => emit_string(e, file, diag),
                })
                .collect();
            if segments.len() == 1 {
                segments.into_iter().next().unwrap()
            } else {
                format!("({})", segments.join(" . "))
            }
        }

        Expression::New { class_name, dynamic_name, args, .. } => {
            if let Some(name) = dynamic_name {
                let class = emit_expr(name, file, diag);
                return emit_dynamic_new(&class, args, file, diag);
            }
            let joined = emit_native_call_args(args, file, diag);
            if class_name.eq_ignore_ascii_case("query")
                && !emit_ctx::is_indexed_component(&emit_ctx::app_type_fqcn(class_name, file))
                && !Path::new(file).with_file_name("Query.cfc").is_file()
            {
                return format!("new \\Cf\\QueryCommand({})", joined);
            }
            // Static dotted/bare names → idiomatic `new \App\…` (autoload loads the CFC).
            // Dynamic names still go through create_object.
            let is_static_name = !class_name.is_empty()
                && class_name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '\\' || c == '/');
            if is_static_name {
                let fqcn = crate::codegen::emit_ctx::app_type_fqcn(class_name, file);
                emit_ctx::cf_use("app");
                if joined.is_empty() && !emit_ctx::can_construct_without_init(&fqcn) {
                    emit_ctx::cf_use("date");
                    format!("\\Cf\\initialize_component(new {}())", fqcn)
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
        } => emit_ctx::without_current_component(|| emit_inline_component(
            extends.as_deref(),
            implements,
            properties,
            init_body,
            functions,
            static_body,
            file,
            diag,
        )),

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
        let default_str = p
            .default
            .as_ref()
            .map(|d| format!(" = {}", emit_expr(d, file, diag)))
            .unwrap_or_default();
        w.writeln(
            &format!(
                "public mixed ${}{};",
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

fn static_access_class(class_name: &str, file: &str) -> String {
    match class_name.to_ascii_lowercase().as_str() {
        "static" if emit_ctx::in_class() => "static".to_owned(),
        "super" if emit_ctx::in_class() => "parent".to_owned(),
        _ => emit_ctx::app_type_fqcn(class_name, file),
    }
}

/// L-value form for ++/-- and assignments into subscripts (not `\\Cf\\Access::get(...)` / `\\Cf\\Access::property(...)`).
fn emit_lvalue(expr: &Expression, file: &str, diag: &mut DiagnosticCollector) -> String {
    match expr {
        Expression::Subscript { base, index, .. } => {
            if is_bare_arguments(base) {
                return emit_argument_index(index, true, file, diag);
            }
            let b = emit_lvalue(base, file, diag);
            emit_index_lvalue(&b, index, file, diag)
        }
        Expression::FieldAccess { object, field, loc, .. } => {
            let obj = emit_lvalue(object, file, diag);
            if obj == "$this" {
                format!("$this->{}", emit_ctx::current_component_property(field))
            } else {
                emit_dot_lvalue(&obj, field, loc)
            }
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
                scope_map::map_scope_lvalue(scope_str, name, file, loc.start_line, loc.start_col, diag);
            // Bare `variables.x…` lvalues → `$x…` / `$this->x` (no variables bag).
            if scope.is_none() && name.eq_ignore_ascii_case("variables") && !path.is_empty() {
                if emit_ctx::in_class() {
                    // First field is the property; deeper path uses ArrayAccess spelling.
                    if let PathSegment::Field(f) = &path[0] {
                        php = format!("$this->{}", emit_ctx::current_component_property(f));
                        for seg in &path[1..] {
                            match seg {
                                PathSegment::Field(ff) => {
                                    php = emit_dot_lvalue(&php, ff, loc);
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
                                php = emit_dot_lvalue(&php, ff, loc);
                            }
                            PathSegment::Index(i) => {
                                php = emit_index_lvalue(&php, i, file, diag);
                            }
                        }
                    }
                    return php;
                }
            } else if scope.is_none() && name.eq_ignore_ascii_case("arguments") {
                php = emit_ctx::arguments_scope_php();
            }
            let args_root = scope.is_none() && name.eq_ignore_ascii_case("arguments");
            let args_scope = if args_root { emit_ctx::arguments_scope_php() } else { String::new() };
            for seg in path {
                match seg {
                    PathSegment::Field(f) if args_root && php == args_scope
                        && emit_ctx::is_formal(f) =>
                        php = format!("${}", emit_ctx::formal_spelling(f).unwrap()),
                    PathSegment::Field(f) => {
                        php = emit_dot_lvalue(&php, f, loc);
                    }
                    PathSegment::Index(i) if args_root && php == args_scope =>
                        php = emit_argument_index(i, true, file, diag),
                    PathSegment::Index(i) => php = emit_index_lvalue(&php, i, file, diag),
                }
            }
            php
        }
        Expression::Variable { scope, name, loc, .. } => scope_map::map_scope_lvalue(
            scope.as_deref().unwrap_or(""), name, file, loc.start_line, loc.start_col, diag,
        ),
        other => emit_expr(other, file, diag),
    }
}

fn is_xml_constructor(expr: &Expression) -> bool {
    if let Expression::FunctionCall { name, .. } = expr {
        return matches!(name.to_ascii_lowercase().as_str(), "xmlparse" | "xmlnew")
            && emit_ctx::lookup_udf(name).is_none()
            && super::page_functions::lookup(name).is_none()
            && emit_ctx::current_component_method(name).is_none();
    }
    false
}

fn xml_member_helper(field: &str) -> Option<&'static str> {
    Some(match field.to_ascii_lowercase().as_str() {
        "xmlroot" => "xml_root",
        "xmlname" => "xml_name",
        "xmltext" => "xml_text",
        "xmlvalue" => "xml_value",
        "xmlattributes" => "xml_attributes",
        "xmlchildren" => "xml_children",
        _ => return None,
    })
}

pub(super) fn php_field_literal(field: &str) -> String {
    format!("'{}'", field.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn emit_chain_index(
    receiver: &str,
    index: &Expression,
    xml_chain: bool,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    if xml_chain {
        format!("\\Cf\\Access::get({receiver}, {})", emit_expr(index, file, diag))
    } else {
        emit_index_get(receiver, index, file, diag)
    }
}

fn emit_property_get(object: &str, field: &str, loc: &SourceLocation, xml_chain: bool) -> String {
    if object == "$this" && field != "$" {
        if emit_ctx::declared_component_property(field).is_none() {
            if let Some(method) = emit_ctx::current_component_method(field) {
                return format!("$this->{method}(...)");
            }
        }
        format!("$this->{}", emit_ctx::current_component_property(field))
    } else if xml_chain {
        format!("\\Cf\\Access::property({object}, {})", php_field_literal(field))
    } else if object == emit_ctx::arguments_scope_php() {
        format!("{object}[{}]", php_field_literal(&emit_ctx::php_struct_key(field)))
    } else {
        format!("\\Cf\\Access::dot({object}, {})", php_field_literal(&loc.identifier_key(field)))
    }
}

pub(super) fn preserve_key_case_argument(loc: &SourceLocation) -> &'static str {
    if loc.preserve_key_case { ", preserveKeyCase: true" } else { "" }
}

pub(super) fn emit_dot_lvalue(object: &str, field: &str, loc: &SourceLocation) -> String {
    let native_key = emit_ctx::php_struct_key(field);
    let cf_key = loc.identifier_key(field);
    if object == emit_ctx::arguments_scope_php() || cf_key == native_key {
        format!("{object}[{}]", php_field_literal(&native_key))
    } else {
        format!("{object}[\\Cf\\Access::dotKey({object} ?? null, {})]", php_field_literal(&cf_key))
    }
}

/// Direct PHP calls can carry positional arguments followed by named arguments.
fn emit_native_call_args(args: &[Argument], file: &str, diag: &mut DiagnosticCollector) -> String {
    if let [Argument::Named { name, value }] = args {
        if name.eq_ignore_ascii_case("argumentcollection") {
            return format!("...\\Cf\\arg_collection({})", emit_expr(value, file, diag));
        }
    }
    let mut named = false;
    let needs_unpack = args.iter().any(|arg| match arg {
        Argument::Named { name, .. } => {
            named = true;
            name.eq_ignore_ascii_case("argumentcollection")
        }
        Argument::Positional(_) => named,
    });
    if needs_unpack {
        return format!("...\\Cf\\arg_collection({})", emit_apply_args_bag(args, file, diag));
    }
    args.iter().map(|arg| match arg {
        Argument::Positional(expr) => emit_expr(expr, file, diag),
        Argument::Named { name, value } => {
            format!("{}: {}", emit_ctx::php_ident(name), emit_expr(value, file, diag))
        }
    }).collect::<Vec<_>>().join(", ")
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
    let captures = closure_captures(body, &param_names);
    let use_clause = format_closure_uses(&captures);
    let plan = crate::codegen::udf_emit::plan_udf(
        args, body, file, diag, /* relax_required */ false, /* in_class */ false,
    );
    let mut w = crate::codegen::php_writer::PhpWriter::new(file, false);
    w.indent();
    emit_ctx::with_formals(param_names, || {
        for capture in &captures {
            emit_ctx::note_local(capture);
        }
        crate::codegen::udf_emit::emit_prologue(&mut w, args, &plan, file, diag);
        emit_ctx::with_udf_scopes(plan.has_computed_capture, plan.needs_local, || {
            emit_ctx::with_in_function(|| {
                for s in body {
                    crate::codegen::tag_gen::emit_statement(s, &mut w, file, diag);
                }
            });
        });
    });
    let (code, _) = w.finish();
    format!("function({}){} {{\n{} }}", plan.signature, use_clause, code)
}

/// `use (&$a, &$b)` clause for nested closures / nested FunctionDecls.
pub fn closure_use_clause(body: &[Statement], param_names: &[String]) -> String {
    format_closure_uses(&closure_captures(body, param_names))
}

fn closure_captures(body: &[Statement], param_names: &[String]) -> Vec<String> {
    let mut free = Vec::new();
    collect_free_vars_stmts(body, param_names, &mut free, false);
    if emit_ctx::in_class() {
        free.retain(|name| emit_ctx::is_formal(name) || emit_ctx::local_spelling(name).is_some());
    }
    free.sort();
    free.dedup();
    free
}

pub(super) fn format_closure_uses(free: &[String]) -> String {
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

fn arguments_scope_capture() -> String {
    emit_ctx::arguments_scope_php().trim_start_matches('$').to_string()
}

fn collect_free_vars_stmts(stmts: &[Statement], bound: &[String], out: &mut Vec<String>, same_frame: bool) {
    for s in stmts {
        match s {
            Statement::Set { target, value, .. } => {
                collect_free_vars_expr(value, bound, out, same_frame);
                collect_free_vars_expr(target, bound, out, same_frame);
            }
            Statement::SetChain { targets, value, .. } => {
                collect_free_vars_expr(value, bound, out, same_frame);
                for target in targets {
                    collect_free_vars_expr(target, bound, out, same_frame);
                }
            }
            Statement::Param { name_expr, default, min, max, .. } => {
                for expr in [name_expr, default, min, max].into_iter().flatten() {
                    collect_free_vars_expr(expr, bound, out, same_frame);
                }
            }
            Statement::Expr { expr, .. } | Statement::Emit { expr, .. } => {
                collect_free_vars_expr(expr, bound, out, same_frame);
            }
            Statement::Return { value, .. } | Statement::Return_ { value, .. } => {
                if let Some(v) = value {
                    collect_free_vars_expr(v, bound, out, same_frame);
                }
            }
            Statement::If {
                condition,
                consequent,
                alternates,
                else_body,
                ..
            } => {
                collect_free_vars_expr(condition, bound, out, same_frame);
                collect_free_vars_stmts(consequent, bound, out, same_frame);
                for a in alternates {
                    collect_free_vars_expr(&a.condition, bound, out, same_frame);
                    collect_free_vars_stmts(&a.body, bound, out, same_frame);
                }
                if let Some(eb) = else_body {
                    collect_free_vars_stmts(eb, bound, out, same_frame);
                }
            }
            Statement::Switch {
                discriminant,
                cases,
                default,
                ..
            } => {
                collect_free_vars_expr(discriminant, bound, out, same_frame);
                for c in cases {
                    if let Some(delimiters) = &c.delimiters {
                        collect_free_vars_expr(delimiters, bound, out, same_frame);
                    }
                    for val in &c.values {
                        collect_free_vars_expr(val, bound, out, same_frame);
                    }
                    collect_free_vars_stmts(&c.body, bound, out, same_frame);
                }
                if let Some(body) = default {
                    collect_free_vars_stmts(body, bound, out, same_frame);
                }
            }
            Statement::Loop { body, .. } => collect_free_vars_stmts(body, bound, out, same_frame),
            Statement::Application { attributes, .. } => {
                for (_, value) in attributes {
                    collect_free_vars_expr(value, bound, out, same_frame);
                }
            }
            // `<cfscript>` inside `<cflock>` is lowered as a transparent Try (no catches).
            Statement::Try {
                body,
                catches,
                finally,
                ..
            } => {
                collect_free_vars_stmts(body, bound, out, same_frame);
                for c in catches {
                    collect_free_vars_stmts(&c.body, bound, out, same_frame);
                }
                if let Some(fb) = finally {
                    collect_free_vars_stmts(fb, bound, out, same_frame);
                }
            }
            Statement::Lock { body, .. }
            | Statement::Transaction { body, .. }
            | Statement::StaticBlock { body, .. } => {
                collect_free_vars_stmts(body, bound, out, same_frame);
            }
            Statement::SaveContent { body, .. }
            | Statement::Silent { body, .. } => {
                if let Statement::SaveContent { variable, .. } = s {
                    collect_free_vars_expr(variable, bound, out, same_frame);
                }
                for node in body {
                    collect_free_vars_template(node, bound, out, same_frame);
                }
            }
            _ => {}
        }
    }
}

fn collect_free_vars_template(node: &TemplateNode, bound: &[String], out: &mut Vec<String>, same_frame: bool) {
    match node {
        TemplateNode::CfTag { stmt, .. } => collect_free_vars_stmts(std::slice::from_ref(stmt), bound, out, same_frame),
        TemplateNode::ScriptBlock { stmts, .. } => collect_free_vars_stmts(stmts, bound, out, same_frame),
        TemplateNode::HtmlLiteral { .. } => {}
    }
}

fn collect_free_vars_expr(expr: &Expression, bound: &[String], out: &mut Vec<String>, same_frame: bool) {
    match expr {
        Expression::Variable { scope, name, path, .. } => {
            let local = match scope.as_deref() {
                None if name.eq_ignore_ascii_case("arguments") => {
                    same_frame.then(|| {
                        let formal = match path.first() {
                            Some(PathSegment::Field(field)) => emit_ctx::formal_spelling(field),
                            Some(PathSegment::Index(index)) => argument_formal(index),
                            None => None,
                        };
                        formal.unwrap_or_else(arguments_scope_capture)
                    })
                }
                None => Some(emit_ctx::php_ident(name)),
                Some(scope) if same_frame && scope.eq_ignore_ascii_case("arguments") => {
                    Some(emit_ctx::formal_spelling(name).unwrap_or_else(arguments_scope_capture))
                }
                Some(scope) if same_frame && scope.eq_ignore_ascii_case("local") => {
                    Some(emit_ctx::php_ident(name))
                }
                _ => None,
            };
            if let Some(local) = local {
                let spelling = emit_ctx::formal_spelling(&local).unwrap_or_else(|| local.clone());
                if !matches!(local.as_str(), "this" | "super")
                    && !bound.iter().any(|b| b.eq_ignore_ascii_case(&local))
                    && !out.contains(&spelling)
                {
                    out.push(spelling);
                }
            }
            for seg in path {
                if let PathSegment::Index(i) = seg {
                    collect_free_vars_expr(i, bound, out, same_frame);
                }
            }
        }
        Expression::BinaryOp { lhs, rhs, .. } => {
            collect_free_vars_expr(lhs, bound, out, same_frame);
            collect_free_vars_expr(rhs, bound, out, same_frame);
        }
        Expression::UnaryOp { expr, .. } => collect_free_vars_expr(expr, bound, out, same_frame),
        Expression::FunctionCall { name, args, .. } => {
            if name.eq_ignore_ascii_case("evaluate") && is_unshadowed_builtin(name) {
                if let Some((method, receiver, call_args)) = interpolated_evaluate_method(args) {
                    collect_free_vars_expr(&method, bound, out, same_frame);
                    collect_free_vars_expr(&receiver, bound, out, same_frame);
                    for arg in &call_args {
                        let (Argument::Positional(value) | Argument::Named { value, .. }) = arg;
                        collect_free_vars_expr(value, bound, out, same_frame);
                    }
                    return;
                }
            }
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
                        collect_free_vars_expr(e, bound, out, same_frame);
                    }
                }
            }
        }
        Expression::Subscript { base, index, .. } => {
            collect_free_vars_expr(base, bound, out, same_frame);
            collect_free_vars_expr(index, bound, out, same_frame);
        }
        Expression::FieldAccess { object, .. } => collect_free_vars_expr(object, bound, out, same_frame),
        Expression::Ternary {
            cond,
            then_expr,
            else_expr,
            ..
        } => {
            collect_free_vars_expr(cond, bound, out, same_frame);
            collect_free_vars_expr(then_expr, bound, out, same_frame);
            collect_free_vars_expr(else_expr, bound, out, same_frame);
        }
        Expression::ArrayLiteral { elements, .. } => {
            for e in elements {
                collect_free_vars_expr(e, bound, out, same_frame);
            }
        }
        Expression::Closure { args, body, .. } => {
            let mut nested_bound = bound.to_vec();
            for a in args {
                nested_bound.push(crate::codegen::emit_ctx::php_ident(&a.name));
            }
            collect_free_vars_stmts(body, &nested_bound, out, false);
        }
        Expression::StructLiteral { entries, .. } => {
            for (key, v) in entries {
                collect_free_vars_expr(key, bound, out, same_frame);
                collect_free_vars_expr(v, bound, out, same_frame);
            }
        }
        Expression::Interpolated { parts, .. } => {
            for part in parts {
                if let InterpolatedPart::Expr(expr) = part {
                    collect_free_vars_expr(expr, bound, out, same_frame);
                }
            }
        }
        Expression::New { dynamic_name, args, .. } => {
            if let Some(name) = dynamic_name {
                collect_free_vars_expr(name, bound, out, same_frame);
            }
            for argument in args {
                match argument {
                    Argument::Positional(expr) | Argument::Named { value: expr, .. } => {
                        collect_free_vars_expr(expr, bound, out, same_frame);
                    }
                }
            }
        }
        Expression::MethodCall { object, args, .. } => {
            collect_free_vars_expr(object, bound, out, same_frame);
            for a in args {
                match a {
                    Argument::Positional(e) | Argument::Named { value: e, .. } => {
                        collect_free_vars_expr(e, bound, out, same_frame);
                    }
                }
            }
        }
        Expression::Invoke { callee, args, .. } => {
            collect_free_vars_expr(callee, bound, out, same_frame);
            for a in args {
                match a {
                    Argument::Positional(e) | Argument::Named { value: e, .. } => {
                        collect_free_vars_expr(e, bound, out, same_frame);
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

/// Rewrite explicit request URLs while retaining CF filenames used as values.
pub fn rewrite_cf_template_ext(value: &str) -> String {
    if emit_ctx::preserves_template_paths() || is_absolute_http_url(value)
        || !(value.contains('?') || value.contains("://"))
    {
        return value.to_string();
    }
    rewrite_cf_paths(value, false)
}

fn is_absolute_http_url(value: &str) -> bool {
    value.trim_start().split_once("://").is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
    })
}

/// Rewrite every `.cfm`/`.cfc` path segment in markup or URL text (href, SES paths, etc.).
pub fn rewrite_cf_paths_in_text(value: &str) -> String {
    rewrite_cf_paths(value, true)
}

fn rewrite_cf_paths(value: &str, include_components: bool) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut out = String::with_capacity(value.len());
    let mut i = 0;
    let mut copied = 0;
    while i < chars.len() {
        if chars[i] == '.' {
            if let Some(ext_len) = cf_ext_len(&chars, i, include_components) {
                if cf_ext_boundary_ok(&chars, i, ext_len) {
                    let stem_start = cf_path_stem_start(&chars, i).max(copied);
                    let token: String = chars[stem_start..i + ext_len].iter().collect();
                    out.extend(&chars[copied..stem_start]);
                    out.push_str(&rewrite_one_cf_path(&token));
                    i += ext_len;
                    copied = i;
                    continue;
                }
            }
        }
        i += 1;
    }
    out.extend(&chars[copied..]);
    out
}

fn cf_ext_len(chars: &[char], dot: usize, include_components: bool) -> Option<usize> {
    let rest: String = chars[dot + 1..].iter().take(3).collect::<String>().to_lowercase();
    if matches!(rest.as_str(), "cfm" | "cfs") || (include_components && rest == "cfc") {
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
    if !(lower.ends_with(".cfm") || lower.ends_with(".cfc") || lower.ends_with(".cfs")) {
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

/// Only dispatch at runtime when the receiver could use a CF built-in member.
/// An exact receiver gives the linker a single implementation and parameter list.
/// A declared return class alone is sufficient only if it has no subclasses.
fn exact_component_receiver(expr: &Expression, file: &str) -> Option<String> {
    match expr {
        Expression::New { class_name, dynamic_name: None, .. } => {
            Some(emit_ctx::app_type_fqcn(class_name, file))
        }
        Expression::Variable { scope: None, name, path, .. }
            if path.is_empty() && name.eq_ignore_ascii_case("this") => {
                emit_ctx::current_component_class().filter(|class| emit_ctx::component_is_final(class))
            }
        Expression::MethodCall { object, method, null_safe: false, .. } => {
            let class = exact_component_receiver(object, file)?;
            emit_ctx::linked_instance_method(&class, method)?.return_type
                .filter(|class| emit_ctx::component_is_final(class))
        }
        _ => None,
    }
}

fn method_call_is_object_receiver(object: &Expression, method: &str) -> bool {
    match object {
        Expression::New { .. } | Expression::InlineComponent { .. } => true,
        Expression::Variable { scope: None, name, path, .. }
            if path.is_empty() && matches!(name.to_ascii_lowercase().as_str(), "this" | "super") => true,
        Expression::StringLiteral { .. }
            | Expression::NumberLiteral { .. }
            | Expression::BoolLiteral { .. }
            | Expression::NullLiteral { .. }
            | Expression::ArrayLiteral { .. }
            | Expression::StructLiteral { .. }
            | Expression::Interpolated { .. } => false,
        _ => !matches!(method,
            "len" | "length" | "isempty" | "trim" | "ltrim" | "rtrim" | "lcase" | "ucase"
            | "append" | "prepend" | "map" | "filter" | "each" | "reduce" | "every" | "some"
            | "keyexists" | "haskey" | "count" | "keyarray" | "keylist" | "find" | "findnocase"
            | "contains" | "containsnocase" | "delete" | "deletenocase" | "deleteat" | "insertat"
            | "slice" | "tolist" | "isdefined" | "indexexists" | "listlen" | "listlength" | "listgetat"
            | "listfirst" | "listlast" | "listappend" | "listprepend" | "listfind" | "listfindnocase"
            | "listtoarray" | "replace" | "replacenocase" | "left" | "right" | "mid" | "reverse"
            | "listfilter" | "listmap" | "listreduce" | "listeach" | "listevery" | "listsome"
            | "compare" | "comparenocase" | "tostring" | "split" | "startswith" | "endswith"
            | "substring" | "charat" | "matches" | "getclass" | "toinstant" | "gettoken"
            | "first" | "last" | "addall" | "indexof" | "lastindexof"
        ),
    }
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
            if args.len() == 2 && type_s.eq_ignore_ascii_case("java") {
                let class = lit(1)?;
                if class.eq_ignore_ascii_case("BCrypt")
                    || class.eq_ignore_ascii_case("org.mindrot.jbcrypt.BCrypt")
                {
                    return Some(format!("new {}()", emit_ctx::cf_class("date", "JavaBCrypt")));
                }
            }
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
    if let Some((method, receiver, call_args)) = interpolated_evaluate_method(args) {
        let method = emit_expr(&method, file, diag);
        let receiver = emit_expr(&receiver, file, diag);
        let arguments = emit_apply_args_bag(&call_args, file, diag);
        // Evaluate builds its interpolated method name before evaluating the call.
        return format!("\\Cf\\Member::callWithArgs(method: {method}, object: {receiver}, args: {arguments})");
    }
    if let [Argument::Positional(expr)] = args {
        if let Some(php) = try_fold_interpolated_new(expr, file, diag) {
            return php;
        }
    }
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
        // Array elements are evaluated in order. The last result is returned.
        return format!("[{}][{}]", folded.join(", "), folded.len() - 1);
    }
    let php_args: Vec<String> = args
        .iter()
        .map(|a| match a {
            Argument::Positional(e) | Argument::Named { value: e, .. } => emit_expr(e, file, diag),
        })
        .collect();
    format!("\\Cf\\evaluate({})", php_args.join(", "))
}

/// Parse the fixed receiver and arguments of `Evaluate('receiver.set#name#(args)')`.
/// Interpolations become the method name passed to the normal member dispatcher.
pub(super) fn interpolated_evaluate_method(args: &[Argument]) -> Option<(Expression, Expression, Vec<Argument>)> {
    let [Argument::Positional(Expression::Interpolated { parts, loc })] = args else { return None };
    let (InterpolatedPart::Literal(prefix), rest) = parts.split_first()? else { return None };
    let (InterpolatedPart::Literal(suffix), fields) = rest.split_last()? else { return None };
    let (receiver, head) = prefix.rsplit_once('.')?;
    let (tail, args) = suffix.split_once('(')?;
    let (head, tail) = (head.trim_start(), tail.trim_end());
    let identifier_fragment = |text: &str| {
        text.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
    };
    if !identifier_fragment(head) || !identifier_fragment(tail)
        || fields.iter().any(|part| matches!(part, InterpolatedPart::Literal(text) if !identifier_fragment(text)))
    {
        return None;
    }
    let template = format!("{receiver}.__cf_method({args}");
    let Expression::MethodCall { object, method, args, null_safe: false, .. } =
        crate::parser::parse_expression_str(&template, &loc.file)? else { return None };
    if method != "__cf_method" {
        return None;
    }
    let mut parts = vec![InterpolatedPart::Literal(head.to_owned())];
    parts.extend_from_slice(fields);
    parts.push(InterpolatedPart::Literal(tail.to_owned()));
    let method = Expression::Interpolated { parts, loc: loc.clone() };
    Some((method, *object, args))
}

/// `Evaluate('new pkg.#name#(arg=value)')` interpolates a class name only.
/// Lower the constructor arguments in the original PHP scope.
fn try_fold_interpolated_new(
    expr: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Option<String> {
    let Expression::Interpolated { parts, loc } = expr else { return None };
    let (InterpolatedPart::Literal(prefix), middle) = parts.split_first()? else { return None };
    let (suffix, fields) = middle.split_last()?;
    let InterpolatedPart::Literal(suffix) = suffix else { return None };
    let (keyword, prefix) = prefix.trim_start().split_once(char::is_whitespace)?;
    if !keyword.eq_ignore_ascii_case("new") {
        return None;
    }
    let (class_tail, args) = suffix.split_once('(')?;
    if !args.trim_end().ends_with(')') {
        return None;
    }
    let class_fragment = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'));
    if !class_fragment(prefix.trim_start()) || !class_fragment(class_tail.trim_end())
        || fields.iter().any(|part| matches!(part, InterpolatedPart::Literal(s) if !class_fragment(s)))
    {
        return None;
    }
    let Expression::New { args, .. } = crate::parser::parse_expression_str(&format!("new Component({args}"), file)? else {
        return None;
    };
    let mut class = vec![InterpolatedPart::Literal(prefix.trim_start().to_string())];
    class.extend_from_slice(fields);
    class.push(InterpolatedPart::Literal(class_tail.trim_end().to_string()));
    let class = emit_expr(&Expression::Interpolated { parts: class, loc: loc.clone() }, file, diag);
    Some(emit_dynamic_new(&class, &args, file, diag))
}

fn emit_dynamic_new(class: &str, args: &[Argument], file: &str, diag: &mut DiagnosticCollector) -> String {
    let args_empty = args.is_empty();
    let args = emit_apply_args_bag(args, file, diag);
    emit_ctx::cf_use("date");
    let create = format!("\\Cf\\create_component({}, {})", class, args);
    if args_empty { format!("\\Cf\\initialize_component({})", create) } else { create }
}

/// `DE("…")` → delayed wrapper (runtime); literals stay as strings for `\Cf\de`.
fn emit_de_call(args: &[Argument], file: &str, diag: &mut DiagnosticCollector) -> String {
    let php = match positional_arg(args, 0) {
        Some(e) => emit_expr(e, file, diag),
        None => "''".to_string(),
    };
    format!("\\Cf\\de({})", php)
}

/// Compile literal IIF branches through the same parser as Evaluate.
fn try_fold_iif(
    args: &[Argument],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Option<String> {
    if args.len() != 3 {
        return None;
    }
    let cond = positional_arg(args, 0)?;
    let mut branch = |index| {
        let expr = positional_arg(args, index)?;
        if let Expression::FunctionCall { name, args, .. } = expr {
            if name.eq_ignore_ascii_case("de") && emit_ctx::lookup_udf(name).is_none() {
                let literal = positional_arg(args, 0)?;
                string_literal_value(literal)?;
                return Some(emit_expr(literal, file, diag));
            }
        }
        try_fold_cf_string_expr(expr, file, diag)
    };
    let then_expr = branch(1)?;
    let else_expr = branch(2)?;
    let condition = emit_condition(cond, file, diag);
    Some(format!("({} ? {} : {})", condition, then_expr, else_expr))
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
    fn string_literal_member_uses_native_function() {
        let php = gen_expr("\"hi\".len()");
        assert!(
            php.contains("strlen(\"hi\")"),
            "string length should use strlen, got:\n{php}"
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
