//! Emit PHP functions/methods from CF UDFs in an idiomatic shape.
//!
//! Design:
//! - Declared params become real PHP formals with native types when possible.
//! - Optional / override-relaxed params use `?T $x = null` (omit ≡ null).
//! - `...$arguments` only when the body reads the CF `arguments` scope (extras).
//! - `$arguments` bag is built for CFC methods (bare-name lookup) and when needed;
//!   otherwise the prologue stays a thin type/default check on formals.
//! - `#[\Cf\MetaAttr]` carries only what Reflection cannot see (hint, CF-only types, extras).

use crate::ast::nodes::*;
use crate::ast::visitor::{walk_expression, walk_statement, Visitor};
use crate::codegen::emit_ctx;
use crate::codegen::expr_gen;
use crate::codegen::php_writer::PhpWriter;
use crate::diagnostics::DiagnosticCollector;
use std::collections::BTreeMap;

/// How a single UDF/method should look in PHP.
#[derive(Debug, Clone)]
pub struct UdfEmitPlan {
    pub signature: String,
    /// `['a' => $a, 'b' => $b]` for `args_finish`, or empty if no bag.
    pub formals_map: String,
    pub needs_arguments_bag: bool,
    pub needs_variadic: bool,
}

/// Build the emit plan for a function/closure/method.
///
/// * `relax_required` — CFC/interface methods: required formals become `= null`
///   so PHP inheritance/implements arity stays legal; prologue still enforces.
/// * `in_class` — CFC methods always get an `$arguments` bag (component_var lookup).
pub fn plan_udf(
    args: &[ArgumentDecl],
    body: &[Statement],
    file: &str,
    diag: &mut DiagnosticCollector,
    relax_required: bool,
    in_class: bool,
) -> UdfEmitPlan {
    let uses_arguments_scope = body_uses_arguments_scope(body);
    // Variadic only when the body can observe undeclared / positional extras.
    let needs_variadic = uses_arguments_scope;
    // Bag: CFC bare-name resolution, or explicit arguments scope, or variadic rest.
    let needs_arguments_bag = in_class || uses_arguments_scope || needs_variadic;

    let mut params = Vec::new();
    let mut finish = Vec::new();

    for a in args {
        let pname = a.name.to_lowercase();
        finish.push(format!("'{}' => ${}", pname, pname));
        params.push(emit_formal(a, file, diag, relax_required));
    }

    if needs_variadic {
        params.push("mixed ...$arguments".to_string());
    }

    UdfEmitPlan {
        signature: params.join(", "),
        formals_map: format!("[{}]", finish.join(", ")),
        needs_arguments_bag,
        needs_variadic,
    }
}

/// One PHP formal: `#[MetaAttr(...)] ?string $name = null`
fn emit_formal(
    a: &ArgumentDecl,
    file: &str,
    diag: &mut DiagnosticCollector,
    relax_required: bool,
) -> String {
    let pname = a.name.to_lowercase();
    let native = a
        .type_hint
        .as_deref()
        .map(|t| php_type_hint(t, file))
        .filter(|t| !t.is_empty());

    // PHP-first defaults: const on the signature; otherwise null (omit ≡ null).
    let (default_rhs, optional) = if let Some(d) = &a.default {
        if default_is_php_constant(d) {
            let dv = emit_typed_default(d, a.type_hint.as_deref(), file, diag);
            (Some(dv), true)
        } else {
            (Some("null".into()), true)
        }
    } else if a.required && !relax_required {
        (None, false)
    } else {
        (Some("null".into()), true)
    };

    // Nullable when optional and typed. Unions must be `T|null`, not `?T`
    // (`?int|float` is a parse error).
    let ty = match (&native, optional) {
        (Some(t), true) if t.contains('|') => format!("{}|null ", t),
        (Some(t), true) => format!("?{} ", t),
        (Some(t), false) => format!("{} ", t),
        _ => String::new(),
    };

    let core = match &default_rhs {
        Some(d) => format!("${} = {}", pname, d),
        None => format!("${}", pname),
    };

    // MetaAttr: hint, CF-only type, required-when-relaxed, param extras.
    let cf_only_type = a
        .type_hint
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("any") && native.is_none());
    let stamp_required = a.required && (optional || relax_required);
    let meta = param_meta_attr(
        a.hint.as_deref(),
        cf_only_type,
        stamp_required,
        &a.extra,
    )
    .map(|s| format!("{} ", s))
    .unwrap_or_default();

    format!("{}{}{}", meta, ty, core)
}

/// Prologue: `$local`, optional `$arguments` bag, defaults, required, CF coercions.
pub fn emit_prologue(
    w: &mut PhpWriter,
    args: &[ArgumentDecl],
    plan: &UdfEmitPlan,
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    w.writeln("$local = [];", None);

    if plan.needs_arguments_bag {
        if plan.needs_variadic {
            w.writeln(
                &format!(
                    "$arguments = \\Cf\\args_finish({}, $arguments);",
                    plan.formals_map
                ),
                None,
            );
        } else {
            // No rest capture — bag is just the declared formals (CFC name lookup).
            w.writeln(
                &format!(
                    "$arguments = \\Cf\\args_finish({}, []);",
                    plan.formals_map
                ),
                None,
            );
        }
        emit_bag_prologue(w, args, file, diag);
    } else {
        emit_formal_prologue(w, args, file, diag);
    }
}

/// When we have an `$arguments` bag: defaults / required / alias / coerce via the bag.
fn emit_bag_prologue(
    w: &mut PhpWriter,
    args: &[ArgumentDecl],
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    for a in args {
        let pname = a.name.to_lowercase();
        if let Some(d) = &a.default {
            let dv = emit_typed_default(d, a.type_hint.as_deref(), file, diag);
            // Omitted (missing key) or null formal → apply default.
            w.writeln(
                &format!(
                    "if (!\\Cf\\arg_has($arguments, '{0}') || ${0} === null) {{ ${0} = {1}; $arguments['{0}'] = ${0}; }}",
                    pname, dv
                ),
                None,
            );
        } else if a.required {
            w.writeln(
                &format!(
                    "if (!\\Cf\\arg_has($arguments, '{0}') || ${0} === null) {{ throw new \\Cf\\ExpressionException('Missing required argument: {0}'); }}",
                    pname
                ),
                None,
            );
        }
        // Alias formal ↔ bag so struct/array mutations stay shared (PHP object identity).
        w.writeln(
            &format!(
                "if (\\Cf\\arg_has($arguments, '{0}')) {{ ${0} = &$arguments['{0}']; }}",
                pname
            ),
            None,
        );
        emit_param_coerce(w, a, true);
    }
}

/// Thin prologue when there is no arguments bag — operate on formals only.
fn emit_formal_prologue(
    w: &mut PhpWriter,
    args: &[ArgumentDecl],
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    for a in args {
        let pname = a.name.to_lowercase();
        if let Some(d) = &a.default {
            if !default_is_php_constant(d) {
                let dv = emit_typed_default(d, a.type_hint.as_deref(), file, diag);
                w.writeln(
                    &format!("if (${0} === null) {{ ${0} = {1}; }}", pname, dv),
                    None,
                );
            }
        } else if a.required {
            // Required without default is a non-optional formal — nothing to check.
        }
        emit_param_coerce(w, a, false);
    }
}

fn emit_param_coerce(w: &mut PhpWriter, a: &ArgumentDecl, via_bag: bool) {
    let pname = a.name.to_lowercase();
    // Skip null (omitted / explicit) — only coerce real values.
    let present = if via_bag {
        format!(
            "\\Cf\\arg_has($arguments, '{0}') && ${0} !== null",
            pname
        )
    } else {
        format!("${} !== null", pname)
    };
    // Scalars with native PHP types are coerced at call sites (\\Cf\\apply).
    // Everything else: coerce/assert in the prologue (and re-sync the arguments bag).
    match a.type_hint.as_deref().map(|t| t.trim().to_lowercase()).as_deref() {
        Some("boolean") | Some("bool") | Some("numeric") | Some("number") | Some("float")
        | Some("double") | Some("integer") | Some("int") | Some("string") | Some("")
        | Some("any") | None => {}
        Some(th) => {
            let esc = th.replace('\\', "\\\\").replace('\'', "\\'");
            let assign = if via_bag {
                format!(
                    "${0} = \\Cf\\coerce_param_value(${0}, '{1}'); $arguments['{0}'] = ${0};",
                    pname, esc
                )
            } else {
                format!("${0} = \\Cf\\coerce_param_value(${0}, '{1}');", pname, esc)
            };
            w.writeln(&format!("if ({}) {{ {} }}", present, assign), None);
        }
    }
}

// ─── arguments-scope detection ───────────────────────────────────────────────

struct ArgumentsScopeFinder {
    found: bool,
}

impl Visitor for ArgumentsScopeFinder {
    fn visit_expression(&mut self, expr: &Expression) {
        if self.found {
            return;
        }
        if is_arguments_var(expr) {
            self.found = true;
            return;
        }
        walk_expression(self, expr);
    }

    fn visit_statement(&mut self, stmt: &Statement) {
        if self.found {
            return;
        }
        walk_statement(self, stmt);
    }
}

fn is_arguments_var(expr: &Expression) -> bool {
    match expr {
        Expression::Variable {
            scope: Some(s),
            ..
        } if s.eq_ignore_ascii_case("arguments") => true,
        Expression::Variable {
            scope: None,
            name,
            ..
        } if name.eq_ignore_ascii_case("arguments") => true,
        _ => false,
    }
}

pub fn body_uses_arguments_scope(body: &[Statement]) -> bool {
    let mut v = ArgumentsScopeFinder { found: false };
    for s in body {
        v.visit_statement(s);
        if v.found {
            return true;
        }
    }
    false
}

// ─── shared helpers (used by tag_gen property/return emit too) ───────────────

pub fn php_type_hint(cf_type: &str, file: &str) -> String {
    let t = cf_type.trim();
    match t.to_lowercase().as_str() {
        "string" => "string".into(),
        // CF numeric accepts "4"; call sites coerce via \\Cf\\apply / Member::call.
        // Prefer a single native type (float) — `?int|float` is invalid PHP.
        "numeric" | "number" | "float" | "double" => "float".into(),
        "integer" | "int" => "int".into(),
        // CF boolean accepts "yes"/"no"; coerced at the call boundary to real bool.
        "boolean" | "bool" => "bool".into(),
        // Native PHP / runtime classes — coerced at the call boundary.
        "xml" => "\\DOMNode".into(),
        "date" | "time" => "\\DateTimeInterface".into(),
        "binary" => "\\Cf\\Binary".into(),
        "function" => "callable".into(),
        // Format-checked strings: keep untyped + MetaAttr so we validate CF rules.
        "uuid" | "guid" | "variablename" => String::new(),
        // Still objects in our runtime — not PHP `array`.
        "array" | "struct" | "query" => String::new(),
        "void" => "void".into(),
        "any" | "" => String::new(),
        _ => emit_ctx::app_type_fqcn(t, file),
    }
}

pub fn default_is_php_constant(expr: &Expression) -> bool {
    match expr {
        Expression::StringLiteral { .. }
        | Expression::NumberLiteral { .. }
        | Expression::BoolLiteral { .. }
        | Expression::NullLiteral { .. } => true,
        Expression::UnaryOp {
            op: UnaryOperator::Neg | UnaryOperator::Pos,
            expr,
            ..
        } => default_is_php_constant(expr),
        _ => false,
    }
}

pub fn emit_typed_default(
    default: &Expression,
    type_hint: Option<&str>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    if let (Some(th), Expression::StringLiteral { value, .. }) = (type_hint, default) {
        match th.trim().to_lowercase().as_str() {
            "numeric" | "number" | "float" | "integer" | "int" => {
                let trimmed = value.trim();
                if let Ok(n) = trimmed.parse::<f64>() {
                    if n.fract() == 0.0 && n.abs() < 1e15 {
                        return format!("{}", n as i64);
                    }
                    return format!("{}", n);
                }
            }
            "boolean" | "bool" => {
                if value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("yes") {
                    return "true".to_string();
                } else if value.eq_ignore_ascii_case("false") || value.eq_ignore_ascii_case("no") {
                    return "false".to_string();
                }
            }
            _ => {}
        }
    }
    expr_gen::emit_expr(default, file, diag)
}

fn php_single_quoted(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn param_meta_attr(
    hint: Option<&str>,
    cf_type: Option<&str>,
    required: bool,
    extra: &BTreeMap<String, String>,
) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(h) = hint.filter(|s| !s.is_empty()) {
        parts.push(format!("hint: {}", php_single_quoted(h)));
    }
    if let Some(rt) = cf_type.filter(|s| !s.is_empty()) {
        parts.push(format!("returnType: {}", php_single_quoted(rt)));
    }
    if required {
        parts.push("required: true".into());
    }
    if !extra.is_empty() {
        let mut attrs = Vec::new();
        for (k, v) in extra {
            attrs.push(format!(
                "{} => {}",
                php_single_quoted(k),
                php_single_quoted(v)
            ));
        }
        parts.push(format!("attrs: [{}]", attrs.join(", ")));
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("#[\\Cf\\MetaAttr({})]", parts.join(", ")))
    }
}
