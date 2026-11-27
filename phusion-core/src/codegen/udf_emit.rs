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
    /// `['a' => $a, 'b' => $b]` when the body needs an `$arguments` map.
    pub formals_map: String,
    pub needs_arguments_bag: bool,
    pub needs_variadic: bool,
    pub needs_local: bool,
    pub needs_application: bool,
    pub needs_request: bool,
}

/// Build the emit plan for a function/closure/method.
///
/// Real PHP formals — no `ArgOmit`, no `args_finish` / `arg_has` soup.
/// `$arguments` is only materialized when the body reads the CF `arguments` scope.
///
/// * `relax_required` — unused for signatures (kept for call-site compat); required
///   params stay required PHP formals so the code mirrors the CFML.
/// * `in_class` — unused for bag decisions (kept for call-site compat).
pub fn plan_udf(
    args: &[ArgumentDecl],
    body: &[Statement],
    file: &str,
    diag: &mut DiagnosticCollector,
    _relax_required: bool,
    _in_class: bool,
) -> UdfEmitPlan {
    // Formals must be registered so `arguments.foo` detection can see them.
    let formal_names: Vec<String> = args
        .iter()
        .map(|a| crate::codegen::emit_ctx::php_ident(&a.name))
        .collect();
    emit_ctx::set_formals(formal_names);
    let uses_arguments_scope = body_uses_arguments_scope(body);
    emit_ctx::clear_formals();

    let needs_arguments_bag = uses_arguments_scope;
    // Only capture extras when the body inspects the arguments scope.
    let needs_variadic = uses_arguments_scope;

    let mut params = Vec::new();
    let mut finish = Vec::new();

    for a in args {
        let pname = crate::codegen::emit_ctx::php_ident(&a.name);
        finish.push(format!("'{}' => ${}", pname, pname));
        // Never relax — emit `$configBean` / `$configBean = null` like normal PHP.
        params.push(emit_formal(a, file, diag, false));
    }

    if needs_variadic {
        params.push("...$arguments".to_string());
    }

    UdfEmitPlan {
        signature: params.join(", "),
        formals_map: format!("[{}]", finish.join(", ")),
        needs_arguments_bag,
        needs_variadic,
        // `$local` bag only when the body treats `local` as a struct (rare).
        needs_local: body_uses_local_bag(body),
        needs_application: body_uses_named_scope(body, "application"),
        needs_request: body_uses_named_scope(body, "request"),
    }
}

/// One PHP formal: `#[MetaAttr(...)] ?string $name = null`
fn emit_formal(
    a: &ArgumentDecl,
    file: &str,
    diag: &mut DiagnosticCollector,
    relax_required: bool,
) -> String {
    let pname = crate::codegen::emit_ctx::php_ident(&a.name);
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

    // Keep attributes rare — only CF hints / extras the signature cannot express.
    let cf_only_type = a
        .type_hint
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("any") && native.is_none());
    let meta = param_meta_attr(a.hint.as_deref(), cf_only_type, false, &a.extra)
        .map(|s| format!("{} ", s))
        .unwrap_or_default();

    let _ = relax_required;
    format!("{}{}{}", meta, ty, core)
}

/// Prologue: only what the body needs — `$local`, `$arguments`, non-constant defaults.
/// No `arg_has` / ref-alias / Value coercion — PHP already has the formals.
pub fn emit_prologue(
    w: &mut PhpWriter,
    args: &[ArgumentDecl],
    plan: &UdfEmitPlan,
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    if plan.needs_local {
        w.writeln("$local = [];", None);
    }

    // Non-constant defaults (signature used `= null`).
    for a in args {
        if let Some(d) = &a.default {
            if !default_is_php_constant(d) {
                let pname = crate::codegen::emit_ctx::php_ident(&a.name);
                let dv = emit_typed_default(d, a.type_hint.as_deref(), file, diag);
                w.writeln(
                    &format!("if (${0} === null) {{ ${0} = {1}; }}", pname, dv),
                    None,
                );
            }
        }
    }

    if plan.needs_arguments_bag {
        if plan.needs_variadic {
            // Named formals first; trailing `$arguments` are positional extras.
            w.writeln(
                &format!(
                    "$arguments = {} + $arguments;",
                    plan.formals_map
                ),
                None,
            );
        } else {
            w.writeln(
                &format!("$arguments = {};", plan.formals_map),
                None,
            );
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
        // `structKeyExists(arguments, "formal")` folds to `$formal !== null` — no bag.
        if let Expression::FunctionCall { name, args, .. } = expr {
            if name.eq_ignore_ascii_case("structkeyexists")
                || name.eq_ignore_ascii_case("structhaskey")
            {
                if args.len() >= 2 {
                    let a0 = match &args[0] {
                        Argument::Positional(e) | Argument::Named { value: e, .. } => e,
                    };
                    let a1 = match &args[1] {
                        Argument::Positional(e) | Argument::Named { value: e, .. } => e,
                    };
                    if is_bare_arguments(a0) {
                        if let Expression::StringLiteral { value, .. } = a1 {
                            if emit_ctx::is_formal(&emit_ctx::php_ident(value)) {
                                // Skip walking these args; still walk extras if any.
                                for a in args.iter().skip(2) {
                                    match a {
                                        Argument::Positional(e)
                                        | Argument::Named { value: e, .. } => {
                                            walk_expression(self, e);
                                        }
                                    }
                                }
                                return;
                            }
                        }
                    }
                }
            }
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

fn is_bare_arguments(expr: &Expression) -> bool {
    matches!(
        expr,
        Expression::Variable {
            scope: None,
            name,
            path,
            ..
        } if name.eq_ignore_ascii_case("arguments") && path.is_empty()
    ) || matches!(
        expr,
        Expression::Variable {
            scope: Some(s),
            name,
            path,
            ..
        } if s.eq_ignore_ascii_case("arguments") && name.is_empty() && path.is_empty()
    )
}

fn is_arguments_var(expr: &Expression) -> bool {
    // Only the bag itself / dynamic indexes / non-formal keys need `$arguments`.
    // `arguments.rc.siteid` with formal `rc` → `$rc['siteid']` — no bag.
    match expr {
        Expression::Variable {
            scope: Some(s),
            name,
            path,
            ..
        } if s.eq_ignore_ascii_case("arguments") => {
            if name.is_empty() {
                // bare `arguments` / `arguments[i]`
                true
            } else {
                // `arguments.formal…` — formal root, even with deeper path
                !emit_ctx::is_formal(&emit_ctx::php_ident(name))
                    || path.iter().any(|p| matches!(p, PathSegment::Index(_)))
            }
        }
        Expression::Variable {
            scope: None,
            name,
            path,
            ..
        } if name.eq_ignore_ascii_case("arguments") => {
            if path.is_empty() {
                true
            } else {
                match &path[0] {
                    PathSegment::Field(f) => {
                        !emit_ctx::is_formal(&emit_ctx::php_ident(f))
                            || path[1..]
                                .iter()
                                .any(|p| matches!(p, PathSegment::Index(_)))
                    }
                    PathSegment::Index(_) => true,
                }
            }
        }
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

struct NamedScopeFinder {
    scope: String,
    found: bool,
}

impl Visitor for NamedScopeFinder {
    fn visit_expression(&mut self, expr: &Expression) {
        if self.found {
            return;
        }
        if let Expression::Variable {
            scope: Some(s),
            ..
        } = expr
        {
            if s.eq_ignore_ascii_case(&self.scope) {
                self.found = true;
                return;
            }
        }
        if let Expression::Variable {
            scope: None,
            name,
            ..
        } = expr
        {
            if name.eq_ignore_ascii_case(&self.scope) {
                self.found = true;
                return;
            }
        }
        walk_expression(self, expr);
    }

    fn visit_statement(&mut self, stmt: &Statement) {
        if self.found {
            return;
        }
        // `var x = …` / `<cfset var …>` writes the local scope.
        if self.scope.eq_ignore_ascii_case("local") {
            if let Statement::Set {
                target: Expression::Variable { scope: Some(s), .. },
                ..
            } = stmt
            {
                if s.eq_ignore_ascii_case("local") {
                    self.found = true;
                    return;
                }
            }
            if let Statement::Param { name, .. } = stmt {
                // cfparam name="local.…" rare; also `var` params land as local sets.
                if name.to_lowercase().starts_with("local.") {
                    self.found = true;
                    return;
                }
            }
        }
        walk_statement(self, stmt);
    }
}

pub fn body_uses_named_scope(body: &[Statement], scope: &str) -> bool {
    let mut v = NamedScopeFinder {
        scope: scope.to_string(),
        found: false,
    };
    for s in body {
        v.visit_statement(s);
        if v.found {
            return true;
        }
    }
    false
}

/// True only when `local` itself is read as a bag (`structKeyExists(local,…)`, `local[k]`, …).
/// Plain `var x` / `local.x` become PHP locals and do not need `$local = []`.
fn body_uses_local_bag(body: &[Statement]) -> bool {
    struct LocalBagFinder {
        found: bool,
    }
    impl Visitor for LocalBagFinder {
        fn visit_expression(&mut self, expr: &Expression) {
            if self.found {
                return;
            }
            match expr {
                Expression::Variable {
                    scope: None,
                    name,
                    path,
                    ..
                } if name.eq_ignore_ascii_case("local") && path.is_empty() => {
                    self.found = true;
                }
                Expression::Variable {
                    scope: Some(s),
                    name,
                    path,
                    ..
                } if s.eq_ignore_ascii_case("local") && name.is_empty() && path.is_empty() => {
                    self.found = true;
                }
                Expression::FunctionCall { name, args, .. }
                    if name.eq_ignore_ascii_case("structkeyexists")
                        || name.eq_ignore_ascii_case("isdefined")
                        || name.eq_ignore_ascii_case("duplicate")
                        || name.eq_ignore_ascii_case("structcopy") =>
                {
                    for a in args {
                        let e = match a {
                            Argument::Positional(e) | Argument::Named { value: e, .. } => e,
                        };
                        if let Expression::Variable {
                            scope: None,
                            name,
                            path,
                            ..
                        } = e
                        {
                            if name.eq_ignore_ascii_case("local") && path.is_empty() {
                                self.found = true;
                                return;
                            }
                        }
                        walk_expression(self, e);
                        if self.found {
                            return;
                        }
                    }
                }
                _ => walk_expression(self, expr),
            }
        }
        fn visit_statement(&mut self, stmt: &Statement) {
            if self.found {
                return;
            }
            walk_statement(self, stmt);
        }
    }
    let mut v = LocalBagFinder { found: false };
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
        _ => emit_ctx::app_type_in_file(t, file),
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
