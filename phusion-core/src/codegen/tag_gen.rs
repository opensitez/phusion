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
                                            &format!("$this->{} = {};", id, v),
                                            Some(loc),
                                        );
                                    }
                                } else {
                                    w.writeln(
                                        &format!("$this->{} = {};", id, v),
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
                                    &format!("$this->{} = {};", id, v),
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
                            }
                        }
                        Some(s) if s.eq_ignore_ascii_case("arguments") => {
                            if let Some(sp) = emit_ctx::formal_spelling(name) {
                                w.writeln(&format!("${} = {};", sp, v), Some(loc));
                            } else {
                                w.writeln(
                                    &format!("$arguments['{}'] = {};", lower, v),
                                    Some(loc),
                                );
                            }
                        }
                        Some(s) if s.eq_ignore_ascii_case("this") && emit_ctx::in_class() => {
                            w.writeln(
                                &format!("$this->{} = {};", emit_ctx::php_ident(name), v),
                                Some(loc),
                            );
                        }
                        _ => {
                            let t = expr_gen::emit_expr(target, file, diag);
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
                    if is_variables_bag {
                        let i = expr_gen::emit_expr(index, file, diag);
                        if emit_ctx::in_class() {
                            if let Expression::StringLiteral { value, .. } = index.as_ref() {
                                w.writeln(
                                    &format!("$this->{} = {};", value.to_lowercase(), v),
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
                    } else if let Expression::FieldAccess { object, field, .. } = base.as_ref() {
                        // `q.col[row] = v` via FieldAccess base.
                        let obj = expr_gen::emit_expr(object, file, diag);
                        let row = if let Some(zero) = expr_gen::fold_cf_list_index(index) {
                            (zero + 1).to_string()
                        } else {
                            expr_gen::emit_expr(index, file, diag)
                        };
                        w.writeln(
                            &format!(
                                "\\Cf\\Access::setColumnAt({}, '{}', {}, {});",
                                obj,
                                field.replace('\\', "\\\\").replace('\'', "\\'"),
                                row,
                                v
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
                                    "\\Cf\\Access::setColumnAt({}, '{}', {}, {});",
                                    obj,
                                    f.replace('\\', "\\\\").replace('\'', "\\'"),
                                    row,
                                    v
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
                Expression::FieldAccess { object, field, .. } => {
                    let obj = emit_ensure_lvalue_base(object, file, diag);
                    let key = emit_ctx::php_struct_key(field);
                    let esc = key.replace('\\', "\\\\").replace('\'', "\\'");
                    if obj == "$this" {
                        w.writeln(
                            &format!("$this->{} = {};", emit_ctx::php_ident(field), v),
                            Some(loc),
                        );
                    } else {
                        w.writeln(&format!("{}['{}'] = {};", obj, esc, v), Some(loc));
                    }
                }
                // Dynamic name: <cfset "#objectname#.#itemname#" = …> → set_variable.
                Expression::Interpolated { .. }
                | Expression::BinaryOp {
                    op: BinaryOperator::Concat,
                    ..
                } => {
                    let t = expr_gen::emit_expr(target, file, diag);
                    w.writeln(
                        &format!("\\Cf\\set_variable({}, {});", t, v),
                        Some(loc),
                    );
                }
                _ => {
                    let t = expr_gen::emit_expr(target, file, diag);
                    w.writeln(&format!("{} = {};", t, v), Some(loc));
                }
            }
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
            body,
            query,
            group,
            start_row,
            max_rows,
            loc,
        } => {
            emit_ctx::with_cfoutput(|| {
                if let Some(qn) = query {
                    emit_cf_output_query(
                        qn,
                        group.as_deref(),
                        start_row.as_ref(),
                        max_rows.as_ref(),
                        body,
                        w,
                        file,
                        diag,
                        loc,
                    );
                } else {
                    emit_template_nodes(body, w, file, diag, loc);
                }
            });
        }

        Statement::If { condition, consequent, alternates, else_body, loc } => {
            let cond = expr_gen::emit_expr(condition, file, diag);
            w.writeln(&format!("if ({}) {{", cond), Some(loc));
            w.indent();
            for s in consequent { emit_statement(s, w, file, diag); }
            w.dedent();
            for alt in alternates {
                let ac = expr_gen::emit_expr(&alt.condition, file, diag);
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
            w.writeln(&format!("switch ({}) {{", disc), Some(loc));
            w.indent();
            for c in cases {
                for val in &c.values {
                    let v = expr_gen::emit_expr(val, file, diag);
                    w.writeln(&format!("case {}:", v), None);
                }
                w.indent();
                for s in &c.body {
                    emit_statement_ctx(s, w, file, diag, in_class);
                }
                w.dedent();
            }
            if let Some(body) = default {
                w.writeln("default:", None);
                w.indent();
                for s in body {
                    emit_statement_ctx(s, w, file, diag, in_class);
                }
                w.dedent();
            }
            w.dedent();
            w.writeln("}", None);
        }

        Statement::Loop { kind, body, loc } => {
            emit_loop(kind, body, loc, w, file, diag);
        }

        Statement::Break { loc } => w.writeln("break;", Some(loc)),
        Statement::Continue { loc } => w.writeln("continue;", Some(loc)),

        Statement::Return { value, loc } | Statement::Return_ { value, loc } => {
            if let Some(v) = value {
                let pv = expr_gen::emit_expr(v, file, diag);
                w.writeln(&format!("return {};", pv), Some(loc));
            } else {
                w.writeln("return;", Some(loc));
            }
        }

        Statement::FunctionDecl { name, access, return_type, output, args, body, loc, .. } => {
            let nested = !in_class && emit_ctx::in_function();
            let php_name = if in_class {
                emit_ctx::php_ident(name)
            } else if nested {
                emit_ctx::php_ident(name)
            } else {
                emit_ctx::register_udf(name)
            };
            let declared: Vec<String> = args.iter().map(|a| crate::codegen::emit_ctx::php_ident(&a.name)).collect();
            let ret = return_type
                .as_deref()
                .and_then(|r| {
                    let t = php_type(r);
                    if t.is_empty() {
                        None
                    } else {
                        Some(format!(": {}", t))
                    }
                })
                .unwrap_or_default();
            // Real PHP formals — mirrors CFML; no ArgOmit / args_finish / arg_has prologue.
            let plan = crate::codegen::udf_emit::plan_udf(
                args, body, file, diag, /* relax_required */ false, in_class,
            );
            let sig = &plan.signature;
            if in_class {
                let vis = match access {
                    AccessModifier::Public | AccessModifier::Remote | AccessModifier::Package => "public",
                    AccessModifier::Private => "private",
                    AccessModifier::Protected => "protected",
                };
                let remote_comment = match access {
                    AccessModifier::Remote => " /* @remote */",
                    AccessModifier::Package => " /* @package */",
                    _ => "",
                };
                w.writeln(&format!("{}{} function {}({}){} {{", vis, remote_comment, php_name, sig, ret), Some(loc));
            } else if nested {
                // Nested script functions → closures so enclosing locals are captured.
                let use_clause = expr_gen::closure_use_clause(body, &declared);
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
            crate::codegen::udf_emit::emit_prologue(w, args, &plan, file, diag);
            if in_class && plan.needs_application {
                w.writeln("$application = \\Cf\\ApplicationScope::bag();", None);
            }
            if in_class && plan.needs_request {
                w.writeln("$request = \\Cf\\Request::bag();", None);
            }
            // `output="false"` is a CFML suppress flag — don't wrap every method in ob_*.
            let _ = output;
            emit_ctx::set_formals(declared.clone());
            emit_ctx::with_in_function(|| {
                for s in body {
                    emit_statement_ctx(s, w, file, diag, in_class);
                }
            });
            emit_ctx::clear_formals();
            w.dedent();
            if nested {
                w.writeln("};", None);
            } else {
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
            accessors,
            loc,
            extra: comp_extra,
            ..
        } => {
            emit_ctx::clear_fold_nums();
            // CF component type name is the .cfc file stem; packages → App\{path}.
            let class_name = Path::new(file)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| name.clone());
            // Namespace is emitted by generate() before runtime require (PHP rule).
            // Bare `extends="Greeter"` → same namespace (unqualified); dotted → \App\….
            let ext = extends
                .as_deref()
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
            let is_persistent = comp_extra
                .iter()
                .any(|(k, v)| {
                    k.eq_ignore_ascii_case("persistent")
                        && matches!(v.to_lowercase().as_str(), "true" | "yes" | "1")
                })
                || comp_extra
                    .keys()
                    .any(|k| k.eq_ignore_ascii_case("entityname"));
            w.writeln("#[\\AllowDynamicProperties]", None);
            if is_persistent {
                emit_orm_entity_attrs(w, &class_name, comp_extra);
            }
            w.writeln(
                &format!("class {}{}{} {{", class_name, ext, imp),
                Some(loc),
            );
            w.indent();
            // Metadata for getMetaData() comes from PHP Reflection (+ MetaAttr), not a JSON blob.
            for p in properties {
                if is_persistent {
                    emit_orm_property_attrs(w, p, file);
                }
                let type_str = p
                    .type_hint
                    .as_deref()
                    .map(|t| format!("/** @var {} */ ", t))
                    .unwrap_or_default();
                let default_str = p
                    .default
                    .as_ref()
                    .map(|d| {
                        format!(
                            " = {}",
                            emit_typed_default(d, p.type_hint.as_deref(), file, diag)
                        )
                    })
                    .unwrap_or_default();
                w.writeln(
                    &format!("{}public ${}{};", type_str, p.name, default_str),
                    Some(&p.loc),
                );
            }
            w.blank_line();
            w.writeln("public function __construct(...$args) {", None);
            w.indent();
            if extends.is_some() {
                // Run the parent pseudo-constructor (variables/this state); init args are
                // handled below by this class's own init forwarding, not the parent's.
                w.writeln("parent::__construct();", None);
            }
            w.writeln("$application = \\Cf\\ApplicationScope::bag();", None);
            w.writeln("$request = \\Cf\\Request::bag();", None);
            emit_ctx::with_in_class(true, || {
                for s in init_body {
                    emit_statement_ctx(s, w, file, diag, true);
                }
            });
            // If the component defines init and constructor args were passed, call it
            // (mirrors Lucee `new Foo(1,2)` → init). Positional only.
            w.writeln(
                "if (count($args) > 0 && method_exists($this, 'init')) { $this->init(...$args); }",
                None,
            );
            w.dedent();
            w.writeln("}", None);
            emit_property_accessors(properties, functions, *accessors, w);
            let has_missing = functions.iter().any(|f| matches!(f,
                Statement::FunctionDecl { name, .. } if name.eq_ignore_ascii_case("onMissingMethod")));
            if has_missing {
                w.blank_line();
                w.writeln("public function __call($name, $args) {", None);
                w.indent();
                w.writeln("return $this->onMissingMethod($name, \\Cf\\missing_method_args($args));", None);
                w.dedent();
                w.writeln("}", None);
            }
            if !functions.is_empty() {
                w.blank_line();
            }
            emit_ctx::with_in_class(true, || {
                for f in functions {
                    emit_statement_ctx(f, w, file, diag, true);
                }
            });
            w.dedent();
            w.writeln("}", None);
            if is_persistent {
                let fqcn = emit_ctx::app_type_fqcn(&class_name, file);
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
            let iface_name = Path::new(file)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| name.clone());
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
                        &format!("public function {}(...$arguments);", fname),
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
                w.writeln("try {", Some(loc));
                w.indent();
                for s in body {
                    emit_statement(s, w, file, diag);
                }
                w.dedent();
                emit_try_catches(catches, w, file, diag);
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

        Statement::Query {
            name,
            datasource,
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
            datasource,
            table,
            pattern,
            dbname,
            loc,
        } => {
            let ds = match datasource {
                Some(e) => expr_gen::emit_expr(e, file, diag),
                None => "null".to_string(),
            };
            let table_e = table
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "null".to_string());
            let pattern_e = pattern
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "null".to_string());
            let dbname_e = dbname
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "null".to_string());
            let var = name.to_lowercase();
            w.writeln(
                &format!(
                    "${} = \\Cf\\dbinfo(\\Cf\\Datasources::get({}), '{}', {}, {}, {});",
                    var,
                    ds,
                    info_type.replace('\'', "\\'"),
                    table_e,
                    pattern_e,
                    dbname_e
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

        Statement::Include { template, loc } => {
            // Resolve to a real PHP path at transpile time whenever the template is static.
            if let Some(lit) = fold_include_template(template) {
                w.writeln(
                    &format!("include {};", emit_static_include_arg(&lit, file)),
                    Some(loc),
                );
            } else {
                let path = expr_gen::emit_expr(template, file, diag);
                if let Some(lit) = strip_string_quotes(&path).filter(|p| !p.is_empty()) {
                    w.writeln(
                        &format!("include {};", emit_static_include_arg(lit, file)),
                        Some(loc),
                    );
                } else {
                    // Dynamic expression — still rewrite .cfm→.php inside string parts via emit_expr.
                    w.writeln(
                        &format!("include __DIR__ . '/' . {};", path),
                        Some(loc),
                    );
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

        Statement::Location { url, loc, .. } => {
            let u = expr_gen::emit_expr(url, file, diag);
            w.writeln(&format!("header('Location: ' . {});", u), Some(loc));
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
            // Capture CF scopes by ref — PHP closures do not inherit parent locals.
            w.writeln(
                &format!(
                    "\\Cf\\Lock::run({}, {}, '{}', function() use (&$application, &$request) {{",
                    name_php, timeout_php, typ
                ),
                Some(loc),
            );
            w.indent();
            for s in body {
                emit_statement(s, w, file, diag);
            }
            w.dedent();
            w.writeln(&format!("}}, '{}');", scope_php), None);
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

        Statement::Application { name, session_management, session_timeout, application_timeout, loc } => {
            // Alias of Application.cfc this.* — mutates the shared runtime settings bag.
            let mut parts = Vec::new();
            if !name.is_empty() {
                parts.push(format!(
                    "'name'=>'{}'",
                    name.replace('\\', "\\\\").replace('\'', "\\'")
                ));
            }
            parts.push(format!(
                "'sessionManagement'=>{}",
                if *session_management { "true" } else { "false" }
            ));
            if let Some(st) = session_timeout {
                let sv = expr_gen::emit_expr(st, file, diag);
                parts.push(format!("'sessionTimeout'=>{}", sv));
            }
            if let Some(at) = application_timeout {
                let av = expr_gen::emit_expr(at, file, diag);
                parts.push(format!("'applicationTimeout'=>{}", av));
            }
            w.writeln(
                &format!("\\Cf\\Config::apply([{}]);", parts.join(", ")),
                Some(loc),
            );
            w.writeln("$application = \\Cf\\ApplicationScope::bag();", None);
            w.writeln("$request = \\Cf\\Request::bag();", None);
            if *session_management {
                w.writeln("$session = &$_SESSION;", None);
            }
        }

        Statement::Http { method, url, username, password, timeout, result, params, loc } => {
            let u = expr_gen::emit_expr(url, file, diag);
            let meth = if method.is_empty() {
                "GET".to_string()
            } else {
                method.replace('\'', "\\'")
            };
            let mut opts: Vec<String> = Vec::new();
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
            let result_var = result
                .as_deref()
                .unwrap_or("cfhttp")
                .to_lowercase();
            w.writeln(
                &format!(
                    "${} = \\Cf\\Http::run('{}', {}, {});",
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
            loc,
        } => {
            let fp = file_path.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            let out = output.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            let src = source.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            let dst = destination.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            match action {
                FileAction::Read => {
                    let var = variable.as_deref().unwrap_or("__file_content").to_lowercase();
                    w.writeln(
                        &format!("${} = \\Cf\\file_read({});", var, fp.unwrap_or_default()),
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
                FileAction::Upload => {
                    // Multipart HTTP → $_FILES; helper lives in \Cf\ (not a CF-named API).
                    let ff = filefield
                        .as_deref()
                        .unwrap_or("file")
                        .replace('\'', "\\'");
                    let nc = nameconflict
                        .as_deref()
                        .unwrap_or("error")
                        .to_lowercase()
                        .replace('\'', "\\'");
                    let acc = accept
                        .as_ref()
                        .map(|e| expr_gen::emit_expr(e, file, diag))
                        .unwrap_or_else(|| "null".to_string());
                    let call = format!(
                        "\\Cf\\file_upload('{}', {}, '{}', {})",
                        ff,
                        dst.unwrap_or_else(|| "''".to_string()),
                        nc,
                        acc
                    );
                    let result_var = result
                        .as_deref()
                        .or(variable.as_deref())
                        .unwrap_or("cffile")
                        .to_lowercase();
                    w.writeln(&format!("${} = {};", result_var, call), Some(loc));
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
                    let var = name.as_deref().unwrap_or("__dir_list").to_lowercase();
                    let filt = filter
                        .as_ref()
                        .map(|e| expr_gen::emit_expr(e, file, diag))
                        .unwrap_or_else(|| "''".to_string());
                    let rec = if *recurse { "true" } else { "false" };
                    w.writeln(
                        &format!(
                            "${} = \\Cf\\directory_list({}, {}, 'query', {});",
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
            w.writeln("ob_start();", Some(loc));
            emit_template_nodes(body, w, file, diag, loc);
            w.writeln("$__cf_mail_body = ob_get_clean();", None);
            w.writeln(
                &format!(
                    "\\Cf\\Mail::send([{}], $__cf_mail_body, [{}]);",
                    opts.join(", "),
                    param_parts.join(", ")
                ),
                None,
            );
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
            w.writeln("ob_flush(); flush();", Some(loc));
        }

        Statement::Header { name: hname, value, status_code, loc, .. } => {
            if let Some(sc) = status_code {
                let scv = expr_gen::emit_expr(sc, file, diag);
                w.writeln(&format!("http_response_code({});", scv), Some(loc));
            }
            if let (Some(n), Some(v)) = (hname, value) {
                let vv = expr_gen::emit_expr(v, file, diag);
                w.writeln(&format!("header('{}: ' . {});", n, vv), Some(loc));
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
            parts.push(format!("'reset' => {}", if *reset { "true" } else { "false" }));
            parts.push(format!(
                "'deletefile' => {}",
                if *delete_file { "true" } else { "false" }
            ));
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

        Statement::Expr { expr, loc } => {
            // HTML literals lowered into statement bodies must still be emitted.
            if let Expression::StringLiteral { .. } = expr {
                let e = expr_gen::emit_expr(expr, file, diag);
                w.writeln(&format!("echo {};", e), Some(loc));
            } else if let Expression::FunctionCall { name, args, .. } = expr {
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

        Statement::SaveContent { variable, body, loc } => {
            w.writeln("ob_start();", Some(loc));
            emit_template_nodes(body, w, file, diag, loc);
            // Capture into a temp, then assign through normal Set paths so
            // `request.x` / `local.y` / dotted targets stay valid PHP.
            w.writeln("$__cf_sc = ob_get_clean();", Some(loc));
            let target_expr = savecontent_target_expr(variable, loc);
            emit_statement(
                &Statement::Set {
                    target: target_expr,
                    value: Expression::Variable {
                        scope: None,
                        name: "__cf_sc".to_string(),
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
                    emit_template_nodes(body, w, file, diag, loc);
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
            let result_var = result
                .as_deref()
                .or(name.as_deref())
                .unwrap_or("cfftp")
                .to_lowercase();
            w.writeln(&format!("${} = {};", result_var, call), Some(loc));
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
                let var = name.as_deref().unwrap_or("cfldap").to_lowercase();
                w.writeln(&format!("${} = {};", var, call), Some(loc));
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
                    Expression::StringLiteral { value, .. } => Some(value.to_lowercase()),
                    _ => None,
                });
            let call = format!("\\Cf\\Image::run('{}', {})", act, attrs_php);
            if let Some(v) = name_var {
                if matches!(act.as_str(), "info" | "read" | "captcha") {
                    w.writeln(&format!("${} = {};", v, call), Some(loc));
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
                    Expression::StringLiteral { value, .. } => Some(value.to_lowercase()),
                    _ => None,
                });
            let query_var = attrs
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case("query"))
                .and_then(|(_, e)| match e {
                    Expression::StringLiteral { value, .. } => Some(value.to_lowercase()),
                    _ => None,
                });
            let call = format!("\\Cf\\Feed::run('{}', {})", act, attrs_php);
            match (name_var, query_var) {
                (Some(n), Some(q)) => {
                    w.writeln(&format!("$__cf_feed = {};", call), Some(loc));
                    w.writeln(
                        &format!("${} = $__cf_feed['metadata'] ?? $__cf_feed;", n),
                        Some(loc),
                    );
                    w.writeln(
                        &format!("${} = $__cf_feed['query'] ?? $__cf_feed;", q),
                        Some(loc),
                    );
                }
                (Some(n), None) => w.writeln(&format!("${} = {};", n, call), Some(loc)),
                (None, Some(q)) => w.writeln(&format!("${} = {};", q, call), Some(loc)),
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
            let path = expr_gen::emit_expr(template, file, diag);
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
                        "$__cf_m_{} = \\Cf\\module_begin({}, {}, {}, true);",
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
                        "\\Cf\\run_module({}, {}, {}, false, '');",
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
            let comp = component.as_ref().map(|c| expr_gen::emit_expr(c, file, diag));
            let col = arg_collection.as_ref().map(|a| expr_gen::emit_expr(a, file, diag));
            let named: Vec<String> = named_args
                .iter()
                .map(|(n, v)| {
                    format!(
                        "'{}' => {}",
                        n.to_lowercase().replace('\\', "\\\\").replace('\'', "\\'"),
                        expr_gen::emit_expr(v, file, diag)
                    )
                })
                .collect();
            let args_arr = match (&col, named.is_empty()) {
                (Some(c), true) => format!("\\Cf\\arg_collection({})", c),
                (Some(c), false) => format!(
                    "\\array_merge(\\Cf\\arg_collection({}), [{}])",
                    c,
                    named.join(", ")
                ),
                (None, _) => format!("[{}]", named.join(", ")),
            };
            let mname = method.replace('\\', "\\\\").replace('\'', "\\'");
            let call = match &comp {
                Some(c) => format!("\\Cf\\invoke_method({}, '{}', {})", c, mname, args_arr),
                None if emit_ctx::in_class() => {
                    format!("$this->{}(...{})", method, args_arr)
                }
                None => format!("{}(...{})", method, args_arr),
            };
            if let Some(rv) = return_var {
                let lower = rv.to_lowercase();
                w.writeln(&format!("${} = {};", lower, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }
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
        let lower = rv.to_lowercase();
        w.writeln(&format!("${} = {};", lower, call), Some(loc));
    } else {
        w.writeln(&format!("{};", call), Some(loc));
    }
}

fn emit_cf_output_query(
    query_name: &str,
    group: Option<&str>,
    start_row: Option<&Expression>,
    max_rows: Option<&Expression>,
    body: &[TemplateNode],
    w: &mut PhpWriter,
    file: &str,
    diag: &mut DiagnosticCollector,
    loc: &SourceLocation,
) {
    let qn = query_name.to_lowercase();
    let qvar = format!("${}", qn);
    let start = start_row
        .map(|e| expr_gen::emit_expr(e, file, diag))
        .unwrap_or_else(|| "1".to_string());
    let max = max_rows
        .map(|e| expr_gen::emit_expr(e, file, diag))
        .unwrap_or_else(|| "-1".to_string());
    w.writeln(&format!("$__cf_q_start = max(1, (int)({}));", start), Some(loc));
    w.writeln(&format!("$__cf_q_max = (int)({});", max), Some(loc));
    w.writeln("$__cf_q_emitted = 0;", None);
    if let Some(g) = group {
        let g_esc = g.replace('\\', "\\\\").replace('\'', "\\'");
        w.writeln(
            &format!("$__cf_q_group_key = '{}'; $__cf_q_prev_group = null; $__cf_q_have_prev = false;", g_esc),
            None,
        );
    }
    w.writeln(
        &format!(
            "foreach (({q}['data'] ?? []) as $__cf_qi => $__cf_q_row) {{",
            q = qvar
        ),
        None,
    );
    w.indent();
    w.writeln("$__cf_row = $__cf_qi + 1;", None);
    w.writeln("if ($__cf_row < $__cf_q_start) continue;", None);
    w.writeln("if ($__cf_q_max >= 0 && $__cf_q_emitted >= $__cf_q_max) break;", None);
    if group.is_some() {
        w.writeln(
            &format!(
                "$__cf_gval = $__cf_q_row[\\strtolower($__cf_q_group_key)] ?? null; if ($__cf_q_have_prev && \\Cf\\Value::equals($__cf_gval, $__cf_q_prev_group)) {{ continue; }} $__cf_q_prev_group = $__cf_gval; $__cf_q_have_prev = true;"
            ),
            None,
        );
    }
    w.writeln(&format!("{q}['currentrow'] = $__cf_row;", q = qvar), None);
    emit_template_nodes(body, w, file, diag, loc);
    w.writeln("$__cf_q_emitted++;", None);
    w.dedent();
    w.writeln("}", None);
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
                if let Statement::Expr { expr, loc } = stmt.as_ref() {
                    let e = expr_gen::emit_expr(expr, file, diag);
                    // CF renders booleans as "true"/"false"; bare PHP echo hides false.
                    w.writeln(&format!("echo {};", e), Some(loc));
                } else {
                    emit_statement(stmt, w, file, diag);
                }
            }
            TemplateNode::ScriptBlock { stmts, .. } => {
                for s in stmts { emit_statement(s, w, file, diag); }
            }
        }
    }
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
fn emit_loop_var_bind_expr(w: &mut PhpWriter, cf_name: &str, php_value: &str) {
    let lower = cf_name.to_lowercase();
    if let Some(rest) = lower.strip_prefix("local.") {
        w.writeln(&format!("$local['{}'] = {};", rest, php_value), None);
    } else if let Some(rest) = lower.strip_prefix("variables.") {
        if emit_ctx::in_class() {
            w.writeln(
                &format!("$this->{} = {};", emit_ctx::php_ident(rest), php_value),
                None,
            );
        } else {
            w.writeln(
                &format!("${} = {};", emit_ctx::php_ident(rest), php_value),
                None,
            );
        }
    } else if let Some(rest) = lower.strip_prefix("this.") {
        w.writeln(&format!("$this->{} = {};", rest, php_value), None);
    } else if php_value == format!("${}", lower) {
        // loop already iterates on `$name`
    } else {
        w.writeln(&format!("${} = {};", lower, php_value), None);
    }
}

fn emit_loop_var_bind(w: &mut PhpWriter, cf_name: &str, tmp: &str) {
    emit_loop_var_bind_expr(w, cf_name, &format!("${}", tmp));
}

/// PHP var that drives the loop: bare CF name as-is, else a unique short temp.
fn loop_driver_var(cf_name: &str) -> String {
    if is_bare_loop_var(cf_name) {
        bare_loop_var(cf_name)
    } else {
        emit_ctx::next_loop_tmp("item")
    }
}

fn emit_loop(kind: &LoopKind, body: &[Statement], loc: &SourceLocation, w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector) {
    match kind {
        LoopKind::Index { var, from, to, step } => {
            let f = expr_gen::emit_expr(from, file, diag);
            let t = expr_gen::emit_expr(to, file, diag);
            let s = step
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "1".to_string());
            // Bare `index="outer"` → `for ($outer = …)` (1:1 with PHP). Dotted binders get a temp.
            let driver = loop_driver_var(var);
            w.writeln(
                &format!(
                    "for (${0} = (float)({1}); (((float)({3}) < 0) ? ${0} >= (float)({2}) : ${0} <= (float)({2})); ${0} += (float)({3})) {{",
                    driver, f, t, s
                ),
                Some(loc),
            );
            emit_loop_var_bind(w, var, &driver);
        }
        LoopKind::List { var, list, delim } => {
            let l = expr_gen::emit_expr(list, file, diag);
            let d = delim
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "\",\"".to_string());
            let driver = loop_driver_var(var);
            w.writeln(
                &format!("foreach (\\Cf\\list_items({}, {}) as ${}) {{", l, d, driver),
                Some(loc),
            );
            emit_loop_var_bind(w, var, &driver);
        }
        LoopKind::Array {
            var,
            index_var,
            array,
        } => {
            let a = expr_gen::emit_expr(array, file, diag);
            let driver = loop_driver_var(var);
            if let Some(iv) = index_var {
                // PHP foreach key is 0-based; CF loop `index` is 1-based. Bind separately
                // so `arr[idx]` → Access::get (n-1) stays correct. Literals still fold.
                let i = emit_ctx::next_loop_tmp("i");
                w.writeln(
                    &format!("foreach ({} as ${} => ${}) {{", a, i, driver),
                    Some(loc),
                );
                emit_loop_var_bind(w, var, &driver);
                emit_loop_var_bind_expr(w, iv, &format!("${} + 1", i));
            } else {
                // Values only — plain PHP foreach.
                w.writeln(
                    &format!("foreach ({} as ${}) {{", a, driver),
                    Some(loc),
                );
                emit_loop_var_bind(w, var, &driver);
            }
        }
        LoopKind::Collection { item, collection } => {
            let c = expr_gen::emit_expr(collection, file, diag);
            let driver = loop_driver_var(item);
            // CF `for (x in c)`: list values, struct keys — see \\Cf\\for_in.
            w.writeln(
                &format!("foreach (\\Cf\\for_in({}) as ${}) {{", c, driver),
                Some(loc),
            );
            emit_loop_var_bind(w, item, &driver);
        }
        LoopKind::Query {
            query_name,
            start_row,
            end_row,
        } => {
            let qn = query_name.to_lowercase();
            let qvar = format!("${}", qn);
            let start = start_row
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "1".to_string());
            let end = end_row
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag));
            w.writeln(
                &format!(
                    "foreach (({q}['data'] ?? []) as $__cf_qi => $row) {{ $__cf_row = $__cf_qi + 1; if ($__cf_row < (int)({start})) continue;{end_check} {q}['currentrow'] = $__cf_row; extract($row, EXTR_OVERWRITE);",
                    q = qvar,
                    start = start,
                    end_check = end
                        .map(|e| format!(" if ($__cf_row > (int)({})) break;", e))
                        .unwrap_or_default(),
                ),
                Some(loc),
            );
        }
        LoopKind::Condition { cond } => {
            let c = expr_gen::emit_expr(cond, file, diag);
            w.writeln(&format!("while ({}) {{", c), Some(loc));
        }
        LoopKind::ScriptFor { var, init, cond, step_value } => {
            let i = expr_gen::emit_expr(init, file, diag);
            let c = expr_gen::emit_expr(cond, file, diag);
            let sv = expr_gen::emit_expr(step_value, file, diag);
            let driver = loop_driver_var(var);
            w.writeln(
                &format!(
                    "for (${0} = {1}; {2}; ${0} = {3}) {{",
                    driver, i, c, sv
                ),
                Some(loc),
            );
            emit_loop_var_bind(w, var, &driver);
        }
        LoopKind::DoWhile { cond } => {
            let c = expr_gen::emit_expr(cond, file, diag);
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
    let result_var = result.map(|r| r.to_lowercase());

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
            emit_template_nodes(body, w, file, diag, loc);
            w.dedent();
            w.writeln("});", None);
            if let Some(v) = result_var {
                w.writeln(&format!("${} = $__cf_pdf;", v), None);
            }
        }
        "Pdf" => {
            let call = format!(
                "\\Cf\\Pdf::run('{}', {})",
                if act.is_empty() { "write" } else { act.as_str() },
                attrs_php
            );
            if let Some(v) = result_var {
                w.writeln(&format!("${} = {};", v, call), Some(loc));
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
            emit_template_nodes(body, w, file, diag, loc);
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
                w.writeln(&format!("${} = {};", v, call), Some(loc));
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
                w.writeln(&format!("${} = {};", v, call), Some(loc));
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
                w.writeln(&format!("${} = {};", v, call), Some(loc));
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
                w.writeln(&format!("${} = {};", v, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }
        _ => {
            let call = format!("\\Cf\\{}::run('{}', {})", cls, act, attrs_php);
            if let Some(v) = result_var {
                w.writeln(&format!("${} = {};", v, call), Some(loc));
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

pub fn emit_typed_default_pub(
    default: &Expression,
    type_hint: Option<&str>,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    emit_typed_default(default, type_hint, file, diag)
}

/// CF query `name="variables.internal.iplog"` / `name="find"` → PHP lvalue.
fn query_result_lvalue(
    name: &str,
    file: &str,
    loc: &crate::ast::nodes::SourceLocation,
    diag: &mut DiagnosticCollector,
) -> String {
    if !name.contains('.') {
        return format!("${}", emit_ctx::php_ident(name));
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
    let parts: Vec<&str> = name.split('.').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return format!("${}", emit_ctx::php_ident(name));
    }
    if parts.len() == 1 {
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
            (format!("$arguments['{}']", key.to_lowercase()), 2)
        }
    } else if is_cf_scope(root) {
        (
            crate::codegen::scope_map::map_scope(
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
            crate::codegen::scope_map::map_scope(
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

    // Resolve into `$__p` so type/min/max checks share one expression.
    if let Some(ne) = name_expr {
        let ne_php = expr_gen::emit_expr(ne, file, diag);
        w.writeln(
            &format!("$param = strtolower((string){});", ne_php),
            Some(loc),
        );
        if required && default.is_none() {
            w.writeln(
                "if (!isset(${$param})) { throw new \\Cf\\ExpressionException('Parameter is required.'); }",
                None,
            );
        } else if default.is_some() {
            w.writeln(
                &format!("if (!isset(${{$param}})) {{ ${{$param}} = {}; }}", dv),
                None,
            );
        }
        w.writeln("$__p = ${$param} ?? null;", None);
    } else {
        // `arguments.rc.startrow` / `rc.startrow` / `session.x` → real PHP lvalue.
        let target = cfparam_target(name, file, loc, diag);
        if required && default.is_none() {
            w.writeln(
                &format!(
                    "if (!isset({0})) {{ throw new \\Cf\\ExpressionException('Parameter is required.'); }}",
                    target
                ),
                Some(loc),
            );
        } else if default.is_some() {
            w.writeln(
                &format!("if (!isset({0})) {{ {0} = {1}; }}", target, dv),
                Some(loc),
            );
        }
        if !th.is_empty() || min_php.is_some() || max_php.is_some() {
            w.writeln(&format!("$__p = {};", target), None);
        }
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
            .unwrap_or_else(|| "identity".into());
        let strategy = match gen.as_str() {
            "assigned" | "assignedgenerator" => "NONE",
            "uuid" | "guid" | "uuidgenerator" => "CUSTOM",
            "sequence" | "sequencegenerator" => "SEQUENCE",
            _ => "IDENTITY",
        };
        if strategy != "CUSTOM" {
            w.writeln(
                &format!(
                    "#[\\Doctrine\\ORM\\Mapping\\GeneratedValue(strategy: '{}')]",
                    strategy
                ),
                None,
            );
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
        let mapped_by = extra
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("mappedby"))
            .map(|(_, v)| v.as_str());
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
        let mut args = format!("targetEntity: {}", target);
        if let Some(m) = mapped_by {
            args.push_str(&format!(", mappedBy: '{}'", m.replace('\'', "\\'")));
        }
        if let Some(m) = inversed_by {
            args.push_str(&format!(", inversedBy: '{}'", m.replace('\'', "\\'")));
        }
        w.writeln(
            &format!("#[\\Doctrine\\ORM\\Mapping\\{}({})]", attr, args),
            Some(&p.loc),
        );
        if let Some(jc) = extra
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("joincolumn") || k.eq_ignore_ascii_case("fkcolumn"))
            .map(|(_, v)| v.as_str())
        {
            w.writeln(
                &format!(
                    "#[\\Doctrine\\ORM\\Mapping\\JoinColumn(name: '{}')]",
                    jc.replace('\'', "\\'")
                ),
                None,
            );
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
    if let Some(nn) = extra
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("notnull") || k.eq_ignore_ascii_case("nullable"))
    {
        let null_false = matches!(nn.1.to_lowercase().as_str(), "true" | "yes" | "1")
            && nn.0.eq_ignore_ascii_case("notnull")
            || matches!(nn.1.to_lowercase().as_str(), "false" | "no" | "0")
                && nn.0.eq_ignore_ascii_case("nullable");
        if null_false {
            col_args.push_str(", nullable: false");
        } else if nn.0.eq_ignore_ascii_case("nullable")
            && matches!(nn.1.to_lowercase().as_str(), "true" | "yes" | "1")
        {
            col_args.push_str(", nullable: true");
        }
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
    for p in properties {
        if p.name.is_empty() {
            continue;
        }
        let key = p.name.to_lowercase().replace('\\', "\\\\").replace('\'', "\\'");
        let field = &p.name;
        let want_get = (accessors || p.getter == Some(true)) && p.getter != Some(false);
        let want_set = (accessors || p.setter == Some(true)) && p.setter != Some(false);
        let base = ucfirst(&p.name);
        if want_get {
            let fname = format!("get{}", base);
            if !user_fns.contains(&fname.to_lowercase()) {
                w.blank_line();
                w.writeln(&format!("public function {}() {{", fname), Some(&p.loc));
                w.indent();
                w.writeln(&format!("return $this->{};", field), None);
                w.dedent();
                w.writeln("}", None);
            }
        }
        if want_set {
            let fname = format!("set{}", base);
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
        // Arrays/structs are ArrayObject — no PHP array type hint.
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

/// Replace .cfm or .cfc extension with .php.
fn replace_cfm_extension(path: &str) -> String {
    let lower = path.to_lowercase();
    if !(lower.ends_with(".cfm") || lower.ends_with(".cfc")) {
        return path.to_string();
    }
    // Prefer convert-time map (handles Foo.cfm → Foo.page.php when Foo.cfc exists).
    if let Some(mapped) = emit_ctx::lookup_include(path) {
        if let Some(file) = Path::new(&mapped).file_name() {
            let norm = path.replace('\\', "/");
            if let Some((prefix, _)) = norm.rsplit_once('/') {
                return format!("{}/{}", prefix, file.to_string_lossy());
            }
            return file.to_string_lossy().into_owned();
        }
        return mapped;
    }
    format!("{}.php", &path[..path.len() - 4])
}

/// Strip CF mapping aliases that mean "app root" (Masa `/muraWRM` → basedir).
fn strip_app_root_alias(rel: &str) -> String {
    let mut out = rel.replace('\\', "/");
    for prefix in ["murawrm/", "mura/", "lucee/", "cfusion/"] {
        let lower = out.to_lowercase();
        if let Some(rest) = lower.strip_prefix(prefix) {
            out = out[out.len() - rest.len()..].to_string();
            break;
        }
    }
    out
}

/// Resolve a CF include string to the converted PHP relative path using the
/// in-memory convert map (never written to disk). Prefers the actual output
/// path for this convert (`core/mura/dbUpdates/5.0.408.php`), not a basename guess.
fn resolve_include_php_rel(cf_path: &str, from_file: &str) -> (String, bool) {
    let norm = cf_path.replace('\\', "/");
    let from_root = norm.starts_with("../")
        || norm.starts_with('/')
        || norm.starts_with('\\');

    let mut rel = if norm.starts_with("../") {
        let mut s = norm.as_str();
        while let Some(rest) = s.strip_prefix("../") {
            s = rest;
        }
        while let Some(rest) = s.strip_prefix("./") {
            s = rest;
        }
        s.to_string()
    } else if norm.starts_with('/') || norm.starts_with('\\') {
        norm.trim_start_matches(['/', '\\']).to_string()
    } else {
        norm.clone()
    };
    rel = strip_app_root_alias(&rel);

    // Same-folder / relative: join with the including CF file's directory so
    // `include "5.0.408.cfm"` inside dbUpdates resolves to the real output path.
    let from_dir = {
        let f = from_file.replace('\\', "/");
        match f.rfind('/') {
            Some(i) => f[..i].to_string(),
            None => String::new(),
        }
    };
    let joined = if !from_root && !rel.contains('/') && !from_dir.is_empty() {
        format!("{}/{}", from_dir, rel)
    } else if !from_root && !rel.starts_with('/') && !from_dir.is_empty() && !rel.starts_with("..") {
        // relative path with subdirs from current file
        let mut base = from_dir.clone();
        let mut rest = rel.as_str();
        while let Some(r) = rest.strip_prefix("../") {
            if let Some(slash) = base.rfind('/') {
                base = base[..slash].to_string();
            } else {
                base.clear();
            }
            rest = r;
        }
        if base.is_empty() {
            rest.to_string()
        } else {
            format!("{}/{}", base, rest)
        }
    } else {
        rel.clone()
    };

    let php = emit_ctx::lookup_include(&joined)
        .or_else(|| emit_ctx::lookup_include(&rel))
        .or_else(|| emit_ctx::lookup_include(cf_path))
        .map(|m| strip_app_root_alias(&m.replace('\\', "/")))
        .unwrap_or_else(|| {
            // Prefer the path joined to the including file's folder so
            // `include "onApplicationStart_include.cfm"` stays under core/appcfc/.
            let candidate = if joined != rel { &joined } else { &rel };
            replace_cfm_extension(candidate)
        });

    // Drop absolute/source-root prefixes so PHUSION_APP joins cleanly.
    let php = {
        let mut p = php.replace('\\', "/");
        if let Some(root) = emit_ctx::source_root() {
            let root_s = root.to_string_lossy().replace('\\', "/");
            if let Some(rest) = p
                .strip_prefix(&(root_s.trim_end_matches('/').to_string() + "/"))
                .or_else(|| {
                    let canon = std::fs::canonicalize(&root).ok()?;
                    let c = canon.to_string_lossy().replace('\\', "/");
                    p.strip_prefix(&(c.trim_end_matches('/').to_string() + "/"))
                        .map(|s| s)
                })
            {
                p = rest.to_string();
            }
        }
        // Also strip a leading abs path that ends with a known app marker.
        for marker in ["/core/", "/admin/", "/config/", "/modules/", "/sites/", "/themes/"] {
            if let Some(i) = p.rfind(marker) {
                // keep from marker's folder name (skip leading slash of marker)
                p = p[i + 1..].to_string();
                break;
            }
        }
        p
    };

    // Same-folder includes → `__DIR__.'/file.php'` when the including CF file and
    // the target share a directory basename path under the app.
    let use_dir = !from_root && {
        let php_n = php.replace('\\', "/");
        let php_dir = php_n.rfind('/').map(|i| &php_n[..i]).unwrap_or("");
        let from_rel = if let Some(root) = emit_ctx::source_root() {
            let root_s = root.to_string_lossy().replace('\\', "/");
            from_dir
                .strip_prefix(&(root_s.trim_end_matches('/').to_string() + "/"))
                .unwrap_or(from_dir.as_str())
                .to_string()
        } else {
            from_dir.clone()
        };
        !from_rel.is_empty() && php_dir.eq_ignore_ascii_case(&from_rel)
    };

    if use_dir {
        let base = Path::new(&php)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| replace_cfm_extension(&rel));
        (base, true)
    } else {
        (php, false)
    }
}

/// Static CF include path → plain PHP include argument with the *actual* converted path.
///
/// App-root → `PHUSION_APP.'/core/….php'`. Same-folder → `__DIR__.'/foo.php'`.
/// Never `mapped_include`, never a runtime include map.
fn emit_static_include_arg(cf_path: &str, from_file: &str) -> String {
    let (php, same_dir) = resolve_include_php_rel(cf_path, from_file);
    let esc = php.replace('\'', "\\'");
    if same_dir {
        format!("__DIR__ . '/{}'", esc)
    } else {
        format!("PHUSION_APP . '/{}'", esc)
    }
}

fn emit_cf_query(
    name: Option<&str>,
    datasource: Option<&Expression>,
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
    let result_name = name.or(result).unwrap_or("__query_result");
    let result_lvalue = query_result_lvalue(result_name, file, loc, diag);
    // Bare PHP ident for legacy `${}` sites that still need a simple name (HQL/array coerce).
    let result_var = if result_name.contains('.') {
        "__query_result".to_string()
    } else {
        emit_ctx::php_ident(result_name)
    };
    let result_struct = result.map(|s| s.to_lowercase());

    // Build SQL + binding descriptors for \\Cf\\sql_run.
    let mut sql_chunks: Vec<String> = Vec::new();
    let mut bind_chunks: Vec<String> = Vec::new();
    for node in body {
        match node {
            QueryBodyNode::SqlLiteral(s) => {
                let t = s.trim();
                if !t.is_empty() {
                    sql_chunks.push(format!("'{}'", t.replace('\\', "\\\\").replace('\'', "\\'")));
                }
            }
            QueryBodyNode::QueryParam(p) => {
                let val = expr_gen::emit_expr(&p.value, file, diag);
                let sep = p
                    .separator
                    .as_deref()
                    .unwrap_or(",")
                    .replace('\\', "\\\\")
                    .replace('\'', "\\'");
                let null_lit = if p.null { "true" } else { "false" };
                let list_lit = if p.list { "true" } else { "false" };
                let _ = (&p.max_length, &p.scale); // accepted attrs; PDO bind does not enforce
                bind_chunks.push(format!(
                    "['v'=>{},'t'=>'{}','null'=>{},'list'=>{},'sep'=>'{}']",
                    val,
                    p.cf_sql_type.replace('\'', "\\'"),
                    null_lit,
                    list_lit,
                    sep
                ));
                sql_chunks.push("'__CF_PARAM__'".to_string());
            }
        }
    }
    let sql_expr = if sql_chunks.is_empty() {
        "''".to_string()
    } else {
        format!("implode(' ', [{}])", sql_chunks.join(", "))
    };
    let binds_expr = format!("[{}]", bind_chunks.join(", "));
    let max_e = max_rows
        .map(|e| expr_gen::emit_expr(e, file, diag))
        .unwrap_or_else(|| "-1".to_string());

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
                "$__cf_q = \\Cf\\qoq({}, {}, {}); $meta = $__cf_q[1] ?? null; {} = $__cf_q[0];",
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

/// Emit `} catch (\Throwable $e) { … }` using real PHP — no `$__cf_ex_*`, no `if (false)`.
///
/// - Single `catch (any …)` → plain catch body.
/// - Typed catches → `if (Exception::isType($e, …))` / `elseif` chain; unmatched rethrows.
/// - When the CF catch variable is `e`, the Throwable is `$exception` so `$e` can hold the
///   CF exception info struct (and `rethrow` still throws `$exception`).
fn emit_try_catches(
    catches: &[CatchClause],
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

    // Prefer `$e`; use `$exception` when a catch variable is also named `e`.
    let needs_exception_alias = ordered.iter().any(|c| c.var_name.eq_ignore_ascii_case("e"));
    let throwable = if needs_exception_alias {
        "$exception"
    } else {
        "$e"
    };

    w.writeln(
        &format!("}} catch (\\Throwable {}) {{", throwable),
        None,
    );
    w.indent();

    emit_ctx::with_catch_throwable(throwable, || {
        if only_any {
            emit_catch_binding(ordered[0], throwable, w);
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
            emit_catch_binding(c, throwable, w);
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
    });

    w.dedent();
}

fn emit_catch_binding(c: &CatchClause, throwable: &str, w: &mut PhpWriter) {
    let v = c.var_name.to_lowercase();
    if v == "cfcatch" {
        w.writeln(
            &format!("$cfcatch = \\Cf\\Exception::info({});", throwable),
            None,
        );
    } else if v == "e" && throwable == "$exception" {
        w.writeln(
            &format!("$e = \\Cf\\Exception::info({});", throwable),
            None,
        );
        w.writeln("$cfcatch = $e;", None);
    } else if v == "e" {
        // Throwable is already `$e` — CF info lives on `$cfcatch` only.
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

/// Emit the base of a nested FieldAccess assignment as a normal PHP lvalue chain.
fn emit_ensure_lvalue_base(
    expr: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    match expr {
        Expression::FieldAccess { object, field, .. } => {
            let parent = emit_ensure_lvalue_base(object, file, diag);
            let key = emit_ctx::php_struct_key(field);
            let esc = key.replace('\\', "\\\\").replace('\'', "\\'");
            if parent == "$this" {
                format!("$this->{}", emit_ctx::php_ident(field))
            } else {
                format!("{}['{}']", parent, esc)
            }
        }
        other => expr_gen::emit_lvalue_expr(other, file, diag),
    }
}

/// Assign through `var.field` / `var[i].field` using `\\Cf\\Access::setProperty` / `\\Cf\\Access::set`
/// so case-insensitive and case-sensitive structs both behave correctly.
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
    let mut base = crate::codegen::scope_map::map_scope(
        scope_str,
        name,
        file,
        vloc.start_line,
        vloc.start_col,
        diag,
    );
    if scope.is_none() && name.eq_ignore_ascii_case("arguments") {
        base = "$arguments".to_string();
    }

    // `q.col[row] = v` — Field then Index as the last two segments.
    if path.len() >= 2 {
        if let (PathSegment::Field(f), PathSegment::Index(i)) =
            (&path[path.len() - 2], &path[path.len() - 1])
        {
            let mut parent = base.clone();
            let this_root = parent == "$this";
            for (si, seg) in path.iter().take(path.len() - 2).enumerate() {
                match seg {
                    PathSegment::Field(ff) => {
                        let esc = ff.replace('\\', "\\\\").replace('\'', "\\'");
                        if (this_root && si == 0) || parent == "$this" {
                            parent = format!("$this->{}", ff.to_lowercase());
                        } else {
                            parent = format!("{}['{}']", parent, esc);
                        }
                    }
                    PathSegment::Index(ii) => {
                        parent = expr_gen::emit_index_lvalue(&parent, ii, file, diag);
                    }
                }
            }
            let row = if let Some(zero) = expr_gen::fold_cf_list_index(i) {
                (zero + 1).to_string()
            } else {
                expr_gen::emit_expr(i, file, diag)
            };
            w.writeln(
                &format!(
                    "\\Cf\\Access::setColumnAt({}, '{}', {}, {});",
                    parent,
                    f.replace('\\', "\\\\").replace('\'', "\\'"),
                    row,
                    value_php
                ),
                Some(loc),
            );
            return;
        }
    }

    // Navigate to parent of the last segment with normal PHP offsets / properties.
    let last = path.len() - 1;
    let mut parent = base;
    // First field on `$this` is a real property; deeper path is struct keys.
    let this_root = parent == "$this";
    for (si, seg) in path.iter().take(last).enumerate() {
        match seg {
            PathSegment::Field(f) => {
                let key = emit_ctx::php_struct_key(f);
                let esc = key.replace('\\', "\\\\").replace('\'', "\\'");
                if (this_root && si == 0) || parent == "$this" {
                    parent = format!("$this->{}", emit_ctx::php_ident(f));
                } else {
                    parent = format!("{}['{}']", parent, esc);
                }
            }
            PathSegment::Index(i) => {
                parent = expr_gen::emit_index_lvalue(&parent, i, file, diag);
            }
        }
    }

    match &path[last] {
        PathSegment::Field(f) => {
            let key = emit_ctx::php_struct_key(f);
            let esc = key.replace('\\', "\\\\").replace('\'', "\\'");
            if parent == "$this" {
                w.writeln(
                    &format!("$this->{} = {};", emit_ctx::php_ident(f), value_php),
                    Some(loc),
                );
            } else {
                w.writeln(
                    &format!("{}['{}'] = {};", parent, esc, value_php),
                    Some(loc),
                );
            }
        }
        PathSegment::Index(i) => {
            let slot = expr_gen::emit_index_lvalue(&parent, i, file, diag);
            w.writeln(&format!("{} = {};", slot, value_php), Some(loc));
        }
    }
}
