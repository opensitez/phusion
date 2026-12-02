use crate::ast::nodes::*;
use crate::codegen::{emit_ctx, expr_gen, php_writer::PhpWriter};
use crate::diagnostics::{codes, DiagnosticCollector};
use std::path::Path;

/// Emit PHP for a single `Statement` node (top-level / template context).
pub fn emit_statement(stmt: &Statement, w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector) {
    emit_statement_ctx(stmt, w, file, diag, false);
}

/// Emit a statement inside a CFC / anonymous component class body.
pub fn emit_statement_in_class(
    stmt: &Statement,
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    emit_statement_ctx(stmt, w, file, diag, true);
}

fn emit_statement_ctx(stmt: &Statement, w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector, in_class: bool) {
    match stmt {
        Statement::Set { target, value, loc } => {
            // Track `depth = 3` (etc.) so include `#repeatString('../',depth)#…` folds to a static path.
            if let Expression::NumberLiteral { value: n, .. } = value {
                if let Expression::Variable {
                    name, path, ..
                } = target
                {
                    if path.is_empty() {
                        emit_ctx::note_fold_num(name, *n);
                    }
                }
            }
            let v = expr_gen::emit_expr(value, file, diag);
            match target {
                Expression::Variable {
                    scope,
                    name,
                    path,
                    ..
                } if path.is_empty() => {
                    let id = emit_ctx::php_ident(name);
                    let lower = name.to_lowercase();
                    match scope.as_deref() {
                        None | Some("") if emit_ctx::static_initializer_slot(name) => {
                            w.writeln(&format!("self::${id} = {v};"), Some(loc));
                        }
                        None | Some("") => {
                            if emit_ctx::in_class() {
                                // CFC → formal / var-local `$name`, else `$this->prop`.
                                if emit_ctx::in_function() {
                                    if emit_ctx::is_formal(&id)
                                        || emit_ctx::is_local(&id)
                                        || id.eq_ignore_ascii_case("local")
                                    {
                                        let sp = emit_ctx::formal_spelling(name)
                                            .or_else(|| emit_ctx::local_spelling(name))
                                            .unwrap_or(id);
                                        w.writeln(
                                            &format!("${} = {};", sp, v),
                                            Some(loc),
                                        );
                                    } else {
                                        w.writeln(
                                            &format!("$this->{} = {};", emit_ctx::current_component_property(name), v),
                                            Some(loc),
                                        );
                                    }
                                } else {
                                    w.writeln(
                                        &format!("$this->{} = {};", emit_ctx::current_component_property(name), v),
                                        Some(loc),
                                    );
                                }
                            } else if let Expression::Variable {
                                scope: rhs_scope,
                                name: rhs_name,
                                path: rhs_path,
                                ..
                            } = value
                            {
                                // Page: plain PHP variables — never $GLOBALS.
                                if rhs_path.is_empty()
                                    && matches!(
                                        rhs_scope.as_deref(),
                                        None | Some("") | Some("variables") | Some("local")
                                    )
                                {
                                    if let Some(php_name) = emit_ctx::lookup_udf(rhs_name) {
                                        w.writeln(
                                            &format!(
                                                "${} = \\Closure::fromCallable('{}');",
                                                id, php_name
                                            ),
                                            Some(loc),
                                        );
                                    } else {
                                        let rid = emit_ctx::php_ident(rhs_name);
                                        w.writeln(&format!("${} = ${};", id, rid), Some(loc));
                                        w.writeln(
                                            &format!(
                                                "if ((is_array(${0}) || (is_object(${0}) && !(${0} instanceof \\Closure) && !is_callable(${0}))) ) {{ ${1} = &${0}; }}",
                                                rid, id
                                            ),
                                            None,
                                        );
                                    }
                                } else {
                                    w.writeln(&format!("${} = {};", id, v), Some(loc));
                                }
                            } else {
                                w.writeln(&format!("${} = {};", id, v), Some(loc));
                            }
                        }
                        Some(s) if s.eq_ignore_ascii_case("variables") => {
                            if emit_ctx::in_class() {
                                w.writeln(
                                    &format!("$this->{} = {};", emit_ctx::current_component_property(name), v),
                                    Some(loc),
                                );
                            } else {
                                w.writeln(&format!("${} = {};", id, v), Some(loc));
                            }
                        }
                        Some(s) if s.eq_ignore_ascii_case("local") => {
                            // `var local = structNew()` replaces the local bag — never `$local['local']`.
                            if lower == "local" {
                                w.writeln(&format!("$local = {};", v), Some(loc));
                            } else {
                                // PHP function vars are already local — no `$local` bag / ref alias.
                                emit_ctx::note_local(&id);
                                w.writeln(&format!("${} = {};", id, v), Some(loc));
                                if emit_ctx::uses_local_bag() {
                                    w.writeln(&format!("if (is_array($local)) {{ $local['{lower}'] =& ${id}; }}"), None);
                                }
                            }
                        }
                        Some(s) if s.eq_ignore_ascii_case("arguments") => {
                            if let Some(sp) = emit_ctx::formal_spelling(name) {
                                w.writeln(&format!("${} = {};", sp, v), Some(loc));
                            } else {
                                w.writeln(
                                    &format!("{}['{}'] = {};", emit_ctx::arguments_scope_php(), lower, v),
                                    Some(loc),
                                );
                            }
                        }
                        Some(s) if s.eq_ignore_ascii_case("this") && emit_ctx::in_class() => {
                            w.writeln(
                                &format!("$this->{} = {};", emit_ctx::current_component_property(name), v),
                                Some(loc),
                            );
                        }
                        _ => {
                            let t = expr_gen::emit_lvalue_expr(target, file, diag);
                            w.writeln(&format!("{} = {};", t, v), Some(loc));
                        }
                    }
                }
                Expression::Variable {
                    scope,
                    name,
                    path,
                    ..
                } if !path.is_empty()
                    && scope
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case("variables")) =>
                {
                    emit_path_assignment(target, &v, w, file, diag, loc);
                }
                Expression::Variable { path, .. } if !path.is_empty() => {
                    emit_path_assignment(target, &v, w, file, diag, loc);
                }
                Expression::Subscript { base, index, .. } => {
                    // `variables[k] = v` → PHP variable-variable / instance property (no $GLOBALS).
                    let is_variables_bag = match base.as_ref() {
                        Expression::Variable {
                            scope: None,
                            name,
                            path,
                            ..
                        } if path.is_empty() && name.eq_ignore_ascii_case("variables") => true,
                        Expression::Variable {
                            scope: Some(s),
                            name,
                            path,
                            ..
                        } if path.is_empty()
                            && s.eq_ignore_ascii_case("variables")
                            && name.is_empty() =>
                        {
                            true
                        }
                        _ => false,
                    };
                    if expr_gen::is_bare_arguments(base) {
                        let target = expr_gen::emit_lvalue_expr(target, file, diag);
                        w.writeln(&format!("{target} = {v};"), Some(loc));
                    } else if is_variables_bag {
                        let i = expr_gen::emit_expr(index, file, diag);
                        if emit_ctx::in_class() {
                            if let Expression::StringLiteral { value, .. } = index.as_ref() {
                                w.writeln(
                                    &format!("$this->{} = {};", emit_ctx::current_component_property(value), v),
                                    Some(loc),
                                );
                            } else {
                                w.writeln(
                                    &format!("$this->{{(string)({})}} = {};", i, v),
                                    Some(loc),
                                );
                            }
                        } else if let Expression::StringLiteral { value, .. } = index.as_ref() {
                            let lower = value.to_lowercase();
                            w.writeln(&format!("${} = {};", lower, v), Some(loc));
                        } else {
                            w.writeln(
                                &format!("$__vn = \\strtolower((string)({})); $$__vn = {};", i, v),
                                Some(loc),
                            );
                        }
                    } else if let Expression::FieldAccess { object, field, loc: field_loc, .. } = base.as_ref() {
                        // `q.col[row] = v` via FieldAccess base.
                        let obj = expr_gen::emit_expr(object, file, diag);
                        let row = if let Some(zero) = expr_gen::fold_cf_list_index(index) {
                            (zero + 1).to_string()
                        } else {
                            expr_gen::emit_expr(index, file, diag)
                        };
                        w.writeln(
                            &format!(
                                "\\Cf\\Access::setColumnAt({}, '{}', {}, {}{});",
                                obj,
                                field.replace('\\', "\\\\").replace('\'', "\\'"),
                                row,
                                v,
                                expr_gen::preserve_key_case_argument(field_loc)
                            ),
                            Some(loc),
                        );
                    } else if let Expression::Variable {
                        scope,
                        name,
                        path,
                        loc: vloc,
                    } = base.as_ref()
                    {
                        if let Some(PathSegment::Field(f)) = path.last() {
                            let obj = if path.len() == 1 {
                                let scope_str = scope.as_deref().unwrap_or("");
                                crate::codegen::scope_map::map_scope(
                                    scope_str,
                                    name,
                                    file,
                                    vloc.start_line,
                                    vloc.start_col,
                                    diag,
                                )
                            } else {
                                expr_gen::emit_expr(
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
                            let row = if let Some(zero) = expr_gen::fold_cf_list_index(index) {
                                (zero + 1).to_string()
                            } else {
                                expr_gen::emit_expr(index, file, diag)
                            };
                            w.writeln(
                                &format!(
                                    "\\Cf\\Access::setColumnAt({}, '{}', {}, {}{});",
                                    obj,
                                    f.replace('\\', "\\\\").replace('\'', "\\'"),
                                    row,
                                    v,
                                    expr_gen::preserve_key_case_argument(vloc)
                                ),
                                Some(loc),
                            );
                        } else {
                            let b = expr_gen::emit_expr(base, file, diag);
                            let slot = expr_gen::emit_index_lvalue(&b, index, file, diag);
                            w.writeln(&format!("{} = {};", slot, v), Some(loc));
                        }
                    } else if matches!(
                        base.as_ref(),
                        Expression::Variable { .. }
                            | Expression::FieldAccess { .. }
                            | Expression::Subscript { .. }
                    ) {
                        let b = expr_gen::emit_expr(base, file, diag);
                        let slot = expr_gen::emit_index_lvalue(&b, index, file, diag);
                        w.writeln(&format!("{} = {};", slot, v), Some(loc));
                    } else {
                        // Temporaries (calls) are not PHP write slots — Access::set mutates the handle.
                        let b = expr_gen::emit_expr(base, file, diag);
                        let i = if let Some(zero) = expr_gen::fold_cf_list_index(index) {
                            (zero + 1).to_string()
                        } else {
                            expr_gen::emit_expr(index, file, diag)
                        };
                        w.writeln(
                            &format!("\\Cf\\Access::set({}, {}, {});", b, i, v),
                            Some(loc),
                        );
                    }
                }
                Expression::FieldAccess { object, field, loc: key_loc, .. } => {
                    let assignment = if has_writable_root(object) {
                        let obj = emit_ensure_lvalue_base(object, file, diag);
                        dot_assignment(&obj, field, &v, key_loc)
                    } else {
                        let obj = expr_gen::emit_expr(object, file, diag);
                        let key = expr_gen::php_field_literal(&key_loc.identifier_key(field));
                        format!("\\Cf\\Access::setProperty({obj}, {key}, {v});")
                    };
                    w.writeln(&assignment, Some(loc));
                }
                // Dynamic name: <cfset "#objectname#.#itemname#" = …> → set_variable.
                Expression::Interpolated { .. }
                | Expression::BinaryOp {
                    op: BinaryOperator::Concat,
                    ..
                } => {
                    let t = expr_gen::emit_expr(target, file, diag);
                    w.writeln(
                        &format!("{};", expr_gen::emit_set_variable(&t, &v)),
                        Some(loc),
                    );
                }
                _ => {
                    let t = expr_gen::emit_expr(target, file, diag);
                    w.writeln(&format!("{} = {};", t, v), Some(loc));
                }
            }
        }

        Statement::SetChain { targets, value, loc } => {
            let temp = emit_ctx::next_loop_tmp("__cf_assignment");
            let rhs = expr_gen::emit_expr(value, file, diag);
            w.writeln(&format!("${temp} = {rhs};"), Some(loc));
            let value = Expression::Variable { scope: Some("local".into()), name: temp.clone(), path: vec![], loc: loc.clone() };
            for target in targets.iter().rev() {
                if !matches!(target, Expression::Variable { .. } | Expression::Subscript { .. }
                    | Expression::FieldAccess { null_safe: false, .. } | Expression::Interpolated { .. }
                    | Expression::BinaryOp { op: BinaryOperator::Concat, .. })
                {
                    let loc = target.loc();
                    diag.error(codes::E001, file, loc.start_line, loc.start_col, "Invalid chained assignment target");
                    continue;
                }
                let assignment = Statement::Set { target: target.clone(), value: value.clone(), loc: loc.clone() };
                emit_statement_ctx(&assignment, w, file, diag, in_class);
            }
            w.writeln(&format!("unset(${temp});"), None);
        }

        Statement::Param {
            name,
            name_expr,
            type_hint,
            default,
            required,
            min,
            max,
            loc,
            ..
        } => {
            emit_cfparam(
                w, file, diag, loc, name, name_expr.as_ref(), type_hint.as_deref(),
                default.as_ref(), *required, min.as_ref(), max.as_ref(),
            );
        }

        Statement::Output {
            body, query, query_expr, group, group_case_sensitive, start_row, max_rows, loc,
        } => {
            emit_ctx::with_cfoutput(|| {
                let query = match (query, query_expr) {
                    (Some(name), _) => Some(named_result_lvalue(name.trim(), file, loc, diag)),
                    (None, Some(expr)) => Some(emit_dynamic_query(expr, w, file, loc, diag)),
                    (None, None) => None,
                };
                let inherited = query.is_none().then(emit_ctx::query_group).flatten();
                if let Some(query) = query.as_ref().or_else(|| inherited.as_ref().map(|(query, _, _)| query)) {
                    let own_start = emit_optional_expression(start_row.as_ref(), file, diag, "1");
                    let max = emit_optional_expression(max_rows.as_ref(), file, diag, "null");
                    let window = inherited.as_ref().map(|(_, first, last)| (first.as_str(), last.as_str()));
                    let (start, end) = window.unwrap_or((&own_start, "null"));
                    let sensitive = emit_optional_expression(group_case_sensitive.as_ref(), file, diag, "false");
                    let windows = query_windows(query, start, end, &max, group.as_deref(), &sensitive);
                    emit_ctx::with_break_target(true, || emit_cf_output_query(
                        query, group.is_some(), &windows, window.is_some(), body, w, file, diag, loc,
                    ));
                } else {
                    emit_template_nodes(body, w, file, diag, loc);
                }
            });
        }

        Statement::If { condition, consequent, alternates, else_body, loc } => {
            let cond = expr_gen::emit_condition(condition, file, diag);
            w.writeln(&format!("if ({}) {{", cond), Some(loc));
            w.indent();
            for s in consequent { emit_statement(s, w, file, diag); }
            w.dedent();
            for alt in alternates {
                let ac = expr_gen::emit_condition(&alt.condition, file, diag);
                w.writeln(&format!("}} elseif ({}) {{", ac), None);
                w.indent();
                for s in &alt.body { emit_statement(s, w, file, diag); }
                w.dedent();
            }
            if let Some(eb) = else_body {
                w.writeln("} else {", None);
                w.indent();
                for s in eb { emit_statement(s, w, file, diag); }
                w.dedent();
            }
            w.writeln("}", None);
        }

        Statement::Switch {
            discriminant,
            cases,
            default,
            loc,
        } => {
            let disc = expr_gen::emit_expr(discriminant, file, diag);
            let subject = emit_ctx::next_loop_tmp("$__cf_switch");
            w.writeln(&format!("{} = {};", subject, disc), Some(loc));
            w.writeln("switch (true) {", None);
            w.indent();
            for c in cases {
                for val in &c.values {
                    let v = expr_gen::emit_expr(val, file, diag);
                    let matches = if let Some(delimiters) = &c.delimiters {
                        let d = expr_gen::emit_expr(delimiters, file, diag);
                        format!("\\Cf\\Value::switchListMatches({}, {}, {})", subject, v, d)
                    } else {
                        format!("\\Cf\\Value::equals({}, {})", subject, v)
                    };
                    w.writeln(&format!("case {}:", matches), None);
                }
                w.indent();
                emit_ctx::with_switch_break_target(|| {
                    for s in &c.body {
                        emit_statement_ctx(s, w, file, diag, in_class);
                    }
                });
                w.dedent();
            }
            if let Some(body) = default {
                w.writeln("default:", None);
                w.indent();
                emit_ctx::with_switch_break_target(|| {
                    for s in body {
                        emit_statement_ctx(s, w, file, diag, in_class);
                    }
                });
                w.dedent();
            }
            w.dedent();
            w.writeln("}", None);
        }

        Statement::Loop { kind, body, label, loc } => {
            emit_ctx::with_loop_break_target(label.as_deref(), || emit_loop(kind, body, loc, w, file, diag));
        }

        Statement::Break { label, loc } | Statement::Continue { label, loc } => {
            let is_continue = matches!(stmt, Statement::Continue { .. });
            let keyword = if is_continue { "continue" } else { "break" };
            let level = emit_ctx::jump_level(label.as_deref(), is_continue);
            let code = match level {
                None if label.is_some() => {
                    diag.error(codes::E001, file, loc.start_line, loc.start_col,
                        &format!("Unknown loop label '{}'", label.as_deref().unwrap()));
                    return;
                }
                None => "return;".to_owned(),
                Some(1) => format!("{keyword};"),
                Some(level) => format!("{keyword} {level};"),
            };
            w.writeln(&code, Some(loc));
        }
        Statement::Retry { loc } => {
            if let Some(target) = emit_ctx::retry_target() {
                w.writeln(&format!("goto {target};"), Some(loc));
            } else {
                diag.error(codes::E001, file, loc.start_line, loc.start_col, "retry must be inside a catch block");
            }
        }

        Statement::Return { value, loc } | Statement::Return_ { value, loc } => {
            if let Some(v) = value {
                let mut pv = expr_gen::emit_expr(v, file, diag);
                if let Some(coerce) = emit_ctx::current_return_coerce() {
                    if !matches!((coerce.as_str(), v),
                        ("numeric", Expression::NumberLiteral { .. })
                        | ("boolean", Expression::BoolLiteral { .. })
                        | ("string", Expression::StringLiteral { .. }))
                    {
                        pv = format!("\\Cf\\coerce_return({}, '{}')", pv, coerce);
                    }
                }
                w.writeln(&format!("return {};", pv), Some(loc));
            } else {
                w.writeln("return;", Some(loc));
            }
        }

        Statement::FunctionDecl { name, access, return_type, output, args, is_static, is_final, is_abstract, body, hint, display_name, roles, extra, loc, .. } => {
            let private_override = in_class && !*is_static
                && matches!(access, AccessModifier::Private)
                && emit_ctx::overrides_inherited_nonprivate_method(name);
            // ColdFusion private methods are visible to derived components.
            let inherited_private = in_class && matches!(access, AccessModifier::Private)
                && !emit_ctx::current_component_is_isolated_final();
            let nested = !in_class && emit_ctx::in_function();
            let page_function = (!in_class && !nested).then(|| super::page_functions::lookup(name)).flatten();
            let page_captures = page_function.as_ref().map(|f| f.captures.as_slice()).unwrap_or_default();
            let guard = page_function.as_ref().is_some_and(|function| function.guard_repeated_include);
            let php_name = if in_class {
                emit_ctx::php_declared_ident(name)
            } else if nested {
                emit_ctx::php_ident(name)
            } else if let Some(function) = page_function.as_ref() {
                function.php_name.clone()
            } else {
                emit_ctx::register_udf(name)
            };
            let declared: Vec<String> = args.iter().map(|a| crate::codegen::emit_ctx::php_ident(&a.name)).collect();
            // CF overrides may change their parameter and return types independently.
            let relax_signature = in_class
                && (inherited_private || private_override || !matches!(access, AccessModifier::Private))
                && !emit_ctx::method_can_use_native_signature(name, *is_final);
            let ret = return_type
                .as_deref()
                .filter(|_| !relax_signature)
                .and_then(|r| {
                    let t = php_type(r);
                    if t.is_empty() || crate::codegen::udf_emit::body_conflicts_with_return_type(body, t) {
                        None
                    } else {
                        Some(format!(": {}", t))
                    }
                })
                .unwrap_or_default();
            let return_coerce = return_type.as_ref().map(|t| t.to_ascii_lowercase())
                .filter(|t| matches!(t.as_str(), "numeric" | "number" | "float" | "integer" | "int" | "boolean" | "bool")
                    || (relax_signature && t == "string"));
            let plan = crate::codegen::udf_emit::plan_udf(args, body, file, diag, relax_signature, in_class);
            let sig = &plan.signature;
            if guard {
                w.writeln(&format!("if (!function_exists('{php_name}')) {{"), Some(loc));
                w.indent();
            }
            if in_class {
                let vis = match access {
                    AccessModifier::Public | AccessModifier::Remote | AccessModifier::Package => "public",
                    AccessModifier::Private if private_override => "public",
                    AccessModifier::Private if inherited_private => "protected",
                    AccessModifier::Private => "private",
                    AccessModifier::Protected => "protected",
                };
                let remote_comment = match access {
                    AccessModifier::Remote => " /* @remote */",
                    AccessModifier::Package => " /* @package */",
                    _ => "",
                };
                let modifiers = if *is_abstract { "abstract " } else if *is_final { "final " } else { "" };
                let static_keyword = if *is_static { " static" } else { "" };
                let end = if *is_abstract { ";" } else { " {" };
                let mut attributes = extra.clone();
                if let Some(display_name) = display_name {
                    attributes.insert("displayname".into(), display_name.clone());
                }
                if let Some(roles) = roles {
                    attributes.insert("roles".into(), roles.clone());
                }
                let cf_type = return_type.as_deref().filter(|_| ret.is_empty());
                if let Some(metadata) = super::udf_emit::meta_attr(
                    hint.as_deref(), cf_type, false, &attributes, false, private_override.then_some("private"),
                ) {
                    w.writeln(&metadata, Some(loc));
                }
                w.writeln(
                    &format!("{modifiers}{vis}{static_keyword}{remote_comment} function {php_name}({sig}){ret}{end}"),
                    Some(loc),
                );
                if *is_abstract {
                    return;
                }
            } else if nested || !page_captures.is_empty() {
                // Nested script functions → closures so enclosing locals are captured.
                let use_clause = if nested {
                    expr_gen::closure_use_clause(body, &declared)
                } else {
                    let captures = page_captures.iter().map(|name| format!("&${name}"))
                        .collect::<Vec<_>>().join(", ");
                    format!(" use ({captures})")
                };
                w.writeln(
                    &format!(
                        "${0} = function({1}){2}{3} {{",
                        php_name, sig, use_clause, ret
                    ),
                    Some(loc),
                );
            } else {
                w.writeln(&format!("function {}({}){} {{", php_name, sig, ret), Some(loc));
            }
            w.indent();
            if private_override {
                let argument_scope = emit_ctx::with_formals(declared.clone(), emit_ctx::arguments_scope_php);
                let named_extras = format!("array_filter({argument_scope}, 'is_string', ARRAY_FILTER_USE_KEY)");
                let call = format!("\\Cf\\Access::inaccessiblePrivateOverride($this, __FUNCTION__, func_get_args() + {named_extras})");
                let inaccessible = if ret == ": void" {
                    format!("{call}; return;")
                } else {
                    format!("return {call};")
                };
                w.writeln(&format!("if (!\\Cf\\Access::canCallPrivateOverride($this)) {{ {inaccessible} }}"), None);
            }
            if *is_static && emit_ctx::has_static_init() {
                w.writeln("self::__cfEnsureStatic();", None);
            }
            let suppress_output = !*output && crate::codegen::udf_emit::body_writes_output(body);
            let emit_body = |w: &mut PhpWriter, diag: &mut DiagnosticCollector| {
                if suppress_output {
                    w.writeln("ob_start();", None);
                    w.writeln("try {", None);
                    w.indent();
                }
                emit_ctx::with_formals(declared.clone(), || {
                    crate::codegen::udf_emit::emit_prologue(w, args, &plan, file, diag);
                    emit_ctx::with_udf_scopes(plan.has_computed_capture, plan.needs_local, || {
                        emit_ctx::with_static_method(*is_static, || {
                            emit_ctx::with_in_function_ret(return_coerce.clone(), || {
                                for s in body {
                                    emit_statement_ctx(s, w, file, diag, in_class);
                                }
                            });
                        });
                    });
                });
                if suppress_output {
                    w.dedent();
                    w.writeln("} finally {", None);
                    w.indent();
                    w.writeln("ob_end_clean();", None);
                    w.dedent();
                    w.writeln("}", None);
                }
            };
            emit_body(w, diag);
            w.dedent();
            if nested || !page_captures.is_empty() {
                w.writeln("};", None);
            } else {
                w.writeln("}", None);
            }
            if guard {
                w.dedent();
                w.writeln("}", None);
            }
            if in_class && emit_ctx::current_component_exports_method(name) {
                w.writeln(&format!("protected function __cfMethodValue_{php_name}(): \\Closure {{"), None);
                w.indent();
                w.writeln(&format!("return \\Cf\\ComponentMethodValue::mark(function({sig}){ret} {{"), None);
                w.indent();
                emit_body(w, diag);
                w.dedent();
                w.writeln("});", None);
                w.dedent();
                w.writeln("}", None);
            }
        }

        Statement::ComponentDecl {
            name,
            extends,
            implements,
            hint: comp_hint,
            display_name: comp_display,
            properties,
            init_body,
            functions,
            static_body,
            accessors,
            loc,
            extra: comp_extra,
            ..
        } => {
            emit_ctx::clear_fold_nums();
            // CF component type name is the .cfc file stem; packages → App\{path}.
            // `Foo.template.cfc` / `application.depth2.template.cfc` → valid PHP class id.
            // Strip trailing `.template` (any case), then php_ident (dots → `_`).
            let class_name = {
                let raw = Path::new(file)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| name.clone());
                emit_ctx::php_component_ident(&raw)
            };
            // Namespace is emitted by generate() before runtime require (PHP rule).
            // Bare `extends="Greeter"` → same namespace (unqualified); dotted → \App\….
            let ext = extends
                .as_deref()
                .map(|e| format!(" extends {}", emit_ctx::app_type_in_file(e, file)))
                .unwrap_or_default();
            let struct_members = extends.is_none() && !functions.iter().any(|function| matches!(function,
                Statement::FunctionDecl { name, .. } if matches!(name.to_ascii_lowercase().as_str(),
                    "offsetexists" | "offsetget" | "offsetset" | "offsetunset")));
            let imp = if !struct_members && implements.is_empty() {
                String::new()
            } else {
                let mut list: Vec<String> = implements
                    .iter()
                    .map(|i| emit_ctx::app_type_in_file(i, file))
                    .collect();
                if struct_members {
                    list.push("\\ArrayAccess".to_owned());
                }
                format!(" implements {}", list.join(", "))
            };
            let is_persistent = emit_ctx::component_modifier(comp_extra, "persistent")
                || comp_extra
                    .keys()
                    .any(|k| k.eq_ignore_ascii_case("entityname"));
            w.writeln("#[\\AllowDynamicProperties]", None);
            let mut attributes = comp_extra.clone();
            if let Some(display_name) = comp_display {
                attributes.insert("displayname".into(), display_name.clone());
            }
            if let Some(metadata) = super::udf_emit::meta_attr(
                comp_hint.as_deref(), None, false, &attributes, true, None,
            ) {
                w.writeln(&metadata, None);
            }
            if is_persistent {
                emit_orm_entity_attrs(w, &class_name, comp_extra);
            }
            let class_modifier = if emit_ctx::component_modifier(comp_extra, "abstract") {
                "abstract "
            } else if emit_ctx::component_modifier(comp_extra, "final") {
                "final "
            } else {
                ""
            };
            w.writeln(&format!("{class_modifier}class {class_name}{ext}{imp} {{"), Some(loc));
            w.indent();
            if struct_members {
                w.writeln("use \\Cf\\ComponentMembers;", None);
            }
            // Metadata for getMetaData() comes from PHP Reflection (+ MetaAttr), not a JSON blob.
            for p in properties {
                if is_persistent {
                    emit_orm_property_attrs(w, p, file);
                }
                let metadata = super::udf_emit::meta_attr(
                    p.hint.as_deref(), p.type_hint.as_deref(), p.required, &p.extra, false, None,
                );
                w.writeln(metadata.as_deref().unwrap_or("#[\\Cf\\MetaAttr]"), None);
                let type_str = p
                    .type_hint
                    .as_deref()
                    .map(|t| format!("/** @var {} */ ", t))
                    .unwrap_or_default();
                let default_str = p
                    .default
                    .as_ref()
                    .filter(|default| default_is_php_constant(default))
                    .map(|d| {
                        format!(
                            " = {}",
                            emit_typed_default(d, p.type_hint.as_deref(), file, diag)
                        )
                    })
                    .unwrap_or_default();
                // A CF property without a default is metadata until it is assigned.
                // Use the same PHP type for every field so redeclarations can change defaults.
                w.writeln(
                    &format!("{}public mixed ${}{};", type_str, emit_ctx::php_declared_ident(&p.name), default_str),
                    Some(&p.loc),
                );
            }
            if is_persistent {
                let class = format!("\\{}\\{class_name}", emit_ctx::app_namespace_for_file(file));
                emit_implicit_orm_owners(w, &class);
            }
            emit_static_init(static_body, w, file, diag);
            w.blank_line();
            let initializer = functions.iter().find_map(|function| match function {
                Statement::FunctionDecl { name, args, body, is_static: false, .. }
                    if name.eq_ignore_ascii_case("init") => Some((name, args, body)),
                _ => None,
            });
            let declares_init = initializer.is_some();
            let forwards_init = declares_init || extends.is_some();
            let native_init = initializer.filter(|(_, args, body)| {
                emit_ctx::current_component_is_isolated_final() && !args.is_empty()
                    && crate::codegen::udf_emit::can_forward_init_formals(args, body)
            });
            let params = if let Some((_, args, _)) = native_init {
                crate::codegen::udf_emit::native_constructor_params(args, file, diag)
            } else if forwards_init {
                "...$args".to_owned()
            } else {
                String::new()
            };
            w.writeln(&format!("public function __construct({}) {{", params), None);
            w.indent();
            if extends.is_some() {
                // Run the parent pseudo-constructor (variables/this state); init args are
                // handled below by this class's own init forwarding, not the parent's.
                w.writeln("parent::__construct();", None);
            }
            if !static_body.is_empty() {
                w.writeln("self::__cfEnsureStatic();", None);
            }
            for (scope, class) in [("application", "ApplicationScope"), ("request", "Request")] {
                if crate::codegen::udf_emit::body_uses_named_scope(init_body, scope)
                    || properties.iter().filter_map(|p| p.default.as_ref())
                        .any(|expr| crate::codegen::udf_emit::expr_uses_named_scope(expr, scope))
                {
                    w.writeln(&format!("${scope} = \\Cf\\{class}::bag();"), None);
                }
            }
            emit_ctx::with_in_class(true, || {
                for property in properties {
                    if let Some(default) = property.default.as_ref().filter(|d| !default_is_php_constant(d)) {
                        let value = emit_typed_default(default, property.type_hint.as_deref(), file, diag);
                        let field = emit_ctx::php_declared_ident(&property.name);
                        w.writeln(&format!("$this->{field} = {value};"), Some(&property.loc));
                    }
                }
                for s in init_body {
                    emit_statement_ctx(s, w, file, diag, true);
                }
            });
            if let Some((name, args, _)) = native_init {
                let name = emit_ctx::php_declared_ident(name);
                let arguments = args.iter().map(|arg| format!("${}", emit_ctx::php_ident(&arg.name)))
                    .collect::<Vec<_>>().join(", ");
                w.writeln(&format!("if (func_num_args() > 0) {{ $this->{name}({arguments}); }}"), None);
            } else if let Some((name, _, _)) = initializer {
                let name = emit_ctx::php_declared_ident(name);
                w.writeln(&format!("if ($args !== []) {{ $this->{name}(...$args); }}"), None);
            } else if forwards_init {
                w.writeln("if ($args !== [] && method_exists($this, 'init')) { $this->init(...$args); }", None);
            }
            w.dedent();
            w.writeln("}", None);
            emit_property_accessors(properties, functions, *accessors, w);
            let has_missing = functions.iter().any(|f| matches!(f,
                Statement::FunctionDecl { name, .. } if name.eq_ignore_ascii_case("onMissingMethod")));
            if has_missing {
                w.blank_line();
                w.writeln("public function __call($name, $args) {", None);
                w.indent();
                w.writeln("if (($method = \\Cf\\Access::injectedMethod($this, $name)) !== null) { return \\Cf\\apply($method, $args); }", None);
                w.writeln("return $this->onMissingMethod($name, \\Cf\\missing_method_args($args));", None);
                w.dedent();
                w.writeln("}", None);
            }
            if !functions.is_empty() {
                w.blank_line();
            }
            emit_ctx::with_static_init(!static_body.is_empty(), || {
                emit_ctx::with_in_class(true, || {
                    for f in functions {
                        emit_statement_ctx(f, w, file, diag, true);
                    }
                });
            });
            w.dedent();
            w.writeln("}", None);
            if is_persistent {
                let namespace = emit_ctx::app_namespace_for_file(file);
                let fqcn = format!("\\{namespace}\\{class_name}");
                let ename = comp_extra
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("entityname"))
                    .map(|(_, v)| v.as_str())
                    .filter(|s| !s.is_empty());
                match ename {
                    Some(en) => w.writeln(
                        &format!(
                            "if (\\class_exists('\\\\Cf\\\\Orm', false)) {{ \\Cf\\Orm::registerEntity({}::class, '{}'); }}",
                            fqcn,
                            en.replace('\'', "\\'")
                        ),
                        None,
                    ),
                    None => w.writeln(
                        &format!(
                            "if (\\class_exists('\\\\Cf\\\\Orm', false)) {{ \\Cf\\Orm::registerEntity({}::class); }}",
                            fqcn
                        ),
                        None,
                    ),
                }
            }
        }

        Statement::InterfaceDecl { name, extends, functions, loc, .. } => {
            let iface_name = {
                let raw = Path::new(file)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| name.clone());
                emit_ctx::php_component_ident(&raw)
            };
            let ext = if extends.is_empty() {
                String::new()
            } else {
                let list: Vec<String> = extends
                    .iter()
                    .map(|e| emit_ctx::app_type_in_file(e, file))
                    .collect();
                format!(" extends {}", list.join(", "))
            };
            w.writeln(&format!("interface {}{} {{", iface_name, ext), Some(loc));
            w.indent();
            for f in functions {
                if let Statement::FunctionDecl { name: fname, access, loc: floc, .. } = f {
                    // Contract is name-only; CFC implementations all accept `...$arguments`.
                    let _ = access;
                    w.writeln(
                        &format!("public function {}(...$arguments);", emit_ctx::php_declared_ident(fname)),
                        Some(floc),
                    );
                }
            }
            w.dedent();
            w.writeln("}", None);
        }

        // `<cfproperty>` outside a component body has no runtime effect.
        Statement::Property { .. } => {}

        Statement::Try { body, catches, finally, loc } => {
            // PHP forbids `try {}` with neither catch nor finally — unwrap empty-catch tries.
            if catches.is_empty() && finally.is_none() {
                for s in body {
                    emit_statement(s, w, file, diag);
                }
            } else if catches.is_empty() {
                w.writeln("try {", Some(loc));
                w.indent();
                for s in body {
                    emit_statement(s, w, file, diag);
                }
                w.dedent();
                if let Some(fin) = finally {
                    w.writeln("} finally {", None);
                    w.indent();
                    for s in fin {
                        emit_statement(s, w, file, diag);
                    }
                    w.dedent();
                }
                w.writeln("}", None);
            } else {
                let retry = catches.iter().any(|catch| contains_retry(&catch.body))
                    .then(|| emit_ctx::next_loop_tmp("__cf_retry"));
                let wrap_finally = retry.is_some() && finally.is_some();
                if wrap_finally {
                    w.writeln("try {", Some(loc));
                    w.indent();
                }
                if let Some(label) = &retry {
                    w.writeln(&format!("{label}:"), Some(loc));
                }
                w.writeln("try {", Some(loc));
                w.indent();
                for s in body {
                    emit_statement(s, w, file, diag);
                }
                w.dedent();
                emit_try_catches(catches, retry.as_deref(), w, file, diag);
                if wrap_finally {
                    w.writeln("}", None);
                    w.dedent();
                }
                if let Some(fin) = finally {
                    w.writeln("} finally {", None);
                    w.indent();
                    for s in fin {
                        emit_statement(s, w, file, diag);
                    }
                    w.dedent();
                }
                w.writeln("}", None);
            }
        }

        Statement::Throw {
            cf_type,
            message,
            detail,
            error_code,
            extended_info,
            loc,
        } => {
            // Lone positional struct/object → Exception::from (preserves type/message/…).
            let structish = matches!(
                message,
                Some(Expression::StructLiteral { .. })
                    | Some(Expression::Variable { .. })
                    | Some(Expression::FunctionCall { .. })
                    | Some(Expression::New { .. })
            ) && detail.is_none()
                && error_code.is_none()
                && extended_info.is_none()
                && cf_type.eq_ignore_ascii_case("Application");
            if structish {
                if let Some(expr) = message {
                    // String literals are messages, not exception structs.
                    if !matches!(expr, Expression::StringLiteral { .. }) {
                        let e = expr_gen::emit_expr(expr, file, diag);
                        w.writeln(
                            &format!("throw \\Cf\\Exception::from({});", e),
                            Some(loc),
                        );
                        return;
                    }
                }
            }
            let msg = message
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "\"\"".to_string());
            let det = detail
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "\"\"".to_string());
            let code = error_code
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "\"\"".to_string());
            let ext = extended_info
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "\"\"".to_string());
            let ty = cf_type.replace('\\', "\\\\").replace('\'', "\\'");
            w.writeln(
                &format!(
                    "throw new \\Cf\\Exception('{}', {}, {}, {}, {});",
                    ty, msg, det, code, ext
                ),
                Some(loc),
            );
        }

        Statement::AppendQuerySql { fragment, .. } => {
            emit_query_body(std::slice::from_ref(fragment.as_ref()), w, file, diag);
        }

        Statement::Query {
            name,
            datasource,
            attribute_collection,
            result,
            dbtype,
            max_rows,
            timeout,
            cached_within,
            cached_after,
            return_type,
            body,
            loc,
            ..
        } => {
            emit_cf_query(
                name.as_deref(),
                datasource.as_ref(),
                attribute_collection.as_ref(),
                result.as_deref(),
                dbtype.as_deref(),
                max_rows.as_ref(),
                timeout.as_ref(),
                cached_within.as_ref(),
                cached_after.as_ref(),
                return_type.as_deref(),
                body,
                loc,
                w,
                file,
                diag,
            );
        }

        Statement::StoredProc {
            procedure,
            datasource,
            result,
            return_code,
            params,
            results,
            loc,
        } => {
            emit_stored_proc(
                procedure,
                datasource.as_ref(),
                result.as_deref(),
                *return_code,
                params,
                results,
                loc,
                w,
                file,
                diag,
            );
        }

        Statement::DbInfo {
            name,
            info_type,
            attribute_collection,
            datasource,
            table,
            pattern,
            dbname,
            loc,
        } => {
            let attrs = attribute_collection.as_ref().map(|expr| {
                let value = expr_gen::emit_expr(expr, file, diag);
                let local = emit_ctx::next_loop_tmp("$__cf_dbinfo_attrs");
                w.writeln(&format!("{} = \\Cf\\arg_collection({});", local, value), Some(loc));
                local
            });
            let mut option = |expr: Option<&Expression>, key: &str, default: &str| {
                if let Some(expr) = expr {
                    expr_gen::emit_expr(expr, file, diag)
                } else if let Some(attrs) = &attrs {
                    format!("{}['{}'] ?? {}", attrs, key, default)
                } else {
                    default.to_owned()
                }
            };
            let ds = option(datasource.as_ref(), "datasource", "null");
            let typ = option(info_type.as_ref(), "type", "'tables'");
            let table = option(table.as_ref(), "table", "null");
            let pattern = option(pattern.as_ref(), "pattern", "null");
            let dbname = option(dbname.as_ref(), "dbname", "null");
            let target = match name {
                Some(Expression::StringLiteral { value, .. }) => {
                    if value.contains('.') {
                        cfparam_target(value, file, loc, diag)
                    } else {
                        super::scope_map::map_scope_lvalue("", value, file, loc.start_line, loc.start_col, diag)
                    }
                }
                None if attrs.is_none() => {
                    super::scope_map::map_scope_lvalue("", "dbinfo", file, loc.start_line, loc.start_col, diag)
                }
                _ => format!("${{strtolower((string) ({}))}}", option(name.as_ref(), "name", "'dbinfo'")),
            };
            w.writeln(
                &format!(
                    "{} = \\Cf\\dbinfo(\\Cf\\Datasources::get({}), {}, {}, {}, {});",
                    target, ds, typ, table, pattern, dbname
                ),
                Some(loc),
            );
        }

        Statement::Insert {
            datasource,
            table,
            form_fields,
            loc,
            ..
        } => {
            let ds = match datasource {
                Some(e) => expr_gen::emit_expr(e, file, diag),
                None => "null".to_string(),
            };
            let fields = form_fields
                .as_deref()
                .map(|s| format!("'{}'", s.replace('\'', "\\'")))
                .unwrap_or_else(|| "null".to_string());
            w.writeln(
                &format!(
                    "\\Cf\\form_insert(\\Cf\\Datasources::get({}), '{}', {});",
                    ds,
                    table.replace('\'', "\\'"),
                    fields
                ),
                Some(loc),
            );
        }

        Statement::Update {
            datasource,
            table,
            form_fields,
            loc,
            ..
        } => {
            let ds = match datasource {
                Some(e) => expr_gen::emit_expr(e, file, diag),
                None => "null".to_string(),
            };
            let fields = form_fields
                .as_deref()
                .map(|s| format!("'{}'", s.replace('\'', "\\'")))
                .unwrap_or_else(|| "null".to_string());
            w.writeln(
                &format!(
                    "\\Cf\\form_update(\\Cf\\Datasources::get({}), '{}', {});",
                    ds,
                    table.replace('\'', "\\'"),
                    fields
                ),
                Some(loc),
            );
        }

        Statement::Include { template, run_once, loc } => {
            let path = if let Some(lit) = fold_include_template(template) {
                emit_static_include_arg(&lit, file)
            } else {
                let value = expr_gen::emit_expr(template, file, diag);
                if let Some(lit) = strip_string_quotes(&value).filter(|p| !p.is_empty()) {
                    emit_static_include_arg(lit, file)
                } else {
                    format!("\\Cf\\mapped_include({value}, __DIR__)")
                }
            };
            match run_once.as_ref().map(constant_tag_flag) {
                None | Some(Some(false)) => w.writeln(&format!("include {path};"), Some(loc)),
                Some(Some(true)) => w.writeln(&format!("include_once {path};"), Some(loc)),
                Some(None) => {
                    let resolved = emit_ctx::next_loop_tmp("$__cf_include");
                    w.writeln(&format!("{resolved} = {path};"), Some(loc));
                    let condition = expr_gen::emit_condition(run_once.as_ref().unwrap(), file, diag);
                    w.writeln(&format!("if ({condition}) {{"), Some(loc));
                    w.indent();
                    w.writeln(&format!("include_once {resolved};"), None);
                    w.dedent();
                    w.writeln("} else {", None);
                    w.indent();
                    w.writeln(&format!("include {resolved};"), None);
                    w.dedent();
                    w.writeln("}", None);
                }
            }
        }

        Statement::Abort { status_code, message: _, loc } => {
            let status = status_code
                .as_ref()
                .map(|sc| expr_gen::emit_expr(sc, file, diag))
                .unwrap_or_else(|| "null".to_string());
            w.writeln(
                &format!("\\Cf\\cf_abort({}, 'abort');", status),
                Some(loc),
            );
        }

        Statement::Location { url, status_code, loc, .. } => {
            let target = expr_gen::emit_expr(url, file, diag);
            let status = status_code.as_ref().map_or_else(|| "302".to_owned(), |expr| {
                let status = expr_gen::emit_expr(expr, file, diag);
                format!("(int) ({status})")
            });
            w.writeln(&format!("header('Location: ' . \\Cf\\normalize_cf_ext_in_path({target}), true, {status});"), Some(loc));
            w.writeln("exit;", None);
        }

        Statement::Lock { name, scope, timeout, lock_type, body, loc } => {
            let name_php = name
                .as_ref()
                .map(|n| expr_gen::emit_expr(n, file, diag))
                .unwrap_or_else(|| "'__cf_lock'".to_string());
            let timeout_php = timeout
                .as_ref()
                .map(|t| expr_gen::emit_expr(t, file, diag))
                .unwrap_or_else(|| "30".to_string());
            let typ = lock_type.replace('\'', "\\'");
            let scope_php = scope
                .as_deref()
                .unwrap_or("")
                .replace('\'', "\\'");
            let release = emit_ctx::next_loop_tmp("$__cf_unlock");
            w.writeln(
                &format!(
                    "{release} = \\Cf\\Lock::acquire({name_php}, {timeout_php}, '{typ}', '{scope_php}');"
                ),
                Some(loc),
            );
            w.writeln("try {", None);
            w.indent();
            for s in body {
                emit_statement(s, w, file, diag);
            }
            w.dedent();
            w.writeln("} finally {", None);
            w.indent();
            w.writeln(&format!("{release}();"), None);
            w.dedent();
            w.writeln("}", None);
        }

        Statement::Transaction {
            action,
            isolation,
            body,
            loc,
        } => {
            w.writeln("$pdo = \\Cf\\Datasources::get(null);", Some(loc));
            if let Some(iso) = isolation {
                if matches!(action, TransactionAction::Begin) {
                    w.writeln(
                        &format!(
                            "\\Cf\\tx_isolation($pdo, '{}');",
                            iso.replace('\'', "\\'")
                        ),
                        None,
                    );
                }
            }
            match action {
                TransactionAction::Begin => w.writeln("$pdo->beginTransaction();", None),
                TransactionAction::Commit => w.writeln("$pdo->commit();", None),
                TransactionAction::Rollback => w.writeln("$pdo->rollBack();", None),
            }
            for s in body {
                emit_statement(s, w, file, diag);
            }
        }

        Statement::Application { attributes, loc } => {
            let parts = attributes.iter().filter(|(name, _)| name != "action").map(|(name, value)| {
                let key = name.replace('\\', "\\\\").replace('\'', "\\'");
                let value = match value {
                    Expression::StringLiteral { value, .. } => format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'")),
                    value => expr_gen::emit_expr(value, file, diag),
                };
                format!("'{key}'=>{value}")
            }).collect::<Vec<_>>();
            w.writeln(&format!("\\Cf\\Config::apply([{}]);", parts.join(", ")), Some(loc));
            w.writeln("$application = \\Cf\\ApplicationScope::bag();", None);
            w.writeln("$request = \\Cf\\Request::bag();", None);
        }

        Statement::Http { method, url, username, password, timeout, result, params, options, loc } => {
            let u = emit_ctx::with_preserved_template_paths(|| expr_gen::emit_expr(url, file, diag));
            let meth = if method.is_empty() {
                "GET".to_string()
            } else {
                method.replace('\'', "\\'")
            };
            let mut opts = options.iter().map(|(key, value)| {
                format!("'{key}' => {}", expr_gen::emit_expr(value, file, diag))
            }).collect::<Vec<_>>();
            if let Some(t) = timeout {
                opts.push(format!(
                    "'timeout' => {}",
                    expr_gen::emit_expr(t, file, diag)
                ));
            }
            if let Some(un) = username {
                opts.push(format!(
                    "'username' => {}",
                    expr_gen::emit_expr(un, file, diag)
                ));
            }
            if let Some(pw) = password {
                opts.push(format!(
                    "'password' => {}",
                    expr_gen::emit_expr(pw, file, diag)
                ));
            }
            let mut param_parts: Vec<String> = Vec::new();
            for param in params {
                let pv = expr_gen::emit_expr(&param.value, file, diag);
                let pt = param.param_type.replace('\'', "\\'");
                let pn = param
                    .name
                    .as_deref()
                    .unwrap_or("")
                    .replace('\'', "\\'");
                param_parts.push(format!(
                    "['type' => '{}', 'name' => '{}', 'value' => {}]",
                    pt, pn, pv
                ));
            }
            if !param_parts.is_empty() {
                opts.push(format!("'params' => [{}]", param_parts.join(", ")));
            }
            let opts_php = format!("[{}]", opts.join(", "));
            let result_var = named_result_lvalue(result.as_deref().unwrap_or("cfhttp"), file, loc, diag);
            w.writeln(
                &format!(
                    "{} = \\Cf\\Http::run('{}', {}, {});",
                    result_var, meth, u, opts_php
                ),
                Some(loc),
            );
        }

        Statement::File {
            action,
            file: file_path,
            output,
            source,
            destination,
            variable,
            result,
            filefield,
            nameconflict,
            accept,
            strict,
            allowed_extensions,
            loc,
        } => {
            let fp = file_path.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            let out = output.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            let src = source.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            let dst = destination.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            match action {
                FileAction::Read => {
                    let var = named_result_lvalue(variable.as_deref().unwrap_or("__file_content"), file, loc, diag);
                    w.writeln(
                        &format!("{} = \\Cf\\file_read({});", var, fp.unwrap_or_default()),
                        Some(loc),
                    );
                }
                FileAction::Write => {
                    w.writeln(
                        &format!(
                            "\\Cf\\file_write({}, {});",
                            fp.unwrap_or_default(),
                            out.unwrap_or_default()
                        ),
                        Some(loc),
                    );
                }
                FileAction::Append => {
                    w.writeln(
                        &format!(
                            "\\Cf\\file_append({}, {});",
                            fp.unwrap_or_default(),
                            out.unwrap_or_default()
                        ),
                        Some(loc),
                    );
                }
                FileAction::Delete => {
                    w.writeln(
                        &format!("\\Cf\\file_delete({});", fp.unwrap_or_default()),
                        Some(loc),
                    );
                }
                FileAction::Move | FileAction::Rename => {
                    w.writeln(
                        &format!(
                            "\\Cf\\file_move({}, {});",
                            src.unwrap_or_default(),
                            dst.unwrap_or_default()
                        ),
                        Some(loc),
                    );
                }
                FileAction::Copy => {
                    w.writeln(
                        &format!(
                            "\\Cf\\file_copy({}, {});",
                            src.unwrap_or_default(),
                            dst.unwrap_or_default()
                        ),
                        Some(loc),
                    );
                }
                FileAction::Upload | FileAction::UploadAll => {
                    let mut args = vec![format!("destination: {}", dst.unwrap_or_else(|| "''".into()))];
                    let helper = if matches!(action, FileAction::Upload) {
                        let field = filefield.as_ref()
                            .map(|e| expr_gen::emit_expr(e, file, diag))
                            .unwrap_or_else(|| "null".into());
                        args.push(format!("filefield: {}", field));
                        "file_upload"
                    } else {
                        "file_upload_all"
                    };
                    for (name, value) in [
                        ("nameconflict", nameconflict),
                        ("accept", accept),
                        ("allowedextensions", allowed_extensions),
                    ] {
                        if let Some(value) = value {
                            args.push(format!("{}: {}", name, expr_gen::emit_expr(value, file, diag)));
                        }
                    }
                    let strict = strict.as_ref()
                        .map(|e| expr_gen::emit_expr(e, file, diag))
                        .unwrap_or_else(|| "true".into());
                    args.push(format!("strict: {}", strict));
                    let call = format!("\\Cf\\{}({})", helper, args.join(", "));
                    let result_var = result
                        .as_deref()
                        .or(variable.as_deref())
                        .unwrap_or("cffile");
                    let target = named_result_lvalue(result_var, file, loc, diag);
                    w.writeln(&format!("{} = {};", target, call), Some(loc));
                }
            }
        }

        Statement::Directory {
            action,
            directory,
            name,
            filter,
            new_directory,
            recurse,
            loc,
        } => {
            let dir = expr_gen::emit_expr(directory, file, diag);
            match action {
                DirectoryAction::List => {
                    let var = named_result_lvalue(name.as_deref().unwrap_or("__dir_list"), file, loc, diag);
                    let filt = filter
                        .as_ref()
                        .map(|e| expr_gen::emit_expr(e, file, diag))
                        .unwrap_or_else(|| "''".to_string());
                    let rec = if *recurse { "true" } else { "false" };
                    w.writeln(
                        &format!(
                            "{} = \\Cf\\directory_list({}, {}, 'query', {});",
                            var, dir, rec, filt
                        ),
                        Some(loc),
                    );
                }
                DirectoryAction::Create => {
                    w.writeln(
                        &format!("\\Cf\\directory_create({}, true);", dir),
                        Some(loc),
                    );
                }
                DirectoryAction::Delete => {
                    let rec = if *recurse { "true" } else { "false" };
                    w.writeln(
                        &format!("\\Cf\\directory_delete({}, {});", dir, rec),
                        Some(loc),
                    );
                }
                DirectoryAction::Rename => {
                    let nd = new_directory
                        .as_ref()
                        .map(|e| expr_gen::emit_expr(e, file, diag))
                        .unwrap_or_default();
                    w.writeln(&format!("\\Cf\\file_move({}, {});", dir, nd), Some(loc));
                }
            }
        }

        Statement::Mail {
            to,
            from,
            subject,
            mail_type,
            server,
            port,
            cc,
            bcc,
            replyto,
            charset,
            body,
            params,
            loc,
        } => {
            let mut opts: Vec<String> = vec![
                format!("'to' => {}", expr_gen::emit_expr(to, file, diag)),
                format!("'from' => {}", expr_gen::emit_expr(from, file, diag)),
                format!("'subject' => {}", expr_gen::emit_expr(subject, file, diag)),
                format!(
                    "'type' => '{}'",
                    mail_type.replace('\'', "\\'")
                ),
            ];
            if let Some(e) = server {
                opts.push(format!("'server' => {}", expr_gen::emit_expr(e, file, diag)));
            }
            if let Some(e) = port {
                opts.push(format!("'port' => {}", expr_gen::emit_expr(e, file, diag)));
            }
            if let Some(e) = cc {
                opts.push(format!("'cc' => {}", expr_gen::emit_expr(e, file, diag)));
            }
            if let Some(e) = bcc {
                opts.push(format!("'bcc' => {}", expr_gen::emit_expr(e, file, diag)));
            }
            if let Some(e) = replyto {
                opts.push(format!(
                    "'replyto' => {}",
                    expr_gen::emit_expr(e, file, diag)
                ));
            }
            if let Some(e) = charset {
                opts.push(format!(
                    "'charset' => {}",
                    expr_gen::emit_expr(e, file, diag)
                ));
            }
            let mut param_parts: Vec<String> = Vec::new();
            for p in params {
                let mut parts: Vec<String> = Vec::new();
                if let Some(n) = &p.name {
                    parts.push(format!("'name' => {}", expr_gen::emit_expr(n, file, diag)));
                }
                if let Some(v) = &p.value {
                    parts.push(format!("'value' => {}", expr_gen::emit_expr(v, file, diag)));
                }
                if let Some(f) = &p.file {
                    parts.push(format!("'file' => {}", expr_gen::emit_expr(f, file, diag)));
                }
                param_parts.push(format!("[{}]", parts.join(", ")));
            }
            let parts = emit_ctx::next_loop_tmp("$__cf_mail_parts");
            w.writeln(&format!("{parts} = [];"), Some(loc));
            let contents = emit_ctx::with_mail_parts(&parts, || emit_buffered_body(body, w, file, diag, loc));
            w.writeln(
                &format!(
                    "\\Cf\\Mail::send([{}], {contents}, [{}], {parts});",
                    opts.join(", "),
                    param_parts.join(", ")
                ),
                None,
            );
        }
        Statement::MailPart { media_type, charset, wrap_text, body, loc } => {
            let Some(parts) = emit_ctx::mail_parts_target() else {
                diag.error(codes::E002, file, loc.start_line, loc.start_col, "cfmailpart must be inside cfmail");
                return;
            };
            let part = emit_ctx::next_loop_tmp("$__cf_mail_part");
            let media_type = expr_gen::emit_expr(media_type, file, diag);
            let mut attrs = vec![format!("'type' => {media_type}")];
            for (name, expr) in [("charset", charset), ("wrapText", wrap_text)] {
                if let Some(expr) = expr {
                    attrs.push(format!("'{name}' => {}", expr_gen::emit_expr(expr, file, diag)));
                }
            }
            w.writeln(&format!("{part} = [{}];", attrs.join(", ")), Some(loc));
            let contents = emit_buffered_body(body, w, file, diag, loc);
            w.writeln(&format!("{part}['body'] = {contents};"), None);
            w.writeln(&format!("{parts}[] = {part};"), None);
        }

        Statement::Dump { var, label, loc } => {
            let v = expr_gen::emit_expr(var, file, diag);
            if let Some(l) = label {
                let lv = expr_gen::emit_expr(l, file, diag);
                w.writeln(
                    &format!("\\Cf\\write_dump({}, {});", v, lv),
                    Some(loc),
                );
            } else {
                w.writeln(&format!("\\Cf\\write_dump({});", v), Some(loc));
            }
        }

        Statement::Log { text, loc, .. } => {
            let tv = expr_gen::emit_expr(text, file, diag);
            w.writeln(&format!("error_log({});", tv), Some(loc));
        }

        Statement::Flush { loc, .. } => {
            w.writeln("if (ob_get_level() > 0) { ob_flush(); }", Some(loc));
            w.writeln("flush();", None);
        }

        Statement::Header { name, name_expr, value, status_code, loc, .. } => {
            if let Some(sc) = status_code {
                let scv = expr_gen::emit_expr(sc, file, diag);
                w.writeln(&format!("http_response_code({});", scv), Some(loc));
            }
            if let Some(value) = value {
                let value = expr_gen::emit_string(value, file, diag);
                if let Some(name) = name {
                    let replace = if name.eq_ignore_ascii_case("set-cookie") { ", false" } else { "" };
                    let name = name.replace('\\', "\\\\").replace('\'', "\\'");
                    w.writeln(&format!("header('{name}: ' . {value}{replace});"), Some(loc));
                } else if let Some(name) = name_expr {
                    let name = expr_gen::emit_string(name, file, diag);
                    let header = emit_ctx::next_loop_tmp("$__cf_header_name");
                    w.writeln(&format!("{header} = {name};"), Some(loc));
                    w.writeln(&format!("header({header} . ': ' . {value}, strcasecmp({header}, 'set-cookie') !== 0);"), Some(loc));
                }
            }
        }

        Statement::Cookie { name, value, expires, domain, path, secure, httponly, loc } => {
            let n = expr_gen::emit_expr(name, file, diag);
            let v = expr_gen::emit_expr(value, file, diag);
            let exp = expires.as_ref().map(|e| expr_gen::emit_expr(e, file, diag)).unwrap_or_else(|| "0".to_string());
            let d = domain.as_ref().map(|e| expr_gen::emit_expr(e, file, diag)).unwrap_or_else(|| "\"\"".to_string());
            let p = path.as_ref().map(|e| expr_gen::emit_expr(e, file, diag)).unwrap_or_else(|| "\"/\"".to_string());
            w.writeln(&format!(
                "setcookie({}, {}, ['expires' => {}, 'path' => {}, 'domain' => {}, 'secure' => {}, 'httponly' => {}]);",
                n, v, exp, p, d,
                if *secure { "true" } else { "false" },
                if *httponly { "true" } else { "false" }
            ), Some(loc));
        }

        Statement::Content {
            content_type,
            reset,
            file: content_file,
            delete_file,
            filename,
            variable,
            loc,
            ..
        } => {
            let mut parts: Vec<String> = Vec::new();
            if let Some(ct) = content_type {
                parts.push(format!(
                    "'type' => {}",
                    expr_gen::emit_expr(ct, file, diag)
                ));
            }
            for (name, value) in [("reset", reset), ("deletefile", delete_file)] {
                if let Some(value) = value {
                    parts.push(format!("'{name}' => {}", expr_gen::emit_expr(value, file, diag)));
                }
            }
            if let Some(cf) = content_file {
                parts.push(format!(
                    "'file' => {}",
                    expr_gen::emit_expr(cf, file, diag)
                ));
            }
            if let Some(fnm) = filename {
                parts.push(format!(
                    "'filename' => {}",
                    expr_gen::emit_expr(fnm, file, diag)
                ));
            }
            if let Some(var) = variable {
                // CF: variable="rtfBody" is a variable *name* when a string literal.
                let var_php = match var {
                    Expression::StringLiteral { value, .. } => {
                        format!("${}", value.to_lowercase())
                    }
                    other => expr_gen::emit_expr(other, file, diag),
                };
                parts.push(format!("'variable' => {}", var_php));
            }
            w.writeln(
                &format!("\\Cf\\Content::run([{}]);", parts.join(", ")),
                Some(loc),
            );
        }

        Statement::Emit { expr, loc } => {
            let value = expr_gen::emit_string(expr, file, diag);
            w.writeln(&format!("echo {};", value), Some(loc));
        }

        Statement::Expr { expr, loc } => {
            if !emit_ctx::in_class() && !emit_ctx::in_function() {
                if let Expression::MethodCall { object, method, args, .. } = expr {
                    if matches!(object.as_ref(), Expression::Variable { scope: None, name, path, .. }
                        if path.is_empty() && name.eq_ignore_ascii_case("variables"))
                        && method.eq_ignore_ascii_case("append")
                    {
                        let (source, overwrite) = match args.as_slice() {
                            [Argument::Positional(source)] => (Some(source), "EXTR_OVERWRITE".to_owned()),
                            [Argument::Positional(source), Argument::Positional(overwrite)] => (
                                Some(source),
                                format!("({}) ? EXTR_OVERWRITE : EXTR_SKIP", expr_gen::emit_condition(overwrite, file, diag)),
                            ),
                            _ => (None, String::new()),
                        };
                        if let Some(source) = source {
                            let source = expr_gen::emit_expr(source, file, diag);
                            w.writeln(&format!("extract(\\Cf\\template_variable_slots({source}), {overwrite});"), Some(loc));
                            return;
                        }
                    }
                }
            }
            if let Expression::FunctionCall { name, args, .. } = expr {
                // Script `cfinvoke(component=…, method=…, returnvariable=…, …)` —
                // not a real PHP builtin; expand like `<cfinvoke>`.
                if name.eq_ignore_ascii_case("cfinvoke") {
                    emit_script_cfinvoke(args, w, file, diag, loc);
                } else {
                    let e = expr_gen::emit_expr(expr, file, diag);
                    w.writeln(&format!("{};", e), Some(loc));
                }
            } else {
                let e = expr_gen::emit_expr(expr, file, diag);
                w.writeln(&format!("{};", e), Some(loc));
            }
        }

        Statement::SaveContent { variable, body, append, trim, loc } => {
            let fixed_root = savecontent_page_path(variable, loc);
            let target = if matches!(variable, Expression::StringLiteral { .. }) {
                None
            } else {
                let target_expr = fixed_root.as_ref().map(|(_, path)| path).unwrap_or(variable);
                let name = expr_gen::emit_string(target_expr, file, diag);
                let target = emit_ctx::next_loop_tmp("$__cf_capture_target");
                w.writeln(&format!("{target} = {name};"), Some(loc));
                Some(target)
            };
            let append_flag = emit_tag_flag(append.as_ref(), w, file, diag, loc);
            let trim_flag = emit_tag_flag(trim.as_ref(), w, file, diag, loc);
            let captured = emit_buffered_body(body, w, file, diag, loc);
            let captured = match trim_flag.as_str() {
                "false" => captured,
                "true" => format!("trim({captured})"),
                _ => format!("({trim_flag} ? trim({captured}) : {captured})"),
            };
            let append_arg = if append_flag == "false" { String::new() } else { format!(", append: {append_flag}") };
            if let Some(target) = target {
                if let Some((root, _)) = fixed_root {
                    w.writeln(&format!("\\Cf\\write_capture_value(${root}, {target}, {captured}{append_arg});"), Some(loc));
                    return;
                }
                let arguments = if emit_ctx::in_function() {
                    let formals = emit_ctx::formals_ordered().iter()
                        .map(|name| format!("'{name}'"))
                        .collect::<Vec<_>>().join(", ");
                    let scope = emit_ctx::arguments_scope_php();
                    format!(", [{formals}], {scope}")
                } else {
                    String::new()
                };
                let component = if emit_ctx::in_class() && !emit_ctx::in_static_method() {
                    concat!(", componentSlot: function &($name) { ",
                            "return $this->{\\Cf\\capture_property_name($name, get_object_vars($this))}; }")
                } else {
                    ""
                };
                w.writeln(&format!(
                    "extract(\\Cf\\dynamic_template_result({target}, {captured}, get_defined_vars(){arguments}{component}{append_arg}));"
                ), Some(loc));
            } else {
                let target_expr = savecontent_target_expr(variable, loc);
                let value = if append_flag == "false" {
                    captured
                } else {
                    if let Expression::Variable { scope: None, name, path, .. } = &target_expr {
                        if path.is_empty() && emit_ctx::in_function() && !emit_ctx::is_formal(name) {
                            emit_ctx::note_local(name);
                        }
                    }
                    let slot = expr_gen::emit_lvalue_expr(&target_expr, file, diag);
                    let old = format!("\\Cf\\Value::string({slot} ?? '')");
                    if append_flag == "true" { format!("{old} . {captured}") }
                    else { format!("({append_flag} ? {old} : '') . {captured}") }
                };
                emit_savecontent_assign(&target_expr, &value, w, file, diag, loc);
            }
        }

        Statement::Silent { body, loc } => {
            w.writeln("ob_start();", Some(loc));
            emit_template_nodes(body, w, file, diag, loc);
            w.writeln("ob_end_clean();", Some(loc));
        }

        Statement::StaticBlock { body, loc } => {
            w.writeln("// static { … }", Some(loc));
            let _ = body;
        }

        Statement::Import { path, wildcard, loc } => {
            w.writeln(
                &format!(
                    "// import {}{}",
                    path,
                    if *wildcard { ".*" } else { "" }
                ),
                Some(loc),
            );
        }

        Statement::Rethrow { loc } => {
            let raw = emit_ctx::current_catch_throwable().unwrap_or_else(|| "$e".to_string());
            w.writeln(&format!("throw {};", raw), Some(loc));
        }

        Statement::Exit { method, loc } => {
            // Inside a custom tag template `$thisTag` is set by `run_module`.
            let m = method.as_deref().map(|m| m.to_lowercase());
            match m.as_deref() {
                Some("exittemplate") => {
                    w.writeln(
                        "if (isset($thisTag)) { $GLOBALS['__cf_exit_module'] = 'template'; return; } return;",
                        Some(loc),
                    );
                }
                Some("loop") => {
                    // In a custom tag's end pass: ask the runtime to re-run the body + end pass.
                    // (In the start pass the runtime treats it like exitTag.)
                    w.writeln(
                        "if (isset($thisTag)) { $GLOBALS['__cf_exit_module'] = 'loop'; return; } exit;",
                        Some(loc),
                    );
                }
                _ => {
                    // exitTag and bare cfexit
                    w.writeln(
                        "if (isset($thisTag)) { $GLOBALS['__cf_exit_module'] = 'tag'; return; } exit;",
                        Some(loc),
                    );
                }
            }
        }

        Statement::Setting {
            enable_cfoutput_only,
            show_debug_output,
            request_timeout,
            loc,
        } => {
            if let Some(v) = enable_cfoutput_only {
                emit_ctx::output_only_set(*v);
                w.writeln(
                    &format!("// cfsetting enablecfoutputonly={}", v),
                    Some(loc),
                );
            }
            if let Some(v) = show_debug_output {
                w.writeln(
                    &format!("// cfsetting showdebugoutput={}", v),
                    Some(loc),
                );
            }
            if let Some(t) = request_timeout {
                let tv = expr_gen::emit_expr(t, file, diag);
                w.writeln(
                    &format!("set_time_limit((int){});", tv),
                    Some(loc),
                );
            }
        }

        Statement::Sleep { time, loc } => {
            let tv = expr_gen::emit_expr(time, file, diag);
            // CF sleep is milliseconds (same as Sleep()).
            w.writeln(&format!("usleep((int)({}) * 1000);", tv), Some(loc));
        }

        Statement::Xml {
            variable,
            case_sensitive,
            body,
            loc,
        } => {
            let _ = case_sensitive; // DOMDocument is always case-sensitive for elements
            w.writeln("ob_start();", Some(loc));
            emit_template_nodes(body, w, file, diag, loc);
            w.writeln("$__cf_xml = \\Cf\\dom_load_xml(ob_get_clean());", Some(loc));
            let target = savecontent_target_expr(variable, loc);
            emit_statement(
                &Statement::Set {
                    target,
                    value: Expression::Variable {
                        scope: None,
                        name: "__cf_xml".into(),
                        path: vec![],
                        loc: loc.clone(),
                    },
                    loc: loc.clone(),
                },
                w,
                file,
                diag,
            );
        }

        Statement::HtmlHead { text, body, loc } => {
            if let Some(t) = text {
                let tv = expr_gen::emit_expr(t, file, diag);
                w.writeln(&format!("\\Cf\\html_head_append({});", tv), Some(loc));
            }
            if !body.is_empty() {
                w.writeln("ob_start();", Some(loc));
                emit_template_nodes(body, w, file, diag, loc);
                w.writeln("\\Cf\\html_head_append(ob_get_clean());", Some(loc));
            }
        }

        Statement::HtmlBody {
            text,
            position,
            body,
            loc,
        } => {
            let pos = position
                .as_deref()
                .unwrap_or("end")
                .to_lowercase()
                .replace('\'', "\\'");
            if let Some(t) = text {
                let tv = expr_gen::emit_expr(t, file, diag);
                w.writeln(
                    &format!("\\Cf\\html_body_append({}, '{}');", tv, pos),
                    Some(loc),
                );
            }
            if !body.is_empty() {
                w.writeln("ob_start();", Some(loc));
                emit_template_nodes(body, w, file, diag, loc);
                w.writeln(
                    &format!("\\Cf\\html_body_append(ob_get_clean(), '{}');", pos),
                    Some(loc),
                );
            }
        }

        Statement::Execute {
            name,
            arguments,
            variable,
            output_file,
            timeout,
            body,
            loc,
        } => {
            let _ = body; // CF stdin body rarely used; shell command is name+arguments
            let nv = expr_gen::emit_expr(name, file, diag);
            let av = arguments
                .as_ref()
                .map(|a| expr_gen::emit_expr(a, file, diag))
                .unwrap_or_else(|| "''".to_string());
            let tv = timeout
                .as_ref()
                .map(|t| expr_gen::emit_expr(t, file, diag))
                .unwrap_or_else(|| "0".to_string());
            w.writeln(
                &format!(
                    "$__cf_exec = \\Cf\\shell_execute({}, {}, (int){});",
                    nv, av, tv
                ),
                Some(loc),
            );
            if let Some(of) = output_file {
                let ofv = expr_gen::emit_expr(of, file, diag);
                w.writeln(&format!("file_put_contents({}, $__cf_exec);", ofv), Some(loc));
            }
            if let Some(var) = variable {
                let target = savecontent_target_expr(var, loc);
                emit_statement(
                    &Statement::Set {
                        target,
                        value: Expression::Variable {
                            scope: None,
                            name: "__cf_exec".into(),
                            path: vec![],
                            loc: loc.clone(),
                        },
                        loc: loc.clone(),
                    },
                    w,
                    file,
                    diag,
                );
            }
        }

        Statement::Timer {
            label,
            timer_type,
            body,
            loc,
        } => {
            let kind = timer_type
                .as_deref()
                .unwrap_or("debug")
                .to_lowercase();
            w.writeln("$__cf_t0 = microtime(true);", Some(loc));
            emit_template_nodes(body, w, file, diag, loc);
            w.writeln("$__cf_td = (microtime(true) - $__cf_t0) * 1000;", Some(loc));
            let label_php = label
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "'timer'".to_string());
            match kind.as_str() {
                "inline" | "outline" => {
                    w.writeln(
                        &format!(
                            "echo '<div class=\"cftimer\">' . {} . ': ' . round($__cf_td, 2) . 'ms</div>';",
                            label_php
                        ),
                        Some(loc),
                    );
                }
                "comment" => {
                    w.writeln(
                        &format!(
                            "echo '<!-- ' . {} . ': ' . round($__cf_td, 2) . 'ms -->';",
                            label_php
                        ),
                        Some(loc),
                    );
                }
                _ => {
                    w.writeln(
                        &format!(
                            "error_log('cftimer ' . {} . ': ' . round($__cf_td, 2) . 'ms');",
                            label_php
                        ),
                        Some(loc),
                    );
                }
            }
        }

        Statement::Trace {
            text,
            var,
            category,
            trace_type,
            inline,
            abort,
            body,
            loc,
        } => {
            let _ = (trace_type, body);
            let mut parts: Vec<String> = Vec::new();
            parts.push("'cftrace'".into());
            if let Some(c) = category {
                parts.push(format!("'[' . {} . ']'", expr_gen::emit_expr(c, file, diag)));
            }
            if let Some(t) = text {
                parts.push(expr_gen::emit_expr(t, file, diag));
            }
            if let Some(v) = var {
                parts.push(format!(
                    "'var=' . \\Cf\\serialize_json({})",
                    expr_gen::emit_expr(v, file, diag)
                ));
            }
            let msg = if parts.len() == 1 {
                parts[0].clone()
            } else {
                parts.join(" . ' ' . ")
            };
            w.writeln(&format!("error_log({});", msg), Some(loc));
            if *inline {
                w.writeln(&format!("echo '<pre>' . htmlspecialchars((string)({}), ENT_QUOTES, 'UTF-8') . '</pre>';", msg), Some(loc));
            }
            if *abort {
                w.writeln("exit;", Some(loc));
            }
        }

        Statement::ProcessingDirective {
            page_encoding,
            suppress_whitespace,
            body,
            loc,
        } => {
            if let Some(enc) = page_encoding {
                w.writeln(
                    &format!("// cfprocessingdirective pageEncoding={}", enc),
                    Some(loc),
                );
            }
            if let Some(sw) = suppress_whitespace {
                w.writeln(
                    &format!("// cfprocessingdirective suppressWhitespace={}", sw),
                    Some(loc),
                );
            }
            if !body.is_empty() {
                emit_template_nodes(body, w, file, diag, loc);
            }
        }

        Statement::Wddx {
            action,
            input,
            output,
            top_level_variable,
            loc,
        } => {
            let _ = top_level_variable;
            let iv = expr_gen::emit_expr(input, file, diag);
            let act = action.to_lowercase();
            let result = match act.as_str() {
                "wddx2cfml" | "wddx2cfm" => format!("\\Cf\\wddx_deserialize({})", iv),
                "cfml2js" => format!("\\Cf\\serialize_json({})", iv),
                _ => format!("\\Cf\\wddx_serialize({})", iv), // cfml2wddx
            };
            if let Some(out) = output {
                let target = savecontent_target_expr(out, loc);
                // Assign via temp so dotted targets work.
                w.writeln(&format!("$__cf_wddx = {};", result), Some(loc));
                emit_statement(
                    &Statement::Set {
                        target,
                        value: Expression::Variable {
                            scope: None,
                            name: "__cf_wddx".into(),
                            path: vec![],
                            loc: loc.clone(),
                        },
                        loc: loc.clone(),
                    },
                    w,
                    file,
                    diag,
                );
            } else {
                w.writeln(&format!("echo {};", result), Some(loc));
            }
        }

        Statement::Timeout { timespan, on_timeout, on_error, body, loc } => {
            let duration = emit_optional_expression(timespan.as_ref(), file, diag, "null");
            let on_timeout = emit_optional_expression(on_timeout.as_ref(), file, diag, "null");
            let on_error = emit_optional_expression(on_error.as_ref(), file, diag, "null");
            let timer = emit_ctx::next_loop_tmp("$__cf_deadline");
            let handler = emit_ctx::next_loop_tmp("$__cf_on_timeout");
            let error_handler = emit_ctx::next_loop_tmp("$__cf_on_error");
            let error = emit_ctx::next_loop_tmp("$__cf_error");
            w.writeln(&format!("{handler} = {on_timeout};"), Some(loc));
            w.writeln(&format!("{error_handler} = {on_error};"), None);
            w.writeln(&format!("{timer} = new \\Cf\\RequestDeadline({duration});"), None);
            w.writeln("try {", None);
            w.indent();
            w.writeln("declare(ticks=1) {", None);
            w.indent();
            emit_template_nodes(body, w, file, diag, loc);
            w.dedent();
            w.writeln("}", None);
            w.writeln(&format!("{timer}->check();"), None);
            w.dedent();
            w.writeln(&format!("}} catch (\\Throwable {error}) {{"), None);
            w.indent();
            w.writeln(&format!("{timer}->handle({error}, {handler}, {error_handler});"), None);
            w.dedent();
            w.writeln("} finally {", None);
            w.indent();
            w.writeln(&format!("{timer}->close();"), None);
            w.dedent();
            w.writeln("}", None);
        }

        Statement::Thread {
            name,
            action,
            duration,
            timeout,
            body,
            loc,
        } => {
            let act = action.as_deref().unwrap_or("run").to_lowercase();
            match act.as_str() {
                "sleep" => {
                    let d = duration
                        .as_ref()
                        .map(|e| expr_gen::emit_expr(e, file, diag))
                        .unwrap_or_else(|| "0".to_string());
                    w.writeln(&format!("\\Cf\\Thread::sleep({});", d), Some(loc));
                }
                "join" => {
                    let n = name
                        .as_ref()
                        .map(|e| expr_gen::emit_expr(e, file, diag))
                        .unwrap_or_else(|| "null".to_string());
                    let t = timeout
                        .as_ref()
                        .map(|e| expr_gen::emit_expr(e, file, diag))
                        .unwrap_or_else(|| "null".to_string());
                    w.writeln(
                        &format!("\\Cf\\Thread::join({}, {});", n, t),
                        Some(loc),
                    );
                }
                "terminate" => {
                    let n = name
                        .as_ref()
                        .map(|e| expr_gen::emit_expr(e, file, diag))
                        .unwrap_or_else(|| "''".to_string());
                    w.writeln(&format!("\\Cf\\Thread::terminate({});", n), Some(loc));
                }
                _ => {
                    let label = name
                        .as_ref()
                        .map(|e| expr_gen::emit_expr(e, file, diag))
                        .unwrap_or_else(|| "'cfthread'".to_string());
                    w.writeln(
                        &format!(
                            "\\Cf\\Thread::run({}, function($cfthread = null) {{",
                            label
                        ),
                        Some(loc),
                    );
                    w.indent();
                    w.writeln("$thread = $cfthread;", None);
                    emit_ctx::with_break_target(false, || emit_template_nodes(body, w, file, diag, loc));
                    w.dedent();
                    w.writeln("});", None);
                }
            }
        }

        Statement::Zip {
            action,
            file: zip_file,
            source,
            destination,
            entry_path,
            filter,
            variable,
            recurse,
            params,
            loc,
        } => {
            let fv = expr_gen::emit_expr(zip_file, file, diag);
            let mut opts: Vec<String> = vec![
                format!("'file' => {}", fv),
                format!("'recurse' => {}", if *recurse { "true" } else { "false" }),
            ];
            if let Some(s) = source {
                opts.push(format!("'source' => {}", expr_gen::emit_expr(s, file, diag)));
            }
            if let Some(d) = destination {
                opts.push(format!(
                    "'destination' => {}",
                    expr_gen::emit_expr(d, file, diag)
                ));
            }
            if let Some(e) = entry_path {
                opts.push(format!(
                    "'entrypath' => {}",
                    expr_gen::emit_expr(e, file, diag)
                ));
            }
            if let Some(f) = filter {
                opts.push(format!("'filter' => {}", expr_gen::emit_expr(f, file, diag)));
            }
            if !params.is_empty() {
                let parts: Vec<String> = params
                    .iter()
                    .map(|p| {
                        let mut kv = Vec::new();
                        if let Some(s) = &p.source {
                            kv.push(format!(
                                "'source' => {}",
                                expr_gen::emit_expr(s, file, diag)
                            ));
                        }
                        if let Some(e) = &p.entry_path {
                            kv.push(format!(
                                "'entrypath' => {}",
                                expr_gen::emit_expr(e, file, diag)
                            ));
                        }
                        if let Some(c) = &p.content {
                            kv.push(format!(
                                "'content' => {}",
                                expr_gen::emit_expr(c, file, diag)
                            ));
                        }
                        if let Some(f) = &p.filter {
                            kv.push(format!(
                                "'filter' => {}",
                                expr_gen::emit_expr(f, file, diag)
                            ));
                        }
                        kv.push(format!(
                            "'recurse' => {}",
                            if p.recurse { "true" } else { "false" }
                        ));
                        format!("[{}]", kv.join(", "))
                    })
                    .collect();
                opts.push(format!("'params' => [{}]", parts.join(", ")));
            }
            let call = format!(
                "\\Cf\\zip_action('{}', [{}])",
                action.to_lowercase().replace('\'', "\\'"),
                opts.join(", ")
            );
            if let Some(var) = variable {
                let target = savecontent_target_expr(var, loc);
                w.writeln(&format!("$__cf_zip = {};", call), Some(loc));
                emit_statement(
                    &Statement::Set {
                        target,
                        value: Expression::Variable {
                            scope: None,
                            name: "__cf_zip".into(),
                            path: vec![],
                            loc: loc.clone(),
                        },
                        loc: loc.clone(),
                    },
                    w,
                    file,
                    diag,
                );
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }

        Statement::Ftp {
            action,
            server,
            username,
            password,
            port,
            timeout,
            passive,
            secure,
            local_file,
            remote_file,
            directory,
            existing,
            new_name,
            result,
            name,
            loc,
        } => {
            let mut opts: Vec<String> = Vec::new();
            for (key, expr) in [
                ("server", server),
                ("username", username),
                ("password", password),
                ("port", port),
                ("timeout", timeout),
                ("localfile", local_file),
                ("remotefile", remote_file),
                ("directory", directory),
                ("existing", existing),
                ("new", new_name),
            ] {
                if let Some(e) = expr {
                    opts.push(format!(
                        "'{}' => {}",
                        key,
                        expr_gen::emit_expr(e, file, diag)
                    ));
                }
            }
            if let Some(p) = passive {
                opts.push(format!("'passive' => {}", if *p { "true" } else { "false" }));
            }
            if *secure {
                opts.push("'secure' => true".into());
            }
            let call = format!(
                "\\Cf\\ftp_action('{}', [{}])",
                action.to_lowercase().replace('\'', "\\'"),
                opts.join(", ")
            );
            let result_var = named_result_lvalue(
                result.as_deref().or(name.as_deref()).unwrap_or("cfftp"), file, loc, diag,
            );
            w.writeln(&format!("{} = {};", result_var, call), Some(loc));
        }

        Statement::Ldap {
            action,
            server,
            port,
            username,
            password,
            start,
            filter,
            attributes,
            scope,
            dn,
            name,
            loc,
        } => {
            let mut opts: Vec<String> =
                vec![format!("'server' => {}", expr_gen::emit_expr(server, file, diag))];
            if let Some(e) = port {
                opts.push(format!("'port' => {}", expr_gen::emit_expr(e, file, diag)));
            }
            if let Some(e) = username {
                opts.push(format!(
                    "'username' => {}",
                    expr_gen::emit_expr(e, file, diag)
                ));
            }
            if let Some(e) = password {
                opts.push(format!(
                    "'password' => {}",
                    expr_gen::emit_expr(e, file, diag)
                ));
            }
            if let Some(e) = start {
                opts.push(format!("'start' => {}", expr_gen::emit_expr(e, file, diag)));
            }
            if let Some(e) = filter {
                opts.push(format!("'filter' => {}", expr_gen::emit_expr(e, file, diag)));
            }
            if let Some(e) = attributes {
                opts.push(format!(
                    "'attributes' => {}",
                    expr_gen::emit_expr(e, file, diag)
                ));
            }
            if let Some(s) = scope {
                opts.push(format!(
                    "'scope' => '{}'",
                    s.to_lowercase().replace('\'', "\\'")
                ));
            }
            if let Some(e) = dn {
                opts.push(format!("'dn' => {}", expr_gen::emit_expr(e, file, diag)));
            }
            let call = format!(
                "\\Cf\\ldap_action('{}', [{}])",
                action.to_lowercase().replace('\'', "\\'"),
                opts.join(", ")
            );
            if action.eq_ignore_ascii_case("query") {
                let var = named_result_lvalue(name.as_deref().unwrap_or("cfldap"), file, loc, diag);
                w.writeln(&format!("{} = {};", var, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }

        Statement::Image { action, attrs, loc } => {
            let attrs_php = emit_ui_attrs_array(attrs, file, diag);
            let act = action.to_lowercase().replace('\'', "\\'");
            // name= result struct for info/read; destination writes files.
            let name_var = attrs
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("name"))
                .and_then(|(_, e)| match e {
                    Expression::StringLiteral { value, .. } => Some(named_result_lvalue(value, file, loc, diag)),
                    _ => None,
                });
            let call = format!("\\Cf\\Image::run('{}', {})", act, attrs_php);
            if let Some(v) = name_var {
                if matches!(act.as_str(), "info" | "read" | "captcha") {
                    w.writeln(&format!("{} = {};", v, call), Some(loc));
                } else {
                    w.writeln(&format!("{};", call), Some(loc));
                }
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }

        Statement::Feed { action, attrs, loc } => {
            let attrs_php = emit_ui_attrs_array(attrs, file, diag);
            let act = action.to_lowercase().replace('\'', "\\'");
            let name_var = attrs
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("name"))
                .and_then(|(_, e)| match e {
                    Expression::StringLiteral { value, .. } => Some(named_result_lvalue(value, file, loc, diag)),
                    _ => None,
                });
            let query_var = attrs
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("query"))
                .and_then(|(_, e)| match e {
                    Expression::StringLiteral { value, .. } => Some(named_result_lvalue(value, file, loc, diag)),
                    _ => None,
                });
            let call = format!("\\Cf\\Feed::run('{}', {})", act, attrs_php);
            match (name_var, query_var) {
                (Some(n), Some(q)) => {
                    w.writeln(&format!("$__cf_feed = {};", call), Some(loc));
                    w.writeln(
                        &format!("{} = $__cf_feed['metadata'] ?? $__cf_feed;", n),
                        Some(loc),
                    );
                    w.writeln(
                        &format!("{} = $__cf_feed['query'] ?? $__cf_feed;", q),
                        Some(loc),
                    );
                }
                (Some(n), None) => w.writeln(&format!("{} = {};", n, call), Some(loc)),
                (None, Some(q)) => w.writeln(&format!("{} = {};", q, call), Some(loc)),
                (None, None) => w.writeln(&format!("{};", call), Some(loc)),
            }
        }

        Statement::Spreadsheet { action, attrs, loc } => {
            emit_cfspreadsheet(action, attrs, w, file, diag, loc);
        }

        Statement::Service {
            class,
            action,
            attrs,
            body,
            result,
            loc,
        } => {
            emit_cf_service(class, action, attrs, body, result.as_deref(), w, file, diag, loc);
        }

        Statement::UiWidget {
            kind,
            attrs,
            body,
            loc,
        } => {
            emit_ui_widget(kind, attrs, body, w, file, diag, loc);
        }

        Statement::FileUpload {
            name,
            url,
            max_files,
            max_file_size,
            extension_filter,
            label,
            loc,
        } => {
            let n = name
                .as_deref()
                .unwrap_or("fileupload")
                .replace('\'', "\\'");
            let mut chain = format!("(new \\Cf\\FileUpload('{}'))", n);
            if let Some(e) = url {
                chain.push_str(&format!("->url({})", expr_gen::emit_expr(e, file, diag)));
            }
            if let Some(e) = max_files {
                chain.push_str(&format!(
                    "->maxFiles((int){})",
                    expr_gen::emit_expr(e, file, diag)
                ));
            }
            if let Some(e) = max_file_size {
                chain.push_str(&format!(
                    "->maxFileSize((int){})",
                    expr_gen::emit_expr(e, file, diag)
                ));
            }
            if let Some(e) = extension_filter {
                chain.push_str(&format!(
                    "->accept({})",
                    expr_gen::emit_expr(e, file, diag)
                ));
            }
            if let Some(e) = label {
                chain.push_str(&format!("->label({})", expr_gen::emit_expr(e, file, diag)));
            }
            w.writeln(&format!("echo {};", chain), Some(loc));
        }

        Statement::UnsupportedTag { name: tag_name, raw, loc } => {
            diag.error(codes::E002, file, loc.start_line, loc.start_col,
                &format!("Unsupported tag: <{}>", tag_name));
            w.writeln(&format!("/* UNSUPPORTED: <{}> */", tag_name), Some(loc));
            w.writeln(&format!("/* RAW: {} */", raw), None);
        }

        Statement::ErrorNode { message, raw, loc } => {
            w.writeln(&format!("/* ERROR ({}:{}:{}): {} */", loc.file, loc.start_line, loc.start_col, message), Some(loc));
            w.writeln(&format!("/* RAW: {} */", raw), None);
        }

        // These are handled elsewhere or have no PHP output
        Statement::Module {
            template,
            name,
            attribute_collection,
            attributes,
            body,
            has_end_tag,
            loc,
        } => {
            let path = if matches!(template, Expression::StringLiteral { value, .. } if value.is_empty()) {
                name.as_deref()
                    .and_then(|name| sibling_custom_tag(name, file))
                    .unwrap_or_else(|| expr_gen::emit_expr(template, file, diag))
            } else {
                expr_gen::emit_expr(template, file, diag)
            };
            // attributeCollection first so explicitly supplied attributes win on a key clash
            // (later string keys override earlier ones in a PHP array literal).
            let mut attr_pairs: Vec<String> = Vec::new();
            if let Some(col) = attribute_collection {
                attr_pairs.push(format!(
                    "...\\Cf\\module_attr_collection({})",
                    expr_gen::emit_expr(col, file, diag)
                ));
            }
            attr_pairs.extend(attributes.iter().map(|(n, v)| {
                format!(
                    "'{}' => {}",
                    n.to_lowercase().replace('\'', "\\'"),
                    expr_gen::emit_expr(v, file, diag)
                )
            }));
            let attrs_php = format!("[{}]", attr_pairs.join(", "));
            let name_php = name
                .as_ref()
                .map(|n| format!("'{}'", n.replace('\'', "\\'")))
                .unwrap_or_else(|| "null".to_string());
            if *has_end_tag {
                // Start pass runs before the body so nested tags can cfassociate with this tag.
                let sfx = format!("{}_{}", loc.start_line, loc.start_col);
                w.writeln(
                    &format!(
                        "$__cf_m_{} = \\Cf\\module_begin({}, {}, {}, true, __DIR__);",
                        sfx, path, attrs_php, name_php
                    ),
                    Some(loc),
                );
                // `<cfexit method="loop">` in the end pass jumps back here to re-run the body.
                w.writeln(&format!("__cf_loop_{}:", sfx), Some(loc));
                w.writeln("ob_start();", Some(loc));
                w.writeln("try {", Some(loc));
                emit_template_nodes(body, w, file, diag, loc);
                w.writeln(
                    &format!(
                        "}} catch (\\Throwable $__cf_e_{}) {{ ob_end_clean(); \\Cf\\module_abort($__cf_m_{}); throw $__cf_e_{}; }}",
                        sfx, sfx, sfx
                    ),
                    Some(loc),
                );
                w.writeln(&format!("$__cf_gen_{} = ob_get_clean();", sfx), Some(loc));
                w.writeln(
                    &format!(
                        "if (\\Cf\\module_end($__cf_m_{}, $__cf_gen_{})) {{ goto __cf_loop_{}; }}",
                        sfx, sfx, sfx
                    ),
                    Some(loc),
                );
            } else {
                w.writeln(
                    &format!(
                        "\\Cf\\run_module({}, {}, {}, false, '', __DIR__);",
                        path, attrs_php, name_php
                    ),
                    Some(loc),
                );
            }
        }

        Statement::Associate { base_tag, data_collection, loc } => {
            let dc = data_collection
                .as_ref()
                .map(|d| format!("'{}'", d.replace('\\', "\\\\").replace('\'', "\\'")))
                .unwrap_or_else(|| "null".to_string());
            w.writeln(
                &format!(
                    "\\Cf\\associate('{}', {});",
                    base_tag.replace('\\', "\\\\").replace('\'', "\\'"),
                    dc
                ),
                Some(loc),
            );
        }

        Statement::ImportTaglib { taglib, prefix, loc } => {
            w.writeln(
                &format!(
                    "\\Cf\\import_taglib('{}', '{}');",
                    taglib.replace('\\', "\\\\").replace('\'', "\\'"),
                    prefix.replace('\\', "\\\\").replace('\'', "\\'")
                ),
                Some(loc),
            );
        }

        Statement::Invoke { component, method, arg_collection, named_args, return_var, loc } => {
            let component = component.as_ref().map(|expr| expr_gen::emit_expr(expr, file, diag));
            let method_expr = expr_gen::emit_expr(method, file, diag);
            let native_method = match method {
                Expression::StringLiteral { value, .. }
                    if emit_ctx::in_class() && component.as_deref().is_none_or(|c| c == "$this") =>
                        emit_ctx::current_component_method(value),
                _ => None,
            };
            let plain_call = native_method.is_some() && arg_collection.is_none();
            let named = named_args.iter().map(|(name, value)| {
                let name = emit_ctx::php_ident(name);
                let value = expr_gen::emit_expr(value, file, diag);
                if plain_call { format!("{name}: {value}") } else { format!("'{name}' => {value}") }
            }).collect::<Vec<_>>().join(", ");
            let args = if plain_call {
                named
            } else if let Some(collection) = arg_collection {
                let collection = expr_gen::emit_expr(collection, file, diag);
                let spread = format!("\\Cf\\arg_collection({collection})");
                if named.is_empty() { spread } else { format!("[...{spread}, {named}]") }
            } else {
                format!("[{named}]")
            };
            let call = if let Some(name) = native_method {
                let receiver = if emit_ctx::in_static_method() { "self::" } else { "$this->" };
                let unpack = if plain_call { "" } else { "..." };
                format!("{receiver}{name}({unpack}{args})")
            } else if let Some(component) = component {
                format!("\\Cf\\invoke_method({component}, {method_expr}, {args})")
            } else if emit_ctx::in_class() && !emit_ctx::in_static_method() {
                format!("\\Cf\\invoke_method($this, {method_expr}, {args})")
            } else {
                format!("\\Cf\\apply({method_expr}, {args})")
            };
            if let Some(rv) = return_var {
                let target = named_result_lvalue(rv, file, loc, diag);
                w.writeln(&format!("{} = {};", target, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }
    }
}

/// True when `s` is a bare PHP identifier suitable for `$obj->foo()` emit.
fn is_php_ident(s: &str) -> bool {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c == '_' || c.is_ascii_alphabetic() => {
            chars.all(|c| c == '_' || c.is_ascii_alphanumeric())
        }
        _ => false,
    }
}

/// Expand script `cfinvoke(component=…, method=…, returnvariable=…, arg=…)`.
fn emit_script_cfinvoke(
    args: &[Argument],
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
    loc: &SourceLocation,
) {
    let mut component: Option<String> = None;
    let mut method_expr: Option<String> = None;
    let mut return_var: Option<String> = None;
    let mut arg_collection: Option<String> = None;
    let mut named: Vec<String> = Vec::new();
    for a in args {
        match a {
            Argument::Named { name, value } => {
                let lk = name.to_lowercase();
                match lk.as_str() {
                    "component" => component = Some(expr_gen::emit_expr(value, file, diag)),
                    "method" => {
                        method_expr = Some(match value {
                            Expression::StringLiteral { value: m, .. } => format!(
                                "'{}'",
                                m.replace('\\', "\\\\").replace('\'', "\\'")
                            ),
                            _ => expr_gen::emit_expr(value, file, diag),
                        });
                    }
                    "returnvariable" => {
                        if let Expression::StringLiteral { value: rv, .. } = value {
                            return_var = Some(rv.clone());
                        }
                    }
                    "argumentcollection" => {
                        arg_collection = Some(expr_gen::emit_expr(value, file, diag));
                    }
                    _ => named.push(format!(
                        "'{}' => {}",
                        lk.replace('\\', "\\\\").replace('\'', "\\'"),
                        expr_gen::emit_expr(value, file, diag)
                    )),
                }
            }
            Argument::Positional(e) => {
                let v = expr_gen::emit_expr(e, file, diag);
                if component.is_none() {
                    component = Some(v);
                } else if method_expr.is_none() {
                    method_expr = Some(v);
                } else if arg_collection.is_none() {
                    arg_collection = Some(v);
                }
            }
        }
    }
    let args_arr = match (&arg_collection, named.is_empty()) {
        (Some(c), true) => format!("\\Cf\\arg_collection({})", c),
        (Some(c), false) => format!(
            "\\array_merge(\\Cf\\arg_collection({}), [{}])",
            c,
            named.join(", ")
        ),
        (None, _) => format!("[{}]", named.join(", ")),
    };
    let call = format!(
        "\\Cf\\invoke_method({}, {}, {})",
        component.unwrap_or_else(|| "null".to_string()),
        method_expr.unwrap_or_else(|| "''".to_string()),
        args_arr
    );
    if let Some(rv) = return_var {
        let target = named_result_lvalue(&rv, file, loc, diag);
        w.writeln(&format!("{} = {};", target, call), Some(loc));
    } else {
        w.writeln(&format!("{};", call), Some(loc));
    }
}

/// Evaluate the attribute once. A text value names an existing query.
fn emit_dynamic_query(
    expr: &Expression,
    w: &mut PhpWriter,
    file: &str,
    loc: &SourceLocation,
    diag: &mut DiagnosticCollector,
) -> String {
    let value = expr_gen::emit_expr(expr, file, diag);
    let query = emit_ctx::next_loop_tmp("$__cf_query");
    w.writeln(&format!("{query} = {value};"), Some(loc));
    w.writeln(
        &format!("if (is_string({query})) {{ {query} = \\Cf\\get_variable({query}, get_defined_vars()); }}"),
        None,
    );
    query
}

fn emit_optional_expression(
    expr: Option<&Expression>, file: &str, diag: &mut DiagnosticCollector, fallback: &str,
) -> String {
    expr.map(|expr| expr_gen::emit_expr(expr, file, diag)).unwrap_or_else(|| fallback.to_owned())
}

fn query_windows(query: &str, start: &str, end: &str, max: &str, group: Option<&str>, sensitive: &str) -> String {
    let group = group.map_or_else(|| "null".to_owned(), expr_gen::php_field_literal);
    format!("\\Cf\\query_row_windows({query}, {start}, {end}, {max}, {group}, {sensitive})")
}

fn emit_cf_output_query(
    query: &str,
    grouped: bool,
    windows: &str,
    restore_row: bool,
    body: &[TemplateNode],
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
    loc: &SourceLocation,
) {
    let row_number = emit_ctx::next_loop_tmp("$__cf_row_number");
    let row = emit_ctx::next_loop_tmp("$__cf_row");
    let end = emit_ctx::next_loop_tmp("$__cf_group_end");
    let previous = restore_row.then(|| emit_ctx::next_loop_tmp("$__cf_previous_row"));
    if let Some(previous) = &previous {
        w.writeln(&format!("{previous} = {query}['currentrow'] ?? 1;"), None);
        w.writeln("try {", None);
        w.indent();
    }
    w.writeln(&format!("foreach ({windows} as [{row_number}, {row}, {end}]) {{"), Some(loc));
    w.indent();
    w.writeln(&format!("{query}['currentrow'] = {row_number};"), None);
    let group = grouped.then_some((query, row_number.as_str(), end.as_str()));
    emit_ctx::with_query_group(group, || {
        emit_ctx::with_query_row(query, &row, || emit_template_nodes(body, w, file, diag, loc));
    });
    w.dedent();
    w.writeln("}", None);
    if let Some(previous) = previous {
        w.dedent();
        w.writeln("} finally {", None);
        w.indent();
        w.writeln(&format!("{query}['currentrow'] = {previous};"), None);
        w.dedent();
        w.writeln("}", None);
    }
}

fn emit_template_nodes(nodes: &[TemplateNode], w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector, _parent_loc: &SourceLocation) {
    for node in nodes {
        match node {
            TemplateNode::HtmlLiteral { text, loc } => {
                if emit_ctx::suppress_literal_output() {
                    continue;
                }
                let text = expr_gen::rewrite_cf_paths_in_text(text);
                let escaped = text.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
                w.writeln(&format!("echo \"{}\";", escaped), Some(loc));
            }
            TemplateNode::CfTag { stmt, .. } => {
                emit_statement(stmt, w, file, diag);
            }
            TemplateNode::ScriptBlock { stmts, .. } => {
                for s in stmts { emit_statement(s, w, file, diag); }
            }
        }
    }
}

fn emit_buffered_body(
    body: &[TemplateNode], w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector, loc: &SourceLocation,
) -> String {
    let contents = emit_ctx::next_loop_tmp("$__cf_buffer");
    w.writeln("ob_start();", Some(loc));
    w.writeln("try {", None);
    w.indent();
    emit_template_nodes(body, w, file, diag, loc);
    w.dedent();
    w.writeln("} finally {", None);
    w.indent();
    w.writeln(&format!("{contents} = ob_get_clean();"), None);
    w.dedent();
    w.writeln("}", None);
    contents
}

/// True when the CF loop binder is a bare identifier (maps 1:1 to a PHP `$name`).
fn is_bare_loop_var(cf_name: &str) -> bool {
    let lower = cf_name.to_lowercase();
    !lower.contains('.')
        && lower
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn bare_loop_var(cf_name: &str) -> String {
    cf_name.to_lowercase()
}

/// Bind a CF loop variable that may be bare (`item`), `local.x`, `variables.x`, or `this.x`.
/// `php_value` is a PHP expression (usually `$name`).
fn emit_loop_var_bind_expr(w: &mut PhpWriter, cf_name: &str, php_value: &str, file: &str, loc: &SourceLocation, diag: &mut DiagnosticCollector) {
    if is_bare_loop_var(cf_name) {
        emit_ctx::note_local(cf_name);
    }
    let target = named_result_lvalue(cf_name, file, loc, diag);
    if target != php_value {
        w.writeln(&format!("{} = {};", target, php_value), None);
    }
}

fn emit_loop_var_bind(w: &mut PhpWriter, cf_name: &str, tmp: &str, file: &str, loc: &SourceLocation, diag: &mut DiagnosticCollector) {
    emit_loop_var_bind_expr(w, cf_name, &format!("${}", tmp), file, loc, diag);
}

/// PHP var that drives the loop: bare CF name as-is, else a unique short temp.
fn loop_driver_var(cf_name: &str) -> String {
    if is_bare_loop_var(cf_name) {
        bare_loop_var(cf_name)
    } else {
        emit_ctx::next_loop_tmp("item")
    }
}

fn emit_value_loop_header(
    w: &mut PhpWriter, values: &str, value: &str, index: Option<&str>,
    file: &str, loc: &SourceLocation, diag: &mut DiagnosticCollector,
) {
    let driver = loop_driver_var(value);
    if let Some(index) = index {
        let key = emit_ctx::next_loop_tmp("$__cf_loop_index");
        w.writeln(&format!("foreach ({values} as {key} => ${driver}) {{"), Some(loc));
        emit_loop_var_bind_expr(w, index, &format!("{key} + 1"), file, loc, diag);
    } else {
        w.writeln(&format!("foreach ({values} as ${driver}) {{"), Some(loc));
    }
    emit_loop_var_bind(w, value, &driver, file, loc, diag);
}

fn emit_loop(kind: &LoopKind, body: &[Statement], loc: &SourceLocation, w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector) {
    match kind {
        LoopKind::Index { var, from, to, step } => {
            let f = match from {
                Expression::StringLiteral { value, .. } => value.trim().parse::<i64>().ok()
                    .map_or_else(|| expr_gen::emit_expr(from, file, diag), |value| value.to_string()),
                _ => expr_gen::emit_expr(from, file, diag),
            };
            let t = expr_gen::emit_expr(to, file, diag);
            let driver = loop_driver_var(var);
            let header = if let Some(step) = step {
                let s = expr_gen::emit_expr(step, file, diag);
                format!(
                    "for (${0} = (float)({1}); (((float)({3}) < 0) ? ${0} >= (float)({2}) : ${0} <= (float)({2})); ${0} += (float)({3})) {{",
                    driver, f, t, s
                )
            } else {
                format!("for (${0} = {1}; ${0} <= {2}; ++${0}) {{", driver, f, t)
            };
            w.writeln(&header, Some(loc));
            emit_loop_var_bind(w, var, &driver, file, loc, diag);
        }
        LoopKind::List { var, index_var, list, delim } => {
            let list = expr_gen::emit_expr(list, file, diag);
            let delim = emit_optional_expression(delim.as_ref(), file, diag, r#"",""#);
            emit_value_loop_header(w, &format!("\\Cf\\list_items({list}, {delim})"),
                var, index_var.as_deref(), file, loc, diag);
        }
        LoopKind::Array { var, index_var, array } => {
            let array = expr_gen::emit_expr(array, file, diag);
            emit_value_loop_header(w, &array, var, index_var.as_deref(), file, loc, diag);
        }
        LoopKind::File { var, index_var, path, start_line, end_line, characters, charset } => {
            let path = expr_gen::emit_expr(path, file, diag);
            let start = emit_optional_expression(start_line.as_ref(), file, diag, "1");
            let end = emit_optional_expression(end_line.as_ref(), file, diag, "null");
            let characters = emit_optional_expression(characters.as_ref(), file, diag, "null");
            let charset = emit_optional_expression(charset.as_ref(), file, diag, "null");
            emit_value_loop_header(w, &format!("\\Cf\\file_loop({path}, {start}, {end}, {characters}, {charset})"),
                var, index_var.as_deref(), file, loc, diag);
        }
        LoopKind::Times { count } => {
            let count = expr_gen::emit_expr(count, file, diag);
            let limit = emit_ctx::next_loop_tmp("$__cf_repeat_count");
            let index = emit_ctx::next_loop_tmp("$__cf_repeat_index");
            w.writeln(&format!("{limit} = (int) ({count});"), Some(loc));
            w.writeln(&format!("for ({index} = 0; {index} < {limit}; ++{index}) {{"), None);
        }
        LoopKind::Collection { item, value, collection } => {
            let collection = expr_gen::emit_expr(collection, file, diag);
            let key = loop_driver_var(item);
            if let Some(value) = value {
                let entry = loop_driver_var(value);
                w.writeln(&format!("foreach (\\Cf\\as_array({collection}) as ${key} => ${entry}) {{"), Some(loc));
                emit_loop_var_bind(w, item, &key, file, loc, diag);
                emit_loop_var_bind(w, value, &entry, file, loc, diag);
            } else {
                w.writeln(&format!("foreach (\\Cf\\for_in({collection}) as ${key}) {{"), Some(loc));
                emit_loop_var_bind(w, item, &key, file, loc, diag);
            }
        }
        LoopKind::Query { source, start_row, end_row, max_rows, group, group_case_sensitive } => {
            let query = match source {
                QueryLoopSource::Named(name) => named_result_lvalue(name.trim(), file, loc, diag),
                QueryLoopSource::Value(expr) | QueryLoopSource::InterpolatedName(expr) => {
                    let value = expr_gen::emit_expr(expr, file, diag);
                    let query = emit_ctx::next_loop_tmp("$__cf_query");
                    let value = if matches!(source, QueryLoopSource::InterpolatedName(_)) {
                        format!("\\Cf\\get_variable({value}, get_defined_vars())")
                    } else {
                        value
                    };
                    w.writeln(&format!("{query} = {value};"), Some(loc));
                    query
                }
            };
            let first = emit_optional_expression(start_row.as_ref(), file, diag, "1");
            let last = emit_optional_expression(end_row.as_ref(), file, diag, "null");
            let max = emit_optional_expression(max_rows.as_ref(), file, diag, "null");
            let sensitive = emit_optional_expression(group_case_sensitive.as_ref(), file, diag, "false");
            let windows = query_windows(&query, &first, &last, &max, group.as_deref(), &sensitive);
            let index = emit_ctx::next_loop_tmp("$__cf_row_number");
            let row = emit_ctx::next_loop_tmp("$__cf_row");
            let end = emit_ctx::next_loop_tmp("$__cf_group_end");
            w.writeln(&format!("foreach ({windows} as [{index}, {row}, {end}]) {{"), Some(loc));
            w.indent();
            w.writeln(&format!("{query}['currentrow'] = {index};"), None);
            w.writeln(&format!("extract({row}, EXTR_OVERWRITE);"), None);
            emit_ctx::with_query_group(None, || {
                for stmt in body { emit_statement(stmt, w, file, diag); }
            });
            w.dedent();
            w.writeln("}", None);
            return;
        }
        LoopKind::Condition { cond } => {
            let c = expr_gen::emit_condition(cond, file, diag);
            w.writeln(&format!("while ({}) {{", c), Some(loc));
        }
        LoopKind::ScriptFor { var, init, cond, step_value, step_target, direct_step } => {
            let target = var.as_ref().map(|var| {
                if is_bare_loop_var(var) {
                    emit_ctx::note_local(var);
                }
                named_result_lvalue(var, file, loc, diag)
            });
            let init = target.as_ref().map_or_else(String::new, |target| {
                let value = init.as_ref().map(|expr| expr_gen::emit_expr(expr, file, diag))
                    .unwrap_or_else(|| target.clone());
                format!("{target} = {value}")
            });
            let cond = cond.as_ref().map_or_else(String::new, |expr| expr_gen::emit_condition(expr, file, diag));
            let step = step_value.as_ref().map_or_else(String::new, |expr| {
                let step = expr_gen::emit_expr(expr, file, diag);
                let target = step_target.as_ref().map(|target| expr_gen::emit_lvalue_expr(target, file, diag))
                    .or_else(|| if *direct_step { None } else { target });
                match target {
                    Some(target) => format!("{target} = {step}"),
                    None => step,
                }
            });
            w.writeln(&format!("for ({init}; {cond}; {step}) {{"), Some(loc));
        }
        LoopKind::DoWhile { cond } => {
            let c = expr_gen::emit_condition(cond, file, diag);
            w.writeln("do {", Some(loc));
            w.indent();
            for s in body {
                emit_statement(s, w, file, diag);
            }
            w.dedent();
            w.writeln(&format!("}} while ({});", c), None);
            return;
        }
    }
    w.indent();
    for s in body {
        emit_statement(s, w, file, diag);
    }
    w.dedent();
    w.writeln("}", None);
}

/// Build an lvalue Expression for `<cfsavecontent variable="…">`.
fn ui_widget_class(kind: &str) -> &'static str {
    match kind.to_lowercase().as_str() {
        "form" => "Form",
        "input" => "Input",
        "select" => "Select",
        "textarea" => "Textarea",
        "button" => "Button",
        "slider" => "Slider",
        "grid" => "Grid",
        "gridcolumn" => "GridColumn",
        "gridrow" => "GridRow",
        "gridupdate" => "GridUpdate",
        "tree" => "Tree",
        "treeitem" => "TreeItem",
        "calendar" => "Calendar",
        "chart" => "Chart",
        "chartseries" => "ChartSeries",
        "chartdata" => "ChartData",
        "div" => "Div",
        "window" => "Window",
        "layout" => "Layout",
        "layoutarea" => "LayoutArea",
        "pod" => "Pod",
        "tooltip" => "Tooltip",
        "progressbar" => "ProgressBar",
        "messagebox" => "MessageBox",
        "map" => "Map",
        "mapitem" => "MapItem",
        "menu" => "Menu",
        "menuitem" => "MenuItem",
        "mediaplayer" => "MediaPlayer",
        "ajaxproxy" => "AjaxProxy",
        "ajaximport" => "AjaxImport",
        "objectcache" => "ObjectCache",
        "ntauthenticate" => "NtAuthenticate",
        _ => "Div",
    }
}

fn ui_widget_is_container(kind: &str) -> bool {
    matches!(
        kind.to_lowercase().as_str(),
        "form"
            | "select"
            | "textarea"
            | "grid"
            | "tree"
            | "chart"
            | "chartseries"
            | "div"
            | "window"
            | "layout"
            | "layoutarea"
            | "pod"
            | "tooltip"
            | "map"
            | "menu"
    )
}

fn emit_ui_attrs_array(
    attrs: &[(String, Expression)],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    let parts: Vec<String> = attrs
        .iter()
        .map(|(k, v)| {
            format!(
                "'{}' => {}",
                k.replace('\\', "\\\\").replace('\'', "\\'"),
                expr_gen::emit_expr(v, file, diag)
            )
        })
        .collect();
    format!("[{}]", parts.join(", "))
}

/// `<cfspreadsheet>` — read assigns name=/query=; write/update pass those as variable refs.
fn emit_cfspreadsheet(
    action: &str,
    attrs: &[(String, Expression)],
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
    loc: &SourceLocation,
) {
    let act = action.to_lowercase().replace('\'', "\\'");
    let is_read = act == "read" || act.is_empty();

    let name_lit = attrs
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("name"))
        .and_then(|(_, e)| match e {
            Expression::StringLiteral { value, .. } => Some(value.to_lowercase()),
            _ => None,
        });
    let query_lit = attrs
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case("query"))
        .and_then(|(_, e)| match e {
            Expression::StringLiteral { value, .. } => Some(value.to_lowercase()),
            _ => None,
        });

    // For write/update, rewrite name/query string attrs to PHP variable expressions
    // so Spreadsheet::run receives the actual query/object, not the variable name.
    let attrs_php = if !is_read && (name_lit.is_some() || query_lit.is_some()) {
        let rewritten: Vec<(String, Expression)> = attrs
            .iter()
            .map(|(k, v)| {
                let key = k.to_lowercase();
                if (key == "name" || key == "query")
                    && matches!(v, Expression::StringLiteral { .. })
                {
                    if let Expression::StringLiteral { value, loc } = v {
                        (
                            k.clone(),
                            Expression::Variable {
                                scope: None,
                                name: value.to_lowercase(),
                                path: vec![],
                                loc: loc.clone(),
                            },
                        )
                    } else {
                        (k.clone(), v.clone())
                    }
                } else {
                    (k.clone(), v.clone())
                }
            })
            .collect();
        emit_ui_attrs_array(&rewritten, file, diag)
    } else {
        emit_ui_attrs_array(attrs, file, diag)
    };

    let call = format!(
        "\\Cf\\Spreadsheet::run('{}', {})",
        if act.is_empty() { "read" } else { act.as_str() },
        attrs_php
    );

    if is_read {
        match (name_lit, query_lit) {
            (Some(n), Some(q)) => {
                w.writeln(&format!("$__cf_ss = {};", call), Some(loc));
                // When both requested, prefer query result; also stash object/string in name
                w.writeln(
                    &format!("${} = \\is_array($__cf_ss) && isset($__cf_ss['query']) ? $__cf_ss['query'] : $__cf_ss;", q),
                    Some(loc),
                );
                w.writeln(
                    &format!("${} = \\is_array($__cf_ss) && isset($__cf_ss['name']) ? $__cf_ss['name'] : $__cf_ss;", n),
                    Some(loc),
                );
            }
            (Some(n), None) => w.writeln(&format!("${} = {};", n, call), Some(loc)),
            (None, Some(q)) => w.writeln(&format!("${} = {};", q, call), Some(loc)),
            (None, None) => w.writeln(&format!("{};", call), Some(loc)),
        }
    } else {
        w.writeln(&format!("{};", call), Some(loc));
    }
}

fn emit_cf_service(
    class: &str,
    action: &str,
    attrs: &[(String, Expression)],
    body: &[TemplateNode],
    result: Option<&str>,
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
    loc: &SourceLocation,
) {
    let attrs_php = emit_ui_attrs_array(attrs, file, diag);
    let cls = class.replace('\'', "\\'");
    let act = action.replace('\'', "\\'");
    let has_body = !body.is_empty();
    let result_var = result.map(|name| named_result_lvalue(name, file, loc, diag));

    match cls.as_str() {
        "ErrorPage" => {
            w.writeln(
                &format!("\\Cf\\ErrorPage::run({});", attrs_php),
                Some(loc),
            );
        }
        "Pdf" if act == "fragment" => {
            // cfdocumentitem / section / htmltopdfitem — emit HTML into parent buffer
            emit_template_nodes(body, w, file, diag, loc);
        }
        "Pdf" if has_body => {
            if result_var.is_some() {
                w.writeln(
                    &format!(
                        "$__cf_pdf = \\Cf\\Pdf::fromBody({}, function() {{",
                        attrs_php
                    ),
                    Some(loc),
                );
            } else {
                w.writeln(
                    &format!("\\Cf\\Pdf::fromBody({}, function() {{", attrs_php),
                    Some(loc),
                );
            }
            w.indent();
            emit_ctx::with_break_target(false, || emit_template_nodes(body, w, file, diag, loc));
            w.dedent();
            w.writeln("});", None);
            if let Some(v) = result_var {
                w.writeln(&format!("{} = $__cf_pdf;", v), None);
            }
        }
        "Pdf" => {
            let call = format!(
                "\\Cf\\Pdf::run('{}', {})",
                if act.is_empty() { "write" } else { act.as_str() },
                attrs_php
            );
            if let Some(v) = result_var {
                w.writeln(&format!("{} = {};", v, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }
        "Cache" | "Auth" if has_body => {
            let call = if cls == "Cache" {
                format!(
                    "\\Cf\\Cache::run('{}', {}, function() {{",
                    if act.is_empty() { "cache" } else { act.as_str() },
                    attrs_php
                )
            } else {
                format!(
                    "\\Cf\\Auth::run('{}', {}, function() {{",
                    act, attrs_php
                )
            };
            w.writeln(&call, Some(loc));
            w.indent();
            emit_ctx::with_break_target(false, || emit_template_nodes(body, w, file, diag, loc));
            w.dedent();
            w.writeln("});", None);
        }
        "Cache" | "Auth" => {
            w.writeln(
                &format!(
                    "\\Cf\\{}::run('{}', {});",
                    cls,
                    if act.is_empty() && cls == "Cache" {
                        "cache"
                    } else {
                        act.as_str()
                    },
                    attrs_php
                ),
                Some(loc),
            );
        }
        "Pop" | "Imap" => {
            let call = format!("\\Cf\\{}::run('{}', {})", cls, act, attrs_php);
            if let Some(v) = result_var {
                w.writeln(&format!("{} = {};", v, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }
        "Schedule" => {
            let call = format!(
                "\\Cf\\Schedule::run('{}', {})",
                if act.is_empty() { "update" } else { act.as_str() },
                attrs_php
            );
            if let Some(v) = result_var {
                w.writeln(&format!("{} = {};", v, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }
        "Search" => {
            // cfindex query="qName" is a variable reference, not a string.
            let query_lit = attrs
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("query"))
                .and_then(|(_, e)| match e {
                    Expression::StringLiteral { value, .. } => Some(value.to_lowercase()),
                    _ => None,
                });
            let search_attrs = if act.eq_ignore_ascii_case("index") {
                if let Some(qname) = query_lit {
                    let rewritten: Vec<(String, Expression)> = attrs
                        .iter()
                        .map(|(k, v)| {
                            if k.eq_ignore_ascii_case("query")
                                && matches!(v, Expression::StringLiteral { .. })
                            {
                                (
                                    k.clone(),
                                    Expression::Variable {
                                        scope: None,
                                        name: qname.clone(),
                                        path: vec![],
                                        loc: loc.clone(),
                                    },
                                )
                            } else {
                                (k.clone(), v.clone())
                            }
                        })
                        .collect();
                    emit_ui_attrs_array(&rewritten, file, diag)
                } else {
                    attrs_php.clone()
                }
            } else {
                attrs_php.clone()
            };
            let kind = if act.is_empty() {
                "search"
            } else {
                act.as_str()
            };
            let call = format!("\\Cf\\Search::run('{}', {})", kind, search_attrs);
            if let Some(v) = result_var {
                w.writeln(&format!("{} = {};", v, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }
        "Report" => {
            // CF: query="qName" is a variable reference, not a string.
            let query_lit = attrs
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("query"))
                .and_then(|(_, e)| match e {
                    Expression::StringLiteral { value, .. } => Some(value.to_lowercase()),
                    _ => None,
                });
            let report_attrs = if let Some(qname) = query_lit {
                let rewritten: Vec<(String, Expression)> = attrs
                    .iter()
                    .map(|(k, v)| {
                        if k.eq_ignore_ascii_case("query")
                            && matches!(v, Expression::StringLiteral { .. })
                        {
                            (
                                k.clone(),
                                Expression::Variable {
                                    scope: None,
                                    name: qname.clone(),
                                    path: vec![],
                                    loc: loc.clone(),
                                },
                            )
                        } else {
                            (k.clone(), v.clone())
                        }
                    })
                    .collect();
                emit_ui_attrs_array(&rewritten, file, diag)
            } else {
                attrs_php
            };
            let call = format!(
                "\\Cf\\Report::run('{}', {})",
                if act.is_empty() { "run" } else { act.as_str() },
                report_attrs
            );
            if let Some(v) = result_var {
                w.writeln(&format!("{} = {};", v, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }
        _ => {
            let call = format!("\\Cf\\{}::run('{}', {})", cls, act, attrs_php);
            if let Some(v) = result_var {
                w.writeln(&format!("{} = {};", v, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }
    }
}

fn emit_ui_widget(
    kind: &str,
    attrs: &[(String, Expression)],
    body: &[TemplateNode],
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
    loc: &SourceLocation,
) {
    let class = ui_widget_class(kind);
    let attrs_php = emit_ui_attrs_array(attrs, file, diag);
    let k = kind.to_lowercase();

    if k == "ntauthenticate" {
        let result = attrs
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("result"))
            .and_then(|(_, e)| match e {
                Expression::StringLiteral { value, .. } => Some(value.to_lowercase()),
                _ => None,
            })
            .unwrap_or_else(|| "cfauth".to_string());
        w.writeln(
            &format!(
                "${} = \\Cf\\NtAuthenticate::create({});",
                result, attrs_php
            ),
            Some(loc),
        );
        return;
    }

    if k == "objectcache" {
        w.writeln(
            &format!("\\Cf\\ObjectCache::create({});", attrs_php),
            Some(loc),
        );
        return;
    }

    // cfgridupdate → same outcome as CF (query and/or DB updated from POST)
    if k == "gridupdate" {
        let query_expr = attrs
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case("query"))
            .map(|(_, e)| expr_gen::emit_expr(e, file, diag));
        w.writeln(
            &format!("$__cf_gu = \\Cf\\GridUpdate::create({});", attrs_php),
            Some(loc),
        );
        if let Some(q) = query_expr {
            w.writeln(
                &format!(
                    "if (isset($__cf_gu['query'])) {{ {} = $__cf_gu['query']; }}",
                    q
                ),
                Some(loc),
            );
        }
        return;
    }

    // cfgrid → one HTML <table> via Grid::render(attrs, columns, rows)
    if k == "grid" {
        let mut columns: Vec<String> = Vec::new();
        let mut rows: Vec<String> = Vec::new();
        let mut other: Vec<&TemplateNode> = Vec::new();
        for node in body {
            match node {
                TemplateNode::CfTag { stmt, .. } => match stmt.as_ref() {
                    Statement::UiWidget {
                        kind: ck,
                        attrs: ca,
                        ..
                    } if ck.eq_ignore_ascii_case("gridcolumn") => {
                        columns.push(emit_ui_attrs_array(ca, file, diag));
                    }
                    Statement::UiWidget {
                        kind: rk,
                        attrs: ra,
                        ..
                    } if rk.eq_ignore_ascii_case("gridrow") => {
                        rows.push(emit_ui_attrs_array(ra, file, diag));
                    }
                    _ => other.push(node),
                },
                _ => other.push(node),
            }
        }
        w.writeln(
            &format!(
                "echo \\Cf\\Grid::render({}, [{}], [{}]);",
                attrs_php,
                columns.join(", "),
                rows.join(", ")
            ),
            Some(loc),
        );
        if !other.is_empty() {
            let owned: Vec<TemplateNode> = other.into_iter().cloned().collect();
            emit_template_nodes(&owned, w, file, diag, loc);
        }
        return;
    }

    if ui_widget_is_container(kind) {
        w.writeln(
            &format!("echo \\Cf\\{}::open({});", class, attrs_php),
            Some(loc),
        );
        emit_template_nodes(body, w, file, diag, loc);
        w.writeln(&format!("echo \\Cf\\{}::close();", class), Some(loc));
        return;
    }

    w.writeln(
        &format!("echo \\Cf\\{}::create({});", class, attrs_php),
        Some(loc),
    );
    if !body.is_empty() {
        // Rare body on void-ish tags — still emit content.
        emit_template_nodes(body, w, file, diag, loc);
    }
}

/// Assign `value_php` into a `<cfsavecontent variable="…">` target using the same
/// local / variables / path rules as `Set`, without inventing a temp Variable.
fn emit_savecontent_assign(
    target: &Expression,
    value_php: &str,
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
    loc: &SourceLocation,
) {
    match target {
        Expression::Variable {
            scope,
            name,
            path,
            ..
        } if path.is_empty() => {
            let id = emit_ctx::php_ident(name);
            let lower = name.to_lowercase();
            match scope.as_deref() {
                None | Some("") => {
                    if emit_ctx::in_class() {
                        if emit_ctx::in_function() {
                            if emit_ctx::is_formal(&id)
                                || emit_ctx::is_local(&id)
                                || id.eq_ignore_ascii_case("local")
                            {
                                let sp = emit_ctx::formal_spelling(name)
                                    .or_else(|| emit_ctx::local_spelling(name))
                                    .unwrap_or(id);
                                w.writeln(&format!("${} = {};", sp, value_php), Some(loc));
                            } else {
                                // Bare undeclared savecontent target → function local (CF).
                                emit_ctx::note_local(&id);
                                w.writeln(&format!("${} = {};", id, value_php), Some(loc));
                            }
                        } else {
                            w.writeln(
                                &format!("$this->{} = {};", emit_ctx::current_component_property(name), value_php),
                                Some(loc),
                            );
                        }
                    } else {
                        w.writeln(&format!("${} = {};", id, value_php), Some(loc));
                    }
                }
                Some(s) if s.eq_ignore_ascii_case("variables") => {
                    if emit_ctx::in_class() {
                        w.writeln(
                            &format!("$this->{} = {};", emit_ctx::current_component_property(name), value_php),
                            Some(loc),
                        );
                    } else {
                        w.writeln(&format!("${} = {};", id, value_php), Some(loc));
                    }
                }
                Some(s) if s.eq_ignore_ascii_case("local") => {
                    if lower == "local" {
                        w.writeln(&format!("$local = {};", value_php), Some(loc));
                    } else {
                        emit_ctx::note_local(&id);
                        w.writeln(&format!("${} = {};", id, value_php), Some(loc));
                    }
                }
                Some(s) if s.eq_ignore_ascii_case("arguments") => {
                    if let Some(sp) = emit_ctx::formal_spelling(name) {
                        w.writeln(&format!("${} = {};", sp, value_php), Some(loc));
                    } else {
                        w.writeln(
                            &format!("{}['{}'] = {};", emit_ctx::arguments_scope_php(), lower, value_php),
                            Some(loc),
                        );
                    }
                }
                Some(s) if s.eq_ignore_ascii_case("this") && emit_ctx::in_class() => {
                    w.writeln(
                        &format!("$this->{} = {};", emit_ctx::current_component_property(name), value_php),
                        Some(loc),
                    );
                }
                _ => {
                    emit_path_assignment(target, value_php, w, file, diag, loc);
                }
            }
        }
        _ => {
            emit_path_assignment(target, value_php, w, file, diag, loc);
        }
    }
}

fn savecontent_target_expr(variable: &Expression, loc: &SourceLocation) -> Expression {
    match variable {
        Expression::StringLiteral { value, .. } => {
            let parts: Vec<&str> = value.split('.').filter(|p| !p.is_empty()).collect();
            if parts.is_empty() {
                return Expression::Variable {
                    scope: None,
                    name: "cfsavecontent".to_string(),
                    path: vec![],
                    loc: loc.clone(),
                };
            }
            let scopes = [
                "variables",
                "local",
                "request",
                "session",
                "application",
                "cookie",
                "client",
                "cgi",
                "form",
                "url",
                "arguments",
                "this",
                "attributes",
            ];
            let (scope, name_idx) = if parts.len() >= 2
                && scopes.iter().any(|s| s.eq_ignore_ascii_case(parts[0]))
            {
                (Some(parts[0].to_string()), 1)
            } else {
                (None, 0)
            };
            let name = parts.get(name_idx).unwrap_or(&"cfsavecontent").to_string();
            let path = parts[name_idx + 1..]
                .iter()
                .map(|p| PathSegment::Field(p.to_string()))
                .collect();
            Expression::Variable {
                scope,
                name,
                path,
                loc: loc.clone(),
            }
        }
        Expression::Variable {
            scope: None,
            name,
            path,
            ..
        } if path.is_empty() => {
            // variable="#targetName#" — dynamic name; fall back to bare local.
            Expression::Variable {
                scope: None,
                name: name.clone(),
                path: vec![],
                loc: loc.clone(),
            }
        }
        other => other.clone(),
    }
}

/// A template target such as `returnsets.#tab#` has a native root and a computed path.
fn savecontent_page_path(variable: &Expression, loc: &SourceLocation) -> Option<(String, Expression)> {
    if emit_ctx::in_class() || emit_ctx::in_function() {
        return None;
    }
    let Expression::Interpolated { parts, .. } = variable else { return None; };
    let Some(InterpolatedPart::Literal(prefix)) = parts.first() else { return None; };
    let (root, tail) = prefix.split_once('.')?;
    let mut characters = root.chars();
    if !characters.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_' || c == '$')
        || !characters.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '$') {
        return None;
    }
    let root = emit_ctx::php_ident(root);
    if matches!(root.as_str(), "application" | "arguments" | "attributes" | "caller" | "cgi" | "client"
        | "cookie" | "form" | "local" | "request" | "server" | "session" | "this" | "thistag" | "url" | "variables") {
        return None;
    }
    let mut path = parts[1..].to_vec();
    if !tail.is_empty() {
        path.insert(0, InterpolatedPart::Literal(tail.to_owned()));
    }
    Some((root, Expression::Interpolated { parts: path, loc: loc.clone() }))
}

pub fn emit_typed_default_pub(
    default: &Expression,
    type_hint: Option<&str>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    emit_typed_default(default, type_hint, file, diag)
}

/// Resolve a CF tag’s named result into a PHP assignment target.
fn named_result_lvalue(
    name: &str,
    file: &str,
    loc: &crate::ast::nodes::SourceLocation,
    diag: &mut DiagnosticCollector,
) -> String {
    if !name.contains('.') {
        return format!("${}", emit_ctx::php_ident(name));
    }
    if let Some(local) = name.to_ascii_lowercase().strip_prefix("local.") {
        if let Some(name) = local.split('.').next() {
            emit_ctx::note_local(name);
        }
    }
    // Reuse cfparam path resolution (arguments/formals/scopes/nested keys).
    cfparam_target(name, file, loc, diag)
}

/// `param name="arguments.rc.startrow"` → `$rc['startrow']` when `rc` is a formal.
fn cfparam_target(
    name: &str,
    file: &str,
    loc: &crate::ast::nodes::SourceLocation,
    diag: &mut DiagnosticCollector,
) -> String {
    if name.contains('[') {
        if let Some(target @ (Expression::Variable { .. } | Expression::Subscript { .. }
            | Expression::FieldAccess { .. })) = crate::parser::parse_expression_str(name, file)
        {
            return expr_gen::emit_lvalue_expr(&target, file, diag);
        }
    }
    let parts: Vec<&str> = name.split('.').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return format!("${}", emit_ctx::php_ident(name));
    }
    if parts.len() == 1 {
        if emit_ctx::in_class() && !emit_ctx::in_function() {
            return format!("$this->{}", emit_ctx::current_component_property(parts[0]));
        }
        return format!("${}", emit_ctx::php_ident(parts[0]));
    }

    fn is_cf_scope(s: &str) -> bool {
        matches!(
            s.to_lowercase().as_str(),
            "session"
                | "url"
                | "form"
                | "cookie"
                | "application"
                | "request"
                | "cgi"
                | "server"
                | "client"
                | "attributes"
                | "caller"
                | "thistag"
                | "local"
                | "variables"
                | "this"
                | "static"
                | "arguments"
        )
    }

    let root = parts[0];
    let (mut base, start) = if root.eq_ignore_ascii_case("arguments") {
        let key = parts[1];
        if let Some(sp) = emit_ctx::formal_spelling(key) {
            (format!("${}", sp), 2)
        } else {
            (format!("{}['{}']", emit_ctx::arguments_scope_php(), key.to_lowercase()), 2)
        }
    } else if is_cf_scope(root) {
        (
            crate::codegen::scope_map::map_scope_lvalue(
                root,
                parts[1],
                file,
                loc.start_line,
                loc.start_col,
                diag,
            ),
            2,
        )
    } else if let Some(sp) = emit_ctx::formal_spelling(root) {
        (format!("${}", sp), 1)
    } else {
        (
            crate::codegen::scope_map::map_scope_lvalue(
                "",
                root,
                file,
                loc.start_line,
                loc.start_col,
                diag,
            ),
            1,
        )
    };

    for p in &parts[start..] {
        base.push_str(&format!("['{}']", p.to_lowercase()));
    }
    base
}

fn emit_cfparam(
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
    loc: &crate::ast::nodes::SourceLocation,
    name: &str,
    name_expr: Option<&Expression>,
    type_hint: Option<&str>,
    default: Option<&Expression>,
    required: bool,
    min: Option<&Expression>,
    max: Option<&Expression>,
) {
    let dv = default
        .map(|d| expr_gen::emit_expr(d, file, diag))
        .unwrap_or_else(|| "null".to_string());
    let min_php = min.map(|e| expr_gen::emit_expr(e, file, diag));
    let max_php = max.map(|e| expr_gen::emit_expr(e, file, diag));
    let th = type_hint.unwrap_or("").to_lowercase();

    let target = if let Some(expr) = name_expr {
        if let Some(target) = interpolated_param_target(expr, w, file, loc, diag) {
            target
        } else {
            let name = expr_gen::emit_string(expr, file, diag);
            let variable = emit_ctx::next_loop_tmp("$__cf_param_name");
            w.writeln(&format!("{} = strtolower({});", variable, name), Some(loc));
            format!("${{{}}}", variable)
        }
    } else {
        cfparam_target(name, file, loc, diag)
    };
    if required && default.is_none() {
        w.writeln(
            &format!("if (!isset({})) {{ throw new \\Cf\\ExpressionException('Parameter is required.'); }}", target),
            Some(loc),
        );
    } else if default.is_some() {
        w.writeln(&format!("if (!isset({0})) {{ {0} = {1}; }}", target, dv), Some(loc));
    }
    if !th.is_empty() || min_php.is_some() || max_php.is_some() {
        w.writeln(&format!("$__p = {} ?? null;", target), None);
    }

    if !th.is_empty() {
        w.writeln(
            &format!(
                "\\Cf\\param_assert_type($__p, '{}');",
                th.replace('\\', "\\\\").replace('\'', "\\'")
            ),
            None,
        );
    }
    if let Some(m) = min_php {
        w.writeln(
            &format!(
                "if (($__p) < ({})) {{ throw new \\Cf\\ExpressionException('Parameter below minimum'); }}",
                m
            ),
            None,
        );
    }
    if let Some(m) = max_php {
        w.writeln(
            &format!(
                "if (($__p) > ({})) {{ throw new \\Cf\\ExpressionException('Parameter above maximum'); }}",
                m
            ),
            None,
        );
    }
}

fn interpolated_param_target(
    expr: &Expression,
    w: &mut PhpWriter,
    file: &str,
    loc: &SourceLocation,
    diag: &mut DiagnosticCollector,
) -> Option<String> {
    let Expression::Interpolated { parts, .. } = expr else { return None };
    let [InterpolatedPart::Literal(start), rest @ ..] = parts.as_slice() else { return None };
    let (prefix, first_key) = start.rsplit_once('.')?;
    if !prefix.split('.').all(is_php_ident) {
        return None;
    }

    let literal = |text: &str| format!("'{}'", text.to_lowercase().replace('\\', "\\\\").replace('\'', "\\'"));
    let key_start = |text: &str| if text.is_empty() { Vec::new() } else { vec![literal(text)] };
    let mut keys = vec![key_start(first_key)];
    for part in rest {
        match part {
            InterpolatedPart::Expr(expr) => keys.last_mut().unwrap().push(expr_gen::emit_string(expr, file, diag)),
            InterpolatedPart::Literal(text) => {
                let mut fields = text.split('.');
                let continuation = fields.next().unwrap_or_default();
                if !continuation.is_empty() {
                    keys.last_mut().unwrap().push(literal(continuation));
                }
                keys.extend(fields.map(key_start));
            }
        }
    }
    let mut target = cfparam_target(prefix, file, loc, diag);
    for key in keys {
        if let [segment] = key.as_slice() {
            if segment.starts_with('\'') && segment.ends_with('\'') {
                target.push_str(&format!("[{}]", segment));
                continue;
            }
        }
        if key.is_empty() {
            target.push_str("['']");
            continue;
        }
        let key_php = key.join(" . ");
        let key_local = emit_ctx::next_loop_tmp("$__cf_param_key");
        w.writeln(&format!("{} = strtolower({});", key_local, key_php), Some(loc));
        target.push_str(&format!("[{}]", key_local));
    }
    Some(target)
}

fn emit_typed_default(
    default: &Expression,
    type_hint: Option<&str>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    if let (Some(th), Expression::StringLiteral { value, .. }) = (type_hint, default) {
        match th.to_lowercase().as_str() {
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

/// Doctrine Mapping attributes for `persistent` CFCs.
fn emit_orm_entity_attrs(
    w: &mut PhpWriter,
    class_name: &str,
    extra: &std::collections::BTreeMap<String, String>,
) {
    // Logical CF entityName is registered via Orm::registerEntity alias (not a Doctrine attr).
    w.writeln("#[\\Doctrine\\ORM\\Mapping\\Entity]", None);
    let table = extra
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("table") || k.eq_ignore_ascii_case("tablename"))
        .map(|(_, v)| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(class_name);
    w.writeln(
        &format!(
            "#[\\Doctrine\\ORM\\Mapping\\Table(name: '{}')]",
            table.replace('\'', "\\'")
        ),
        None,
    );
}

fn emit_orm_property_attrs(w: &mut PhpWriter, p: &PropertyDecl, file: &str) {
    let extra = &p.extra;
    if extra.get("persistent").is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "false" | "no" | "0")) {
        return;
    }
    let fieldtype = extra
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("fieldtype"))
        .map(|(_, v)| v.to_lowercase())
        .unwrap_or_default();
    let ormtype = extra
        .iter()
        .find(|(k, _)| {
            k.eq_ignore_ascii_case("ormtype")
                || k.eq_ignore_ascii_case("sqltype")
                || k.eq_ignore_ascii_case("dbtype")
        })
        .map(|(_, v)| v.as_str())
        .or(p.type_hint.as_deref())
        .unwrap_or("string");
    let dtype = doctrine_type(ormtype);

    let is_assoc = matches!(
        fieldtype.as_str(),
        "many-to-one"
            | "manytoone"
            | "one-to-many"
            | "onetomany"
            | "one-to-one"
            | "onetoone"
            | "many-to-many"
            | "manytomany"
    );

    if fieldtype == "id" || fieldtype == "rowid" {
        w.writeln("#[\\Doctrine\\ORM\\Mapping\\Id]", Some(&p.loc));
        let gen = extra
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("generator"))
            .map(|(_, v)| v.to_lowercase())
            .unwrap_or_else(|| "assigned".into());
        let strategy = match gen.as_str() {
            "assigned" | "assignedgenerator" => "NONE",
            "uuid" | "guid" | "uuidgenerator" => "CUSTOM",
            "sequence" | "sequencegenerator" => "SEQUENCE",
            _ => "IDENTITY",
        };
        w.writeln(&format!("#[\\Doctrine\\ORM\\Mapping\\GeneratedValue(strategy: '{strategy}')]"), None);
        if strategy == "CUSTOM" {
            w.writeln("#[\\Doctrine\\ORM\\Mapping\\CustomIdGenerator(class: \\Cf\\OrmUuidGenerator::class)]", None);
        }
    }

    if is_assoc {
        let target = extra
            .iter()
            .find(|(k, _)| {
                k.eq_ignore_ascii_case("cfc")
                    || k.eq_ignore_ascii_case("entityname")
                    || k.eq_ignore_ascii_case("targetentity")
            })
            .map(|(_, v)| emit_ctx::app_type_fqcn(v, file))
            .unwrap_or_else(|| "\\stdClass".into());
        let owner = emit_ctx::current_component_class().unwrap_or_default();
        let inversed_by = extra
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("inversedby"))
            .map(|(_, v)| v.as_str());
        let attr = match fieldtype.as_str() {
            "many-to-one" | "manytoone" => "ManyToOne",
            "one-to-many" | "onetomany" => "OneToMany",
            "one-to-one" | "onetoone" => "OneToOne",
            _ => "ManyToMany",
        };
        let mapped_by = extra.get("mappedby").cloned().or_else(|| {
            if attr == "OneToMany" {
                let fk = orm_foreign_key(p, &owner);
                Some(orm_owning_field(&target, &fk).unwrap_or_else(|| orm_implicit_field(&fk)))
            } else if attr == "ManyToMany" && emit_ctx::component_modifier(extra, "inverse") {
                let table = extra.get("linktable")?;
                emit_ctx::orm_property(&target, |field| {
                    field.extra.get("linktable").is_some_and(|name| name.eq_ignore_ascii_case(table))
                        && !emit_ctx::component_modifier(&field.extra, "inverse")
                }).map(|field| emit_ctx::php_declared_ident(&field.name))
            } else {
                None
            }
        });
        let mut args = format!("targetEntity: {target}::class");
        if let Some(m) = &mapped_by {
            args.push_str(&format!(", mappedBy: '{}'", m.replace('\'', "\\'")));
        }
        if let Some(m) = inversed_by {
            args.push_str(&format!(", inversedBy: '{}'", m.replace('\'', "\\'")));
        }
        if let Some(cascade) = extra.get("cascade") {
            match cascade.to_ascii_lowercase().as_str() {
                "all" | "all-delete-orphan" => args.push_str(", cascade: ['all']"),
                "save-update" => args.push_str(", cascade: ['persist']"),
                "delete" | "delete-orphan" => args.push_str(", cascade: ['remove']"),
                _ => {}
            }
            if attr == "OneToMany" && matches!(cascade.to_ascii_lowercase().as_str(), "all-delete-orphan" | "delete-orphan") {
                args.push_str(", orphanRemoval: true");
            }
        }
        w.writeln(
            &format!("#[\\Doctrine\\ORM\\Mapping\\{}({})]", attr, args),
            Some(&p.loc),
        );
        if mapped_by.is_none() {
            if attr == "ManyToMany" {
                if let Some(table) = extra.get("linktable") {
                    w.writeln(&format!("#[\\Doctrine\\ORM\\Mapping\\JoinTable(name: '{}')]", table.replace('\'', "\\'")), None);
                }
                let fk = orm_foreign_key(p, &owner);
                let inverse = extra.get("inversejoincolumn").cloned().unwrap_or_else(|| orm_pk_column(&target));
                emit_orm_join_column(w, "JoinColumn", &fk, &owner);
                emit_orm_join_column(w, "InverseJoinColumn", &inverse, &target);
            } else if matches!(attr, "ManyToOne" | "OneToOne") {
                let fk = extra.get("fkcolumn").or_else(|| extra.get("joincolumn")).cloned()
                    .unwrap_or_else(|| format!("{}_id", p.name));
                emit_orm_join_column(w, "JoinColumn", &fk, &target);
            }
        }
        return;
    }

    // Skip non-persistent helper props
    if fieldtype == "none" {
        return;
    }

    let mut col_args = format!("type: '{}'", dtype.replace('\'', "\\'"));
    if let Some(col) = extra
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("column") || k.eq_ignore_ascii_case("columnname"))
        .map(|(_, v)| v.as_str())
    {
        col_args = format!("name: '{}', {}", col.replace('\'', "\\'"), col_args);
    }
    if let Some(len) = extra
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("length"))
        .map(|(_, v)| v.as_str())
    {
        if len.chars().all(|c| c.is_ascii_digit()) {
            col_args.push_str(&format!(", length: {}", len));
        }
    }
    let allows_null = extra.get("nullable").map(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "yes" | "1"))
        .unwrap_or_else(|| !emit_ctx::component_modifier(extra, "notnull"));
    if !matches!(fieldtype.as_str(), "id" | "rowid") && allows_null {
        col_args.push_str(", nullable: true");
    }
    if extra.iter().any(|(k, v)| {
        k.eq_ignore_ascii_case("unique") && matches!(v.to_lowercase().as_str(), "true" | "yes" | "1")
    }) {
        col_args.push_str(", unique: true");
    }
    w.writeln(
        &format!("#[\\Doctrine\\ORM\\Mapping\\Column({})]", col_args),
        Some(&p.loc),
    );
}

fn orm_pk_column(class: &str) -> String {
    orm_pk_columns(class).into_iter().next().unwrap_or_else(|| "id".to_owned())
}

fn orm_pk_columns(class: &str) -> Vec<String> {
    emit_ctx::orm_identifier_properties(class).into_iter().map(|field| {
        field.extra.get("column").or_else(|| field.extra.get("columnname")).cloned()
            .unwrap_or_else(|| emit_ctx::php_declared_ident(&field.name))
    }).collect()
}

fn orm_foreign_key(field: &PropertyDecl, owner: &str) -> String {
    field.extra.get("fkcolumn").or_else(|| field.extra.get("joincolumn")).cloned()
        .unwrap_or_else(|| orm_pk_column(owner))
}

fn orm_owning_field(class: &str, column: &str) -> Option<String> {
    emit_ctx::orm_property(class, |field| {
        field.extra.get("fieldtype").is_some_and(|kind| {
            matches!(kind.to_ascii_lowercase().as_str(), "many-to-one" | "manytoone" | "one-to-one" | "onetoone")
        }) && field.extra.get("fkcolumn").or_else(|| field.extra.get("joincolumn"))
            .is_some_and(|fk| fk.eq_ignore_ascii_case(column))
    }).map(|field| emit_ctx::php_declared_ident(&field.name))
}

fn orm_implicit_field(fk: &str) -> String {
    format!("__cfOrmOwner_{}", emit_ctx::php_ident(fk))
}

fn emit_orm_join_column(w: &mut PhpWriter, kind: &str, column: &str, target: &str) {
    let ids = orm_pk_columns(target);
    for (index, column) in column.split(',').map(str::trim).enumerate() {
        let id = ids.get(index).map(String::as_str).unwrap_or("id");
        w.writeln(&format!("#[\\Doctrine\\ORM\\Mapping\\{kind}(name: '{}', referencedColumnName: '{}')]",
            column.replace('\'', "\\'"), id.replace('\'', "\\'")), None);
    }
}

fn emit_implicit_orm_owners(w: &mut PhpWriter, class: &str) {
    let mut declared = std::collections::BTreeSet::new();
    for (owner, field) in emit_ctx::orm_incoming_collections(class) {
        let fk = orm_foreign_key(&field, &owner);
        if field.extra.contains_key("mappedby") || orm_owning_field(class, &fk).is_some() || !declared.insert(fk.to_ascii_lowercase()) {
            continue;
        }
        w.writeln(&format!("#[\\Doctrine\\ORM\\Mapping\\ManyToOne(targetEntity: {owner}::class)]"), None);
        emit_orm_join_column(w, "JoinColumn", &fk, &owner);
        w.writeln(&format!("private mixed ${} = null;", orm_implicit_field(&fk)), None);
    }
}

fn doctrine_type(cf: &str) -> &'static str {
    match cf.to_lowercase().as_str() {
        "int" | "integer" | "numeric" | "long" => "integer",
        "short" | "smallint" => "smallint",
        "bigint" => "bigint",
        "double" | "float" | "decimal" | "big_decimal" => "float",
        "boolean" | "bool" | "yes_no" | "true_false" => "boolean",
        "date" => "date",
        "timestamp" | "datetime" | "calendar" => "datetime",
        "time" => "time",
        "binary" | "blob" | "clob" => "text",
        "text" | "longtext" => "text",
        "uuid" | "guid" => "guid",
        "json" | "struct" => "json",
        _ => "string",
    }
}

/// Hoist statically named CF static slots into PHP declarations.
pub(super) fn emit_static_init(
    body: &[Statement],
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    if body.is_empty() {
        return;
    }

    #[derive(Default)]
    struct StaticFields(std::collections::BTreeSet<String>);

    impl crate::ast::visitor::Visitor for StaticFields {
        fn visit_statement(&mut self, stmt: &Statement) {
            let targets = match stmt {
                Statement::Set { target, .. } => std::slice::from_ref(target),
                Statement::SetChain { targets, .. } => targets.as_slice(),
                _ => &[],
            };
            for target in targets {
                if let Expression::Variable { scope, name, .. } = target {
                    if scope.as_deref().is_none_or(|scope| scope.eq_ignore_ascii_case("static")) && !name.is_empty() {
                        self.0.insert(emit_ctx::php_ident(name));
                    }
                }
            }
            if !matches!(stmt, Statement::FunctionDecl { .. } | Statement::ComponentDecl { .. }) {
                crate::ast::visitor::walk_statement(self, stmt);
            }
        }

        fn visit_expression(&mut self, _expr: &Expression) {}
    }

    let mut fields = StaticFields::default();
    for stmt in body {
        crate::ast::visitor::Visitor::visit_statement(&mut fields, stmt);
    }
    for field in &fields.0 {
        w.writeln(&format!("protected static ${field};"), None);
    }
    w.writeln("private static function __cfEnsureStatic(): void {", None);
    w.indent();
    w.writeln("static $initialized = false;", None);
    w.writeln("if ($initialized) { return; }", None);
    // Mark active first so calling a static method from the block cannot recurse.
    w.writeln("$initialized = true;", None);
    emit_ctx::with_in_class(true, || {
        emit_ctx::with_formals(Vec::new(), || {
            emit_ctx::with_static_method(true, || {
                emit_ctx::with_in_function(|| {
                    if crate::codegen::udf_emit::body_uses_named_scope(body, "application") {
                        w.writeln("$application = \\Cf\\ApplicationScope::bag();", None);
                    }
                    if crate::codegen::udf_emit::body_uses_named_scope(body, "request") {
                        w.writeln("$request = \\Cf\\Request::bag();", None);
                    }
                    emit_ctx::with_static_init_fields(fields.0, || {
                        for stmt in body {
                            emit_statement_ctx(stmt, w, file, diag, true);
                        }
                    });
                });
            });
        });
    });
    w.dedent();
    w.writeln("}", None);
}

/// Auto `getX()` / `setX($value)` for `accessors="true"` components and per-property
/// `getter`/`setter` flags. Skipped when the CFC already defines a same-named method.
fn emit_property_accessors(
    properties: &[PropertyDecl],
    functions: &[Statement],
    accessors: bool,
    w: &mut PhpWriter,
) {
    let user_fns: Vec<String> = functions
        .iter()
        .filter_map(|f| match f {
            Statement::FunctionDecl { name, .. } => Some(name.to_lowercase()),
            _ => None,
        })
        .collect();
    let ucfirst = |n: &str| {
        let mut c = n.chars();
        match c.next() {
            Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
            None => String::new(),
        }
    };
    let unlinked_parent = emit_ctx::component_has_unlinked_ancestor();
    for p in properties {
        if p.name.is_empty() {
            continue;
        }
        let field = emit_ctx::php_declared_ident(&p.name);
        let want_get = (accessors || p.getter == Some(true)) && p.getter != Some(false);
        let want_set = (accessors || p.setter == Some(true)) && p.setter != Some(false);
        let base = ucfirst(&p.name);
        if want_get {
            let fname = emit_ctx::php_declared_ident(&format!("get{}", base));
            if !user_fns.contains(&fname.to_lowercase()) {
                // A generated accessor can override an explicit CF method whose
                // PHP signature accepts additional positional and named arguments.
                let params = if unlinked_parent || emit_ctx::parent_component_method(&fname).is_some() {
                    "...$arguments"
                } else {
                    ""
                };
                w.blank_line();
                w.writeln(&format!("public function {fname}({params}) {{"), Some(&p.loc));
                w.indent();
                w.writeln(&format!("return $this->{} ?? null;", field), None);
                w.dedent();
                w.writeln("}", None);
            }
        }
        if want_set {
            let fname = emit_ctx::php_declared_ident(&format!("set{}", base));
            if !user_fns.contains(&fname.to_lowercase()) {
                w.blank_line();
                w.writeln(
                    &format!("public function {}($value = null, ...$arguments) {{", fname),
                    Some(&p.loc),
                );
                w.indent();
                match p.type_hint.as_deref().map(|t| t.to_lowercase()).as_deref() {
                    Some("numeric") | Some("number") | Some("float") | Some("integer") | Some("int") => {
                        w.writeln("if ($value !== null) { $value = \\Cf\\Value::number($value); }", None);
                    }
                    Some("boolean") | Some("bool") => {
                        w.writeln("if ($value !== null) { $value = \\Cf\\Value::requireBool($value); }", None);
                    }
                    Some(t @ ("string" | "array" | "struct" | "query" | "date")) => {
                        w.writeln(
                            &format!("if ($value !== null) {{ \\Cf\\param_assert_type($value, '{}'); }}", t),
                            None,
                        );
                    }
                    _ => {}
                }
                w.writeln(&format!("$this->{} = $value;", field), None);
                w.writeln("return $this;", None);
                w.dedent();
                w.writeln("}", None);
            }
        }
    }
}

/// Deprecated entry points — always go through `udf_emit` (real PHP formals).
pub fn emit_udf_signature(
    args: &[ArgumentDecl],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> (String, String) {
    emit_udf_signature_ex(args, file, diag, false)
}

pub fn emit_udf_signature_ex(
    args: &[ArgumentDecl],
    file: &str,
    diag: &mut DiagnosticCollector,
    relax_required: bool,
) -> (String, String) {
    let plan = crate::codegen::udf_emit::plan_udf(
        args,
        &[],
        file,
        diag,
        relax_required,
        false,
    );
    (plan.signature, plan.formals_map)
}

pub fn emit_udf_prologue(
    w: &mut PhpWriter,
    args: &[ArgumentDecl],
    _formals_map: &str,
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    let plan = crate::codegen::udf_emit::plan_udf(args, &[], file, diag, false, false);
    crate::codegen::udf_emit::emit_prologue(w, args, &plan, file, diag);
}

fn default_is_php_constant(expr: &Expression) -> bool {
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

/// Map a ColdFusion type name to a PHP type hint.
fn php_type(cf_type: &str) -> &str {
    match cf_type.to_lowercase().as_str() {
        "string" => "string",
        // Keep numeric loose so CF string-number coercion still works at the call site.
        "numeric" | "number" | "float" | "integer" | "int" => "",
        // Booleans are coerced via \\Cf\\Value::toBool (accepts "yes"/"no").
        "boolean" | "bool" => "",
        // CF collections can use runtime objects, so a PHP array type would be too narrow.
        "array" => "",
        "struct" => "",
        "query" => "",
        "void" => "void",
        "any" | "" => "",
        _ => "",
    }
}

/// Map a ColdFusion exception type to a PHP catch type (legacy helper).
pub fn cf_exception_class(cf_type: &str) -> String {
    if cf_type.eq_ignore_ascii_case("any") {
        "\\Throwable".to_string()
    } else {
        "\\Cf\\Exception".to_string()
    }
}

/// Strip the outer quotes from a PHP string literal expression.
fn constant_tag_flag(expr: &Expression) -> Option<bool> {
    match expr {
        Expression::BoolLiteral { value, .. } => Some(*value),
        Expression::NumberLiteral { value, .. } => Some(*value != 0.0),
        Expression::StringLiteral { value, .. } => match value.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" => Some(true),
            "false" | "no" | "0" | "" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

fn emit_tag_flag(
    value: Option<&Expression>, w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector, loc: &SourceLocation,
) -> String {
    let Some(value) = value else { return "false".into(); };
    if let Some(value) = constant_tag_flag(value) {
        return value.to_string();
    }
    let condition = expr_gen::emit_condition(value, file, diag);
    let flag = emit_ctx::next_loop_tmp("$__cf_flag");
    w.writeln(&format!("{flag} = {condition};"), Some(loc));
    flag
}

fn strip_string_quotes(s: &str) -> Option<&str> {
    let s = s.trim();
    if (s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')) {
        Some(&s[1..s.len() - 1])
    } else {
        None
    }
}

/// Fold an include template expression to a static CF path when possible
/// (`#repeatString('../',depth)#core/…cfm` with `depth=3` → `../../../core/…cfm`).
fn fold_include_template(expr: &Expression) -> Option<String> {
    fold_include_expr(expr)
}

fn fold_include_expr(expr: &Expression) -> Option<String> {
    match expr {
        Expression::StringLiteral { value, .. } => Some(value.clone()),
        Expression::NumberLiteral { value, .. } => {
            if value.fract() == 0.0 {
                Some(format!("{}", *value as i64))
            } else {
                Some(format!("{}", value))
            }
        }
        Expression::Variable { scope, name, path, .. } if path.is_empty() => {
            let key = match scope.as_deref() {
                None | Some("") | Some("variables") | Some("this") | Some("local") => {
                    name.to_lowercase()
                }
                _ => return None,
            };
            emit_ctx::lookup_fold_num(&key).map(|n| {
                if n.fract() == 0.0 {
                    format!("{}", n as i64)
                } else {
                    format!("{}", n)
                }
            })
        }
        Expression::FunctionCall { name, args, .. }
            if name.eq_ignore_ascii_case("repeatString")
                || name.eq_ignore_ascii_case("repeat") =>
        {
            let needle = args.get(0).and_then(arg_expr).and_then(fold_include_expr)?;
            let count = args.get(1).and_then(arg_expr).and_then(|e| {
                fold_include_expr(e).and_then(|s| s.parse::<i64>().ok())
                    .or_else(|| match e {
                        Expression::NumberLiteral { value, .. } if value.fract() == 0.0 => {
                            Some(*value as i64)
                        }
                        Expression::Variable { name, path, .. } if path.is_empty() => {
                            emit_ctx::lookup_fold_num(name).map(|n| n as i64)
                        }
                        _ => None,
                    })
            })?;
            if count < 0 || count > 64 {
                return None;
            }
            Some(needle.repeat(count as usize))
        }
        Expression::BinaryOp {
            op: BinaryOperator::Concat,
            lhs,
            rhs,
            ..
        } => {
            let a = fold_include_expr(lhs)?;
            let b = fold_include_expr(rhs)?;
            Some(format!("{}{}", a, b))
        }
        Expression::Interpolated { parts, .. } => {
            let mut out = String::new();
            for p in parts {
                match p {
                    InterpolatedPart::Literal(s) => out.push_str(s),
                    InterpolatedPart::Expr(e) => out.push_str(&fold_include_expr(e)?),
                }
            }
            Some(out)
        }
        _ => None,
    }
}

fn arg_expr(arg: &Argument) -> Option<&Expression> {
    match arg {
        Argument::Positional(e) | Argument::Named { value: e, .. } => Some(e),
    }
}

/// Replace a CFML source extension with .php.
fn php_template_extension(path: &str) -> String {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".cfm") || lower.ends_with(".cfc") || lower.ends_with(".cfs") {
        format!("{}.php", &path[..path.len() - 4])
    } else {
        path.to_owned()
    }
}

/// A CF custom tag beside its caller takes precedence over application tag paths.
fn sibling_custom_tag(name: &str, from_file: &str) -> Option<String> {
    let leaf = name.get(3..).filter(|leaf| {
        name[..3].eq_ignore_ascii_case("cf_")
            && !leaf.is_empty()
            && leaf.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })?;
    let source_dir = Path::new(from_file).parent().filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let wanted = format!("{leaf}.cfm");
    let sibling = std::fs::read_dir(source_dir).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        (name.eq_ignore_ascii_case(&wanted) && entry.path().is_file()).then_some(name)
    })?;
    Some(emit_static_include_arg(&sibling, from_file))
}

/// Resolve static paths relative to the including template, using the folder
/// index for output filenames when a template and a component share a stem.
fn emit_static_include_arg(cf_path: &str, from_file: &str) -> String {
    use std::path::Component;

    let path = cf_path.replace('\\', "/");
    let (base, output) = if path.starts_with('/') {
        let Some(output) = emit_ctx::lookup_app_include(path.trim_start_matches('/')) else {
            return format!("\\Cf\\mapped_include('{}', __DIR__)", path.replace('\'', "\\'"));
        };
        ("PHUSION_APP", output)
    } else {
        let filename = from_file.replace('\\', "/");
        let source = Path::new(&filename);
        let relative_source = match emit_ctx::source_root() {
            Some(root) => emit_ctx::strip_prefix_flexible(source, &root),
            None if source.is_relative() => Some(source.to_path_buf()),
            None => None,
        };
        let mapped = relative_source.as_deref()
            .and_then(Path::parent)
            .and_then(|parent| {
                let target = parent.join(&path);
                let mut normalized = std::path::PathBuf::new();
                for part in target.components() {
                    match part {
                        Component::ParentDir if !normalized.pop() => return None,
                        Component::ParentDir | Component::CurDir => {}
                        _ => normalized.push(part),
                    }
                }
                let output = emit_ctx::lookup_include(&normalized.to_string_lossy())?;
                let common = parent.components().zip(Path::new(&output).components())
                    .take_while(|(source, target)| source == target)
                    .count();
                let parents = "../".repeat(parent.components().count() - common);
                let child = output.split('/').skip(common).collect::<Vec<_>>().join("/");
                Some(format!("{parents}{child}"))
            });
        let output = mapped.unwrap_or_else(|| php_template_extension(&path));
        ("__DIR__", output)
    };
    format!("{} . '/{}'", base, output.replace('\'', "\\'"))
}


fn query_part_chunks(
    node: &QueryBodyNode,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> Option<(String, Option<String>)> {
    match node {
        QueryBodyNode::SqlLiteral(text) => {
            if text.is_empty() {
                return None;
            }
            Some((format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'")), None))
        }
        QueryBodyNode::QueryParam(param) => {
            let value = expr_gen::emit_expr(&param.value, file, diag);
            let separator = param.separator.as_deref().unwrap_or(",")
                .replace('\\', "\\\\").replace('\'', "\\'");
            let binding = format!(
                "['v'=>{},'t'=>'{}','null'=>{},'list'=>{},'sep'=>'{}']",
                value,
                param.cf_sql_type.replace('\'', "\\'"),
                param.null,
                param.list,
                separator
            );
            Some(("'__CF_PARAM__'".to_string(), Some(binding)))
        }
        QueryBodyNode::SqlExpression(expr) => Some((expr_gen::emit_string(expr, file, diag), None)),
        QueryBodyNode::Conditional { .. } | QueryBodyNode::Control(_) => None,
    }
}

fn emit_query_body(
    body: &[QueryBodyNode],
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    for node in body {
        if let QueryBodyNode::Conditional { branches, otherwise } = node {
            for (index, (condition, body)) in branches.iter().enumerate() {
                let keyword = if index == 0 { "if" } else { "elseif" };
                let condition = expr_gen::emit_condition(condition, file, diag);
                w.writeln(&format!("{} ({}) {{", keyword, condition), None);
                w.indent();
                emit_query_body(body, w, file, diag);
                w.dedent();
                w.writeln("}", None);
            }
            if !otherwise.is_empty() {
                w.writeln("else {", None);
                w.indent();
                emit_query_body(otherwise, w, file, diag);
                w.dedent();
                w.writeln("}", None);
            }
        } else if let QueryBodyNode::Control(stmt) = node {
            emit_statement(stmt, w, file, diag);
        } else if let Some((sql, binding)) = query_part_chunks(node, file, diag) {
            w.writeln(&format!("$__cf_sql .= {};", sql), None);
            if let Some(binding) = binding {
                w.writeln(&format!("$__cf_sql_binds[] = {};", binding), None);
            }
        }
    }
}

fn emit_cf_query(
    name: Option<&str>,
    datasource: Option<&Expression>,
    attribute_collection: Option<&Expression>,
    result: Option<&str>,
    dbtype: Option<&str>,
    max_rows: Option<&Expression>,
    timeout: Option<&Expression>,
    cached_within: Option<&Expression>,
    cached_after: Option<&Expression>,
    return_type: Option<&str>,
    body: &[QueryBodyNode],
    loc: &crate::ast::nodes::SourceLocation,
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    if let Some(attrs) = attribute_collection {
        let attrs = expr_gen::emit_expr(attrs, file, diag);
        w.writeln(&format!("$__cf_query_attrs = \\Cf\\arg_collection({});", attrs), Some(loc));
    }
    let result_name = name.or(result).unwrap_or("__query_result");
    let result_lvalue = if name.is_none() && attribute_collection.is_some() {
        format!("${{\\strtolower((string) ($__cf_query_attrs['name'] ?? '{}'))}}", emit_ctx::php_ident(result_name))
    } else {
        named_result_lvalue(result_name, file, loc, diag)
    };
    // Bare PHP ident for legacy `${}` sites that still need a simple name (HQL/array coerce).
    let result_var = if result_name.contains('.') {
        "__query_result".to_string()
    } else {
        emit_ctx::php_ident(result_name)
    };
    let result_struct = result.map(|s| s.to_lowercase());

    let (sql_expr, binds_expr) = if body.iter().any(|node| matches!(node, QueryBodyNode::Conditional { .. } | QueryBodyNode::Control(_))) {
        w.writeln("$__cf_sql = '';", Some(loc));
        w.writeln("$__cf_sql_binds = [];", None);
        emit_query_body(body, w, file, diag);
        ("$__cf_sql".to_string(), "$__cf_sql_binds".to_string())
    } else {
        let mut sql_chunks = Vec::new();
        let mut bind_chunks = Vec::new();
        for node in body {
            if let Some((sql, binding)) = query_part_chunks(node, file, diag) {
                sql_chunks.push(sql);
                bind_chunks.extend(binding);
            }
        }
        let sql = if sql_chunks.is_empty() {
            "''".to_string()
        } else {
            sql_chunks.join(" . ")
        };
        (sql, format!("[{}]", bind_chunks.join(", ")))
    };
    let max_e = match max_rows {
        Some(value) => expr_gen::emit_expr(value, file, diag),
        None if attribute_collection.is_some() => "($__cf_query_attrs['maxrows'] ?? -1)".to_string(),
        None => "-1".to_string(),
    };

    // Options for \\Cf\\sql_run: timeout + query cache (cachedWithin / cachedAfter).
    let mut opt_parts: Vec<String> = Vec::new();
    if let Some(t) = timeout {
        let tv = expr_gen::emit_expr(t, file, diag);
        opt_parts.push(format!("'timeout'=>{}", tv));
    }
    if let Some(cw) = cached_within {
        let cv = expr_gen::emit_expr(cw, file, diag);
        opt_parts.push(format!("'cachedWithin'=>{}", cv));
    }
    if let Some(ca) = cached_after {
        let cv = expr_gen::emit_expr(ca, file, diag);
        opt_parts.push(format!("'cachedAfter'=>{}", cv));
    }
    let opts_expr = format!("[{}]", opt_parts.join(", "));

    if dbtype == Some("query") {
        w.writeln(
            &format!(
                "$__cf_q = \\Cf\\qoq({}, {}, {}, get_defined_vars()); $meta = $__cf_q[1] ?? null; {} = $__cf_q[0];",
                sql_expr, binds_expr, max_e, result_lvalue
            ),
            Some(loc),
        );
    } else if dbtype == Some("hql") {
        let rt = return_type
            .map(|s| s.to_lowercase())
            .unwrap_or_else(|| "query".into());
        // Turn CF queryparam placeholders into JDBC-style ? and collect values.
        w.writeln(
            &format!("$__cf_hql_binds = {};", binds_expr),
            Some(loc),
        );
        w.writeln(
            "$__cf_hql_params = []; foreach ($__cf_hql_binds as $__b) { $__cf_hql_params[] = $__b['v'] ?? null; }",
            None,
        );
        w.writeln(
            &format!(
                "$__cf_hql_sql = str_replace('__CF_PARAM__', '?', {});",
                sql_expr
            ),
            None,
        );
        w.writeln(
            &format!(
                "${} = \\Cf\\Orm::queryHql($__cf_hql_sql, $__cf_hql_params, '{}'); $meta = ['cached'=>false,'sql'=>$__cf_hql_sql];",
                result_var,
                rt.replace('\'', "\\'")
            ),
            None,
        );
    } else {
        let ds = match datasource {
            Some(expr) => expr_gen::emit_expr(expr, file, diag),
            None if attribute_collection.is_some() => "$__cf_query_attrs['datasource'] ?? null".to_string(),
            None => "null".to_string(),
        };
        w.writeln(&format!("$pdo = \\Cf\\Datasources::get({});", ds), Some(loc));
        w.writeln(
            &format!(
                "$__cf_q = \\Cf\\sql_run($pdo, {}, {}, {}, {}); $meta = $__cf_q[1] ?? null; {} = $__cf_q[0];",
                sql_expr, binds_expr, max_e, opts_expr, result_lvalue
            ),
            None,
        );
    }

    if dbtype != Some("hql") {
        if let Some(rt) = return_type {
            let rt_l = rt.to_lowercase();
            match rt_l.as_str() {
                "query" | "" => {}
                "array" => {
                    w.writeln(
                        &format!("${} = \\Cf\\query_to_array(${});", result_var, result_var),
                        Some(loc),
                    );
                }
                "struct" | "structure" => {
                    w.writeln(
                        &format!("${} = \\Cf\\query_to_struct(${});", result_var, result_var),
                        Some(loc),
                    );
                }
                other => {
                    w.writeln(
                        &format!(
                            "/* cfquery returntype='{}' not coerced */",
                            other.replace('\'', "\\'")
                        ),
                        Some(loc),
                    );
                }
            }
        }
    }

    if let Some(rs) = result_struct {
        w.writeln(
            &format!(
                "${} = $meta;",
                rs
            ),
            None,
        );
    }
}

fn emit_stored_proc(
    procedure: &Expression,
    datasource: Option<&Expression>,
    result: Option<&str>,
    return_code: bool,
    params: &[ProcParamNode],
    results: &[ProcResultNode],
    loc: &crate::ast::nodes::SourceLocation,
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    let ds = match datasource {
        Some(e) => expr_gen::emit_expr(e, file, diag),
        None => "null".to_string(),
    };
    let proc = expr_gen::emit_expr(procedure, file, diag);
    let mut bind_chunks = Vec::new();
    for p in params {
        let typ = match p.cf_type {
            ProcParamType::In => "in",
            ProcParamType::Out => "out",
            ProcParamType::InOut => "inout",
        };
        let val = p
            .value
            .as_ref()
            .map(|e| expr_gen::emit_expr(e, file, diag))
            .unwrap_or_else(|| "null".to_string());
        let var = p
            .variable
            .as_deref()
            .map(|s| format!("'{}'", s.to_lowercase().replace('\'', "\\'")))
            .unwrap_or_else(|| "null".to_string());
        let dbv = p
            .db_varname
            .as_deref()
            .map(|s| format!("'{}'", s.replace('\'', "\\'")))
            .unwrap_or_else(|| "null".to_string());
        let maxlen = p
            .max_length
            .as_ref()
            .map(|e| expr_gen::emit_expr(e, file, diag))
            .unwrap_or_else(|| "null".to_string());
        let scale = p
            .scale
            .as_ref()
            .map(|e| expr_gen::emit_expr(e, file, diag))
            .unwrap_or_else(|| "null".to_string());
        bind_chunks.push(format!(
            "['dir'=>'{}','v'=>{},'var'=>{},'t'=>'{}','null'=>{},'dbvarname'=>{},'maxlength'=>{},'scale'=>{}]",
            typ,
            val,
            var,
            p.cf_sql_type.replace('\'', "\\'"),
            if p.null { "true" } else { "false" },
            dbv,
            maxlen,
            scale
        ));
    }
    let mut result_chunks = Vec::new();
    for r in results {
        let max_e = r
            .max_rows
            .as_ref()
            .map(|e| expr_gen::emit_expr(e, file, diag))
            .unwrap_or_else(|| "-1".to_string());
        let rs = r
            .result_set
            .map(|n| n.to_string())
            .unwrap_or_else(|| "null".to_string());
        result_chunks.push(format!(
            "['name'=>'{}','resultset'=>{},'maxrows'=>{}]",
            r.name.to_lowercase().replace('\'', "\\'"),
            rs,
            max_e
        ));
    }
    w.writeln(&format!("$pdo = \\Cf\\Datasources::get({});", ds), Some(loc));
    w.writeln(
        &format!(
            "$proc = \\Cf\\storedproc($pdo, {}, [{}], [{}]);",
            proc,
            bind_chunks.join(", "),
            result_chunks.join(", ")
        ),
        None,
    );
    for p in params {
        if matches!(p.cf_type, ProcParamType::Out | ProcParamType::InOut) {
            if let Some(var) = p.variable.as_deref() {
                let v = var.to_lowercase();
                w.writeln(
                    &format!(
                        "${0} = $proc['outs']['{0}'] ?? null;",
                        v.replace('\'', "\\'")
                    ),
                    None,
                );
            }
        }
    }
    for r in results {
        w.writeln(
            &format!(
                "${0} = $proc['results']['{0}'] ?? \\Cf\\query_from_rows([]);",
                r.name.to_lowercase()
            ),
            None,
        );
    }
    // CF: result="r" → r.statusCode / r.executionTime; returncode without result → cfstoredproc.statusCode
    let meta_var = result
        .map(|s| s.to_lowercase())
        .unwrap_or_else(|| "cfstoredproc".to_string());
    if result.is_some() || return_code {
        w.writeln(
            &format!(
                "${0} = $proc['result'];",
                meta_var
            ),
            None,
        );
    }
}

/// Keep the PHP throwable separate from CF user variables and catch structs.
fn emit_try_catches(
    catches: &[CatchClause],
    retry: Option<&str>,
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    let (specifics, anys): (Vec<&CatchClause>, Vec<&CatchClause>) = catches
        .iter()
        .partition(|c| !c.cf_type.eq_ignore_ascii_case("any"));
    let ordered: Vec<&CatchClause> = specifics.into_iter().chain(anys.iter().copied()).collect();
    let only_any = ordered.len() == 1 && ordered[0].cf_type.eq_ignore_ascii_case("any");
    let covers_any = ordered
        .iter()
        .any(|c| c.cf_type.eq_ignore_ascii_case("any"));

    let throwable = format!("${}", emit_ctx::next_loop_tmp("__cf_throwable"));

    w.writeln(
        &format!("}} catch (\\Throwable {}) {{", throwable),
        None,
    );
    w.indent();

    emit_ctx::with_retry_target(retry, || emit_ctx::with_catch_throwable(&throwable, || {
        if only_any {
            emit_catch_binding(ordered[0], &throwable, w);
            for s in &ordered[0].body {
                emit_statement(s, w, file, diag);
            }
            return;
        }

        let mut first = true;
        for c in &ordered {
            let cond = if c.cf_type.eq_ignore_ascii_case("any") {
                "true".to_string()
            } else {
                let ty = c.cf_type.replace('\\', "\\\\").replace('\'', "\\'");
                format!("\\Cf\\Exception::isType({}, '{}')", throwable, ty)
            };
            if first {
                w.writeln(&format!("if ({}) {{", cond), None);
                first = false;
            } else {
                w.writeln(&format!("}} elseif ({}) {{", cond), None);
            }
            w.indent();
            emit_catch_binding(c, &throwable, w);
            for s in &c.body {
                emit_statement(s, w, file, diag);
            }
            w.dedent();
        }
        if !covers_any {
            w.writeln("} else {", None);
            w.indent();
            w.writeln(&format!("throw {};", throwable), None);
            w.dedent();
            w.writeln("}", None);
        } else {
            w.writeln("}", None);
        }
    }));

    w.dedent();
}

fn contains_retry(body: &[Statement]) -> bool {
    use crate::ast::visitor::{walk_statement, Visitor};

    #[derive(Default)]
    struct RetryFinder(bool);
    impl Visitor for RetryFinder {
        fn visit_statement(&mut self, stmt: &Statement) {
            match stmt {
                Statement::Retry { .. } => self.0 = true,
                Statement::FunctionDecl { .. } | Statement::ComponentDecl { .. } => {}
                Statement::Try { body, finally, .. } => {
                    for child in body.iter().chain(finally.iter().flatten()) {
                        self.visit_statement(child);
                    }
                }
                _ if !self.0 => walk_statement(self, stmt),
                _ => {}
            }
        }

        fn visit_expression(&mut self, _expr: &Expression) {}
    }
    let mut finder = RetryFinder::default();
    body.iter().for_each(|stmt| finder.visit_statement(stmt));
    finder.0
}

fn emit_catch_binding(c: &CatchClause, throwable: &str, w: &mut PhpWriter) {
    let v = c.var_name.to_lowercase();
    // Catch binders are function-locals; register so CFC body reads stay `$e` / `$cfcatch`
    // (not `$this->e`). Same gap as for-in loop binders.
    emit_ctx::note_local(&v);
    if v != "cfcatch" {
        emit_ctx::note_local("cfcatch");
    }
    if v == "cfcatch" {
        w.writeln(
            &format!("$cfcatch = \\Cf\\Exception::info({});", throwable),
            None,
        );
    } else {
        w.writeln(
            &format!("${} = \\Cf\\Exception::info({});", v, throwable),
            None,
        );
        w.writeln(&format!("$cfcatch = ${};", v), None);
    }
}

fn dot_assignment(parent: &str, field: &str, value: &str, loc: &SourceLocation) -> String {
    if parent == "$this" {
        format!("$this->{} = {value};", emit_ctx::current_component_property(field))
    } else if parent == emit_ctx::arguments_scope_php() {
        let key = expr_gen::php_field_literal(&emit_ctx::php_struct_key(field));
        format!("{parent}[{key}] = {value};")
    } else {
        let key = expr_gen::php_field_literal(&loc.identifier_key(field));
        format!("\\Cf\\Access::setDot({parent}, {key}, {value});")
    }
}

fn dot_parent(parent: &str, field: &str, loc: &SourceLocation) -> String {
    if parent == "$this" {
        format!("$this->{}", emit_ctx::current_component_property(field))
    } else if parent == emit_ctx::arguments_scope_php() {
        let key = expr_gen::php_field_literal(&emit_ctx::php_struct_key(field));
        format!("{parent}[{key}]")
    } else {
        let key = expr_gen::php_field_literal(&loc.identifier_key(field));
        format!("\\Cf\\Access::dotSlot({parent}, {key})")
    }
}

fn has_writable_root(expr: &Expression) -> bool {
    match expr {
        Expression::Variable { .. } => true,
        Expression::FieldAccess { object, .. } => has_writable_root(object),
        Expression::Subscript { base, .. } => has_writable_root(base),
        _ => false,
    }
}

fn emit_ensure_lvalue_base(expr: &Expression, file: &str, diag: &mut DiagnosticCollector) -> String {
    match expr {
        Expression::FieldAccess { object, field, loc, .. } => {
            let parent = emit_ensure_lvalue_base(object, file, diag);
            dot_parent(&parent, field, loc)
        }
        Expression::Subscript { base, index, .. } if !expr_gen::is_bare_arguments(base) => {
            let parent = emit_ensure_lvalue_base(base, file, diag);
            let key = expr_gen::emit_expr(index, file, diag);
            format!("\\Cf\\Access::indexSlot({parent}, {key})")
        }
        other => expr_gen::emit_lvalue_expr(other, file, diag),
    }
}

fn emit_path_assignment(
    target: &Expression,
    value_php: &str,
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
    loc: &SourceLocation,
) {
    let Expression::Variable {
        scope,
        name,
        path,
        loc: vloc,
        ..
    } = target
    else {
        let t = expr_gen::emit_lvalue_expr(target, file, diag);
        w.writeln(&format!("{} = {};", t, value_php), Some(loc));
        return;
    };
    if path.is_empty() {
        let t = expr_gen::emit_lvalue_expr(target, file, diag);
        w.writeln(&format!("{} = {};", t, value_php), Some(loc));
        return;
    }

    let scope_str = scope.as_deref().unwrap_or("");
    let mut base = crate::codegen::scope_map::map_scope_lvalue(
        scope_str,
        name,
        file,
        vloc.start_line,
        vloc.start_col,
        diag,
    );
    if scope.is_none() && name.eq_ignore_ascii_case("arguments") {
        base = emit_ctx::arguments_scope_php();
    }

    // `q.col[row] = v` — Field then Index as the last two segments.
    if path.len() >= 2 {
        if let (PathSegment::Field(f), PathSegment::Index(i)) =
            (&path[path.len() - 2], &path[path.len() - 1])
        {
            let mut parent = base.clone();
            for seg in &path[..path.len() - 2] {
                parent = match seg {
                    PathSegment::Field(field) => dot_parent(&parent, field, vloc),
                    PathSegment::Index(index) => expr_gen::emit_index_lvalue(&parent, index, file, diag),
                };
            }
            let row = if let Some(zero) = expr_gen::fold_cf_list_index(i) {
                (zero + 1).to_string()
            } else {
                expr_gen::emit_expr(i, file, diag)
            };
            w.writeln(
                &format!(
                    "\\Cf\\Access::setColumnAt({}, '{}', {}, {}{});",
                    parent,
                    f.replace('\\', "\\\\").replace('\'', "\\'"),
                    row,
                    value_php,
                    expr_gen::preserve_key_case_argument(vloc)
                ),
                Some(loc),
            );
            return;
        }
    }

    let (last, preceding) = path.split_last().unwrap();
    let mut parent = base;
    for seg in preceding {
        parent = match seg {
            PathSegment::Field(field) => dot_parent(&parent, field, vloc),
            PathSegment::Index(index) => expr_gen::emit_index_lvalue(&parent, index, file, diag),
        };
    }

    match last {
        PathSegment::Field(field) => {
            w.writeln(&dot_assignment(&parent, field, value_php, vloc), Some(loc));
        }
        PathSegment::Index(i) => {
            let slot = expr_gen::emit_index_lvalue(&parent, i, file, diag);
            w.writeln(&format!("{} = {};", slot, value_php), Some(loc));
        }
    }
}
