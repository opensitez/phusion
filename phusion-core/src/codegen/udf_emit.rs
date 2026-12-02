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
    pub has_computed_capture: bool,
}

/// Build the emit plan for a function/closure/method.
///
/// Real PHP formals — no `ArgOmit`, no `args_finish` / `arg_has` soup.
/// `$arguments` is only materialized when the body reads the CF `arguments` scope.
///
/// Keep overridable CFC methods compatible with CF's loose inheritance.
pub fn plan_udf(
    args: &[ArgumentDecl],
    body: &[Statement],
    file: &str,
    diag: &mut DiagnosticCollector,
    relax_required: bool,
    in_class: bool,
) -> UdfEmitPlan {
    // Formals must be registered so `arguments.foo` detection can see them.
    let formal_names: Vec<String> = args
        .iter()
        .map(|a| crate::codegen::emit_ctx::php_ident(&a.name))
        .collect();
    let (needs_arguments_bag, uses_variadic, arguments_scope) = emit_ctx::with_formals(formal_names, || {
        (body_needs_arguments_bag(body), body_needs_variadic(body), emit_ctx::arguments_scope_php())
    });
    let relaxed_class_signature = in_class && relax_required;
    let has_computed_capture = body_has_computed_capture(body);
    let needs_variadic = uses_variadic || relaxed_class_signature || has_computed_capture;

    let mut params = Vec::new();
    let mut finish = Vec::new();
    // PHP forbids required formals after optional ones; once any param is optional,
    // all following must be too (CF allows mixed order freely).
    let mut force_optional = relax_required;

    for a in args {
        let pname = crate::codegen::emit_ctx::php_ident(&a.name);
        let key = if a.name == "$" { "$" } else { &pname };
        finish.push(format!("'{key}' => &${pname}"));
        params.push(emit_formal(a, file, diag, force_optional, in_class, relaxed_class_signature));
        if a.default.is_some() || !a.required || force_optional {
            force_optional = true;
        }
    }

    if needs_variadic {
        params.push(format!("...{arguments_scope}"));
    }

    UdfEmitPlan {
        signature: params.join(", "),
        formals_map: format!("[{}]", finish.join(", ")),
        needs_arguments_bag,
        needs_variadic,
        // `$local` bag only when the body treats `local` as a struct (rare).
        needs_local: body_uses_local_bag(body),
        needs_application: body_or_defaults_use_named_scope(body, args, "application"),
        needs_request: body_or_defaults_use_named_scope(body, args, "request"),
        has_computed_capture,
    }
}

fn body_has_computed_capture(body: &[Statement]) -> bool {
    #[derive(Default)]
    struct CaptureFinder(bool);

    impl Visitor for CaptureFinder {
        fn visit_statement(&mut self, stmt: &Statement) {
            match stmt {
                Statement::SaveContent { variable, .. }
                    if !matches!(variable, Expression::StringLiteral { .. }) => self.0 = true,
                Statement::FunctionDecl { .. } => {}
                _ if !self.0 => walk_statement(self, stmt),
                _ => {}
            }
        }

        fn visit_expression(&mut self, expr: &Expression) {
            if !self.0 && !matches!(expr, Expression::Closure { .. }) {
                walk_expression(self, expr);
            }
        }
    }

    let mut finder = CaptureFinder::default();
    body.iter().any(|stmt| {
        finder.visit_statement(stmt);
        finder.0
    })
}

/// Body statements or non-constant argument defaults reference `request` / `application`.
fn body_or_defaults_use_named_scope(body: &[Statement], args: &[ArgumentDecl], scope: &str) -> bool {
    if body_uses_named_scope(body, scope) {
        return true;
    }
    for a in args {
        if let Some(d) = &a.default {
            if expr_uses_named_scope(d, scope) {
                return true;
            }
        }
    }
    false
}

pub(super) fn expr_uses_named_scope(expr: &Expression, scope: &str) -> bool {
    let mut v = NamedScopeFinder {
        scope: scope.to_string(),
        found: false,
    };
    v.visit_expression(expr);
    v.found
}

/// One PHP formal: `#[MetaAttr(...)] ?string $name = null`
fn emit_formal(
    a: &ArgumentDecl,
    file: &str,
    diag: &mut DiagnosticCollector,
    relax_required: bool,
    in_class: bool,
    relaxed_class_signature: bool,
) -> String {
    let pname = crate::codegen::emit_ctx::php_ident(&a.name);
    // CFC inheritance is CF-loose; PHP LSP rejects child `string $x` overriding
    // parent `$x = null` (and the reverse tighten). Skip native param types in classes.
    let native = if relaxed_class_signature {
        None
    } else {
        a.type_hint
            .as_deref()
            .map(|t| php_type_hint(t, file))
            // PHP treats most nonempty strings as true, including CF's "no".
            .filter(|t| !t.is_empty() && t != "void" && !(in_class && t == "bool"))
    };

    // PHP-first defaults: const on the signature; otherwise null (omit ≡ null).
    // In CFC methods, always default formals so overrides stay compatible across
    // the hierarchy (child must not make a parent-optional param required).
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

    // Preserve CF requirements when PHP makes a virtual method parameter optional.
    let cf_only_type = a
        .type_hint
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("any") && native.is_none());
    let meta = meta_attr(
        a.hint.as_deref(), cf_only_type, a.required && optional && relaxed_class_signature,
        &a.extra, false, None,
    )
        .map(|s| format!("{} ", s))
        .unwrap_or_default();

    format!("{}{}{}", meta, ty, core)
}

/// A generated constructor is also used for createObject(), which skips init.
/// Its formals are optional even when the CF init method requires them.
pub(super) fn native_constructor_params(
    args: &[ArgumentDecl],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    args.iter().map(|arg| emit_formal(arg, file, diag, true, true, false))
        .collect::<Vec<_>>().join(", ")
}

pub(super) fn can_forward_init_formals(args: &[ArgumentDecl], body: &[Statement]) -> bool {
    let names = args.iter().map(|arg| emit_ctx::php_ident(&arg.name)).collect();
    emit_ctx::with_formals(names, || !body_needs_arguments_bag(body))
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
    if plan.needs_application {
        w.writeln("$application = \\Cf\\ApplicationScope::bag();", None);
    }
    if plan.needs_request {
        w.writeln("$request = \\Cf\\Request::bag();", None);
    }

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
        let scope = emit_ctx::arguments_scope_php();
        let extras = if plan.needs_variadic { format!(" + {scope}") } else { String::new() };
        w.writeln(&format!("{scope} = {}{extras};", plan.formals_map), None);
    }
}

/// Identify output written directly by a body. Captured and silent bodies own their buffers.
pub fn body_writes_output(body: &[Statement]) -> bool {
    #[derive(Default)]
    struct OutputFinder(bool);

    impl Visitor for OutputFinder {
        fn visit_statement(&mut self, stmt: &Statement) {
            match stmt {
                Statement::Emit { .. } | Statement::Output { .. } | Statement::Include { .. }
                | Statement::Module { .. } | Statement::Dump { .. } | Statement::Content { .. } => {
                    self.0 = true;
                }
                Statement::FunctionDecl { .. } | Statement::SaveContent { .. }
                | Statement::Silent { .. } => {}
                _ if !self.0 => walk_statement(self, stmt),
                _ => {}
            }
        }

        fn visit_expression(&mut self, expr: &Expression) {
            if let Expression::FunctionCall { name, .. } = expr {
                if matches!(name.to_ascii_lowercase().as_str(), "writeoutput" | "echo" | "writedump") {
                    self.0 = true;
                    return;
                }
            }
            if !self.0 && !matches!(expr, Expression::Closure { .. } | Expression::InlineComponent { .. }) {
                walk_expression(self, expr);
            }
        }
    }

    let mut finder = OutputFinder::default();
    for stmt in body {
        finder.visit_statement(stmt);
    }
    finder.0
}

/// Emit native PHP return types when each return has the compatible shape.
pub fn body_conflicts_with_return_type(body: &[Statement], php_type: &str) -> bool {
    struct ReturnShape {
        is_void: bool,
        conflict: bool,
        has_break_target: bool,
    }
    impl Visitor for ReturnShape {
        fn visit_statement(&mut self, stmt: &Statement) {
            if self.conflict {
                return;
            }
            match stmt {
                Statement::Return { value, .. } | Statement::Return_ { value, .. } => {
                    self.conflict |= value.is_some() == self.is_void;
                }
                Statement::Break { .. } if !self.has_break_target => self.conflict |= !self.is_void,
                Statement::FunctionDecl { .. } | Statement::ComponentDecl { .. }
                | Statement::Lock { .. } | Statement::Thread { .. } => {}
                Statement::Loop { .. } | Statement::Switch { .. }
                | Statement::Output { query: Some(_), .. } | Statement::Output { query_expr: Some(_), .. } => {
                    let previous = std::mem::replace(&mut self.has_break_target, true);
                    walk_statement(self, stmt);
                    self.has_break_target = previous;
                }
                _ => walk_statement(self, stmt),
            }
        }

        fn visit_expression(&mut self, _expr: &Expression) {}
    }
    let mut shape = ReturnShape { is_void: php_type == "void", conflict: false, has_break_target: false };
    for stmt in body {
        shape.visit_statement(stmt);
    }
    shape.conflict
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
        if let Expression::Subscript { base, index, .. } = expr {
            if expr_gen::is_bare_arguments(base) && expr_gen::argument_formal(index).is_some() {
                return;
            }
        }
        // `structKeyExists(arguments, "formal")` / `isDefined("Arguments.formal")`
        // fold to `$formal !== null` — no bag.
        if let Expression::FunctionCall { name, args, .. } = expr {
            let n = name.to_lowercase();
            if n == "structkeyexists" || n == "structhaskey" {
                if args.len() >= 2 {
                    let a0 = match &args[0] {
                        Argument::Positional(e) | Argument::Named { value: e, .. } => e,
                    };
                    let a1 = match &args[1] {
                        Argument::Positional(e) | Argument::Named { value: e, .. } => e,
                    };
                    if expr_gen::is_bare_arguments(a0) {
                        if let Expression::StringLiteral { value, .. } = a1 {
                            if emit_ctx::is_formal(&emit_ctx::php_ident(value)) {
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
            if n == "isdefined" {
                if let Some(Argument::Positional(Expression::StringLiteral { value, .. })
                    | Argument::Named {
                        value: Expression::StringLiteral { value, .. },
                        ..
                    }) = args.first()
                {
                    if let Some(rest) = value
                        .strip_prefix("Arguments.")
                        .or_else(|| value.strip_prefix("arguments."))
                    {
                        if emit_ctx::is_formal(&emit_ctx::php_ident(rest)) {
                            return;
                        }
                        self.found = true;
                        return;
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
        if let Some((scope, path)) = query_name_reference(stmt).and_then(|name| name.split_once('.')) {
            let first = path.split('.').next().unwrap_or("");
            if scope.eq_ignore_ascii_case("arguments") && !emit_ctx::is_formal(first) {
                self.found = true;
            }
        }
        if !self.found {
            walk_statement(self, stmt);
        }
    }
}

fn query_name_reference(stmt: &Statement) -> Option<&str> {
    match stmt {
        Statement::Loop { kind: LoopKind::Query { source: QueryLoopSource::Named(name), .. }, .. }
        | Statement::Output { query: Some(name), .. } => Some(name.trim()),
        _ => None,
    }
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
                !emit_ctx::is_formal(name)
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
                    PathSegment::Field(f) => !emit_ctx::is_formal(f),
                    PathSegment::Index(index) => expr_gen::argument_formal(index).is_none(),
                }
            }
        }
        _ => false,
    }
}

pub fn body_uses_arguments_scope(body: &[Statement]) -> bool {
    body_needs_arguments_bag(body)
}

/// True when the body needs an `$arguments` map (dynamic keys, bag ops) — not for
/// known-formal access or `argumentCollection=Arguments` forwarding.
fn body_needs_arguments_bag(body: &[Statement]) -> bool {
    let mut v = ArgumentsScopeFinder { found: false };
    for s in body {
        v.visit_statement(s);
        if v.found {
            return true;
        }
    }
    false
}

/// True when callers may pass undeclared extras that must land in `...$arguments`.
/// Known formals + ArgumentCollection forward do **not** need a variadic.
fn body_needs_variadic(body: &[Statement]) -> bool {
    struct ExtrasFinder {
        found: bool,
    }
    impl Visitor for ExtrasFinder {
        fn visit_expression(&mut self, expr: &Expression) {
            if self.found {
                return;
            }
            match expr {
                // `arguments[i]` / `arguments[dyn]` — positional/dynamic extras.
                Expression::Variable {
                    scope: Some(s),
                    name,
                    path,
                    ..
                } if s.eq_ignore_ascii_case("arguments")
                    && name.is_empty()
                    && path.iter().any(|p| matches!(p, PathSegment::Index(_))) =>
                {
                    self.found = true;
                }
                Expression::Variable {
                    scope: None,
                    name,
                    path,
                    ..
                } if name.eq_ignore_ascii_case("arguments")
                    && path.iter().any(|p| matches!(p, PathSegment::Index(_))) =>
                {
                    self.found = true;
                }
                // Non-formal `arguments.foo` — undeclared key.
                Expression::Variable {
                    scope: Some(s),
                    name,
                    path,
                    ..
                } if s.eq_ignore_ascii_case("arguments") && !name.is_empty() => {
                    if !emit_ctx::is_formal(&emit_ctx::php_ident(name))
                        || path.iter().any(|p| matches!(p, PathSegment::Index(_)))
                    {
                        self.found = true;
                    } else {
                        walk_expression(self, expr);
                    }
                }
                Expression::Variable {
                    scope: None,
                    name,
                    path,
                    ..
                } if name.eq_ignore_ascii_case("arguments") && !path.is_empty() => {
                    if let PathSegment::Field(f) = &path[0] {
                        if !emit_ctx::is_formal(&emit_ctx::php_ident(f))
                            || path[1..]
                                .iter()
                                .any(|p| matches!(p, PathSegment::Index(_)))
                        {
                            self.found = true;
                            return;
                        }
                    } else {
                        self.found = true;
                        return;
                    }
                    walk_expression(self, expr);
                }
                // Bare `arguments` as a value (duplicate/serialize/…) needs extras capture.
                // Skip when it's only ArgumentCollection forward (handled by bag finder).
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
    // Variadic only if the bag is needed for something beyond formals forward.
    if !body_needs_arguments_bag(body) {
        return false;
    }
    let mut v = ExtrasFinder { found: false };
    for s in body {
        v.visit_statement(s);
        if v.found {
            return true;
        }
    }
    // Bag needed (e.g. structKeyList(arguments)) but no dynamic extras → still
    // allow undeclared named extras via variadic so the bag stays complete.
    true
}

struct NamedScopeFinder {
    scope: String,
    found: bool,
}

impl Visitor for NamedScopeFinder {
    fn visit_expression(&mut self, expr: &Expression) {
        // Closures bind their own scopes when called.
        if self.found || matches!(expr, Expression::Closure { .. }) {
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
        if let Expression::FunctionCall { name, args, .. } = expr {
            if name.eq_ignore_ascii_case("Evaluate") {
                if let Some((method, receiver, arguments)) = super::expr_gen::interpolated_evaluate_method(args) {
                    self.visit_expression(&method);
                    self.visit_expression(&receiver);
                    for arg in &arguments {
                        let value = match arg {
                            Argument::Positional(value) | Argument::Named { value, .. } => value,
                        };
                        self.visit_expression(value);
                    }
                }
            }
        }
        walk_expression(self, expr);
    }

    fn visit_statement(&mut self, stmt: &Statement) {
        // A declaration does not read its body or evaluate default expressions here.
        if self.found || matches!(stmt, Statement::FunctionDecl { .. } | Statement::ComponentDecl { .. }) {
            return;
        }
        if let Some((root, _)) = query_name_reference(stmt).and_then(|name| name.split_once('.')) {
            if root.eq_ignore_ascii_case(&self.scope) {
                self.found = true;
                return;
            }
        }
        if matches!(self.scope.as_str(), "application" | "request") {
            // Includes run in the caller's PHP scope and may use these bags.
            if matches!(stmt, Statement::Include { .. }) {
                self.found = true;
                return;
            }
            if let Statement::Param { name, name_expr, .. } = stmt {
                let path = match name_expr {
                    Some(Expression::Interpolated { parts, .. }) => match parts.first() {
                        Some(InterpolatedPart::Literal(prefix)) => prefix.as_str(),
                        _ => "",
                    },
                    Some(_) => "",
                    None => name.as_str(),
                };
                if path.split_once('.').is_some_and(|(root, _)| root.eq_ignore_ascii_case(&self.scope)) {
                    self.found = true;
                    return;
                }
            }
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

pub(super) fn template_uses_named_scope(nodes: &[TemplateNode], scope: &str) -> bool {
    let mut finder = NamedScopeFinder { scope: scope.to_owned(), found: false };
    for node in nodes {
        finder.visit_template_node(node);
        if finder.found {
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

pub(super) fn meta_attr(
    hint: Option<&str>,
    cf_type: Option<&str>,
    required: bool,
    extra: &BTreeMap<String, String>,
    declared_properties: bool,
    access: Option<&str>,
) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(access) = access {
        parts.push(format!("access: {}", php_single_quoted(access)));
    }
    if declared_properties {
        parts.push("declaredProperties: true".into());
    }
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
