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
            let v = expr_gen::emit_expr(value, file, diag);
            // Mirror unscoped ↔ variables scope so structKeyExists(variables, ...) and
            // case-insensitive bare names agree (CF page-variable semantics).
            match target {
                Expression::Variable {
                    scope,
                    name,
                    path,
                    ..
                } if path.is_empty() => {
                    let lower = name.to_lowercase();
                    match scope.as_deref() {
                        None | Some("") => {
                            // Complex CF values (arrays/structs) are reference-like; rebind when RHS is a var.
                            if let Expression::Variable {
                                scope: rhs_scope,
                                name: rhs_name,
                                path: rhs_path,
                                ..
                            } = value
                            {
                                if rhs_path.is_empty()
                                    && matches!(
                                        rhs_scope.as_deref(),
                                        None | Some("") | Some("variables") | Some("local")
                                    )
                                {
                                    if let Some(php_name) = emit_ctx::lookup_udf(rhs_name) {
                                        // `action = greet` — bind a callable, not an undefined $greet.
                                        w.writeln(
                                            &format!(
                                                "${} = \\Closure::fromCallable('{}');",
                                                lower, php_name
                                            ),
                                            Some(loc),
                                        );
                                    } else {
                                        let rlower = rhs_name.to_lowercase();
                                        w.writeln(&format!("${} = ${};", lower, rlower), Some(loc));
                                        // Arrays/structs are reference-like; Closures must stay by-value
                                        // so `old=f; f=new` does not alias.
                                        w.writeln(
                                            &format!(
                                                "if ((is_array(${0}) || (is_object(${0}) && !(${0} instanceof \\Closure) && !is_callable(${0}))) ) {{ ${1} = &${0}; }}",
                                                rlower, lower
                                            ),
                                            None,
                                        );
                                    }
                                } else {
                                    w.writeln(&format!("${} = {};", lower, v), Some(loc));
                                }
                            } else {
                                w.writeln(&format!("${} = {};", lower, v), Some(loc));
                            }
                            w.writeln(
                                &format!("$GLOBALS['variables']['{0}'] = &${0};", lower),
                                None,
                            );
                        }
                        Some(s) if s.eq_ignore_ascii_case("variables") => {
                            if emit_ctx::in_class() {
                                w.writeln(
                                    &format!("$this->variables['{}'] = {};", lower, v),
                                    Some(loc),
                                );
                            } else {
                                w.writeln(
                                    &format!("$GLOBALS['variables']['{}'] = {};", lower, v),
                                    Some(loc),
                                );
                                w.writeln(
                                    &format!("${0} = &$GLOBALS['variables']['{0}'];", lower),
                                    None,
                                );
                            }
                        }
                        Some(s) if s.eq_ignore_ascii_case("local") => {
                            // Keep bare `$name` aliased so unqualified reads resolve to local
                            // (CF: local shadows variables inside functions).
                            w.writeln(
                                &format!("$local['{}'] = {};", lower, v),
                                Some(loc),
                            );
                            w.writeln(
                                &format!("${0} = &$local['{0}'];", lower),
                                None,
                            );
                        }
                        Some(s) if s.eq_ignore_ascii_case("arguments") => {
                            w.writeln(
                                &format!("$arguments['{}'] = {};", lower, v),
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
                    let lower = name.to_lowercase();
                    w.writeln(
                        &format!("${0} = &$GLOBALS['variables']['{0}'];", lower),
                        None,
                    );
                }
                Expression::Variable { path, .. } if !path.is_empty() => {
                    emit_path_assignment(target, &v, w, file, diag, loc);
                }
                Expression::Subscript { base, index, .. } => {
                    // `variables[k] = v` must write the real page scope array (by reference),
                    // not a copy via Access::set($GLOBALS['variables'], …).
                    let variables_slot = match base.as_ref() {
                        Expression::Variable {
                            scope: None,
                            name,
                            path,
                            ..
                        } if path.is_empty() && name.eq_ignore_ascii_case("variables") => {
                            Some("$GLOBALS['variables']".to_string())
                        }
                        Expression::Variable {
                            scope: Some(s),
                            name,
                            path,
                            ..
                        } if path.is_empty()
                            && s.eq_ignore_ascii_case("variables")
                            && name.is_empty() =>
                        {
                            Some("$GLOBALS['variables']".to_string())
                        }
                        _ => None,
                    };
                    if let Some(bag) = variables_slot {
                        let i = expr_gen::emit_expr(index, file, diag);
                        w.writeln(
                            &format!("{} ??= [];", bag),
                            Some(loc),
                        );
                        w.writeln(
                            &format!(
                                "{}[\\strtolower((string)({}))] = {};",
                                bag, i, v
                            ),
                            None,
                        );
                        // Bare `$key` alias when the key is a literal identifier-like string.
                        if let Expression::StringLiteral { value, .. } = index.as_ref() {
                            let lower = value.to_lowercase();
                            if lower
                                .chars()
                                .next()
                                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                                && lower
                                    .chars()
                                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
                            {
                                w.writeln(
                                    &format!("${0} = &{1}['{0}'];", lower, bag),
                                    None,
                                );
                            }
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
                            let i = expr_gen::emit_expr(index, file, diag);
                            w.writeln(
                                &format!("\\Cf\\Access::set({}, {}, {});", b, i, v),
                                Some(loc),
                            );
                        }
                    } else {
                        // FunctionCall/Invoke/etc. cannot be PHP write slots — use Access::set.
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
                    // Intermediate parents auto-vivify structs (CF deep assignment).
                    let obj = emit_ensure_lvalue_base(object, file, diag);
                    // Preserve declared key spelling; \\Cf\\Access::setProperty applies case policy.
                    w.writeln(
                        &format!(
                            "\\Cf\\Access::setProperty({}, '{}', {});",
                            obj,
                            field.replace('\\', "\\\\").replace('\'', "\\'"),
                            v
                        ),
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
            w.writeln(&format!("if (\\Cf\\Value::asBool({})) {{", cond), Some(loc));
            w.indent();
            for s in consequent { emit_statement(s, w, file, diag); }
            w.dedent();
            for alt in alternates {
                let ac = expr_gen::emit_expr(&alt.condition, file, diag);
                w.writeln(&format!("}} elseif (\\Cf\\Value::asBool({})) {{", ac), None);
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
                // Optional CF returntype coercion/validation when set by FunctionDecl.
                w.writeln(&format!("$result = {};", pv), Some(loc));
                w.writeln(
                    "if (isset($returnType)) { return \\Cf\\coerce_return($result, $returnType); }",
                    None,
                );
                w.writeln("return $result;", None);
            } else {
                w.writeln("return;", Some(loc));
            }
        }

        Statement::FunctionDecl { name, access, return_type, output, args, body, loc, .. } => {
            let nested = !in_class && emit_ctx::in_function();
            let php_name = if in_class {
                name.clone()
            } else if nested {
                name.to_lowercase()
            } else {
                emit_ctx::register_udf(name)
            };
            let declared: Vec<String> = args.iter().map(|a| a.name.to_lowercase()).collect();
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
            // Declared formals for readability; `...$arguments` only for extras / the CF bag.
            // Class methods relax `required` formals to ArgOmit defaults: PHP forbids an
            // override/implementation from requiring more params than the parent/interface,
            // and the prologue still enforces CF `required` at runtime.
            let (sig, formals_map) = emit_udf_signature_ex(args, file, diag, in_class);
            if in_class {
                let vis = match access {
                    AccessModifier::Public | AccessModifier::Remote | AccessModifier::Package => "public",
                    // CF private methods are visible to child components, so emit protected;
                    // external access still goes through Access::property (public only).
                    AccessModifier::Private | AccessModifier::Protected => "protected",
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
            emit_udf_prologue(w, args, &formals_map, file, diag);
            let ret_coerce = return_type
                .as_deref()
                .map(|t| t.to_lowercase())
                .filter(|t| {
                    matches!(
                        t.as_str(),
                        "numeric" | "number" | "float" | "integer" | "int" | "boolean" | "bool"
                            | "struct" | "array" | "query"
                    )
                });
            if let Some(ref rc) = ret_coerce {
                w.writeln(&format!("$returnType = '{}';", rc), None);
            }
            if !*output {
                w.writeln("ob_start();", None);
                w.writeln("try {", None);
                w.indent();
            }
            emit_ctx::with_in_function(|| {
                for s in body {
                    emit_statement_ctx(s, w, file, diag, in_class);
                }
            });
            if !*output {
                w.dedent();
                w.writeln("} finally {", None);
                w.indent();
                w.writeln("ob_end_clean();", None);
                w.dedent();
                w.writeln("}", None);
            }
            w.dedent();
            if nested {
                w.writeln("};", None);
                w.writeln(
                    &format!("$GLOBALS['variables']['{0}'] = &${0};", php_name),
                    None,
                );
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
        } => {
            // CF component type name is the .cfc file stem; packages → App\{path}.
            let class_name = Path::new(file)
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| name.clone());
            // Namespace is emitted by generate() before runtime require (PHP rule).
            // Bare `extends="Greeter"` → same package as this CFC; dotted paths → App\….
            let ext = extends
                .as_deref()
                .map(|e| format!(" extends {}", emit_ctx::app_type_fqcn(e, file)))
                .unwrap_or_default();
            let imp = if implements.is_empty() {
                String::new()
            } else {
                let list: Vec<String> = implements
                    .iter()
                    .map(|i| emit_ctx::app_type_fqcn(i, file))
                    .collect();
                format!(" implements {}", list.join(", "))
            };
            w.writeln("#[\\AllowDynamicProperties]", None);
            w.writeln(
                &format!("class {}{}{} {{", class_name, ext, imp),
                Some(loc),
            );
            w.indent();
            w.writeln("/** @var array CF variables scope (instance-private) */", None);
            w.writeln("public $variables = [];", None);
            w.writeln(
                &format!(
                    "const __CF_META = {};",
                    php_single_quoted(&component_meta_json(
                        comp_display.as_deref(),
                        comp_hint.as_deref(),
                        properties,
                        functions,
                    ))
                ),
                None,
            );
            for p in properties {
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
            // CF stores cfproperty values in the variables scope; mirror defaults there.
            for p in properties.iter().filter(|p| p.default.is_some() && !p.name.is_empty()) {
                w.writeln(
                    &format!(
                        "$this->variables['{}'] = $this->{};",
                        p.name.to_lowercase().replace('\\', "\\\\").replace('\'', "\\'"),
                        p.name
                    ),
                    None,
                );
            }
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
        }

        Statement::InterfaceDecl { name, extends, functions, loc } => {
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
                    .map(|e| emit_ctx::app_type_fqcn(e, file))
                    .collect();
                format!(" extends {}", list.join(", "))
            };
            w.writeln(&format!("interface {}{} {{", iface_name, ext), Some(loc));
            w.indent();
            w.writeln(
                &format!(
                    "const __CF_META = {};",
                    php_single_quoted(&component_meta_json(None, None, &[], functions))
                ),
                None,
            );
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
            // Keep the raw Throwable in `$__cf_ex_*` so `rethrow` still works when the
            // CF catch variable is also named `e` (info() would otherwise overwrite `$e`).
            let ex_var = emit_ctx::next_loop_tmp("__cf_ex");
            w.writeln("try {", Some(loc));
            w.indent();
            for s in body {
                emit_statement(s, w, file, diag);
            }
            w.dedent();
            w.writeln(&format!("}} catch (\\Throwable ${}) {{", ex_var), None);
            w.indent();
            let (specifics, anys): (Vec<_>, Vec<_>) = catches
                .iter()
                .partition(|c| !c.cf_type.eq_ignore_ascii_case("any"));
            w.writeln("if (false) {", None);
            emit_ctx::with_catch_throwable(&format!("${}", ex_var), || {
                for c in specifics.into_iter().chain(anys.into_iter()) {
                    let v = c.var_name.to_lowercase();
                    if c.cf_type.eq_ignore_ascii_case("any") {
                        w.writeln("} elseif (true) {", None);
                    } else {
                        let ty = c.cf_type.replace('\\', "\\\\").replace('\'', "\\'");
                        w.writeln(
                            &format!(
                                "}} elseif (\\Cf\\Exception::isType(${}, '{}')) {{",
                                ex_var, ty
                            ),
                            None,
                        );
                    }
                    w.indent();
                    w.writeln(
                        &format!("${} = \\Cf\\Exception::info(${});", v, ex_var),
                        None,
                    );
                    if v != "cfcatch" {
                        w.writeln(&format!("$cfcatch = ${};", v), None);
                    }
                    for s in &c.body {
                        emit_statement(s, w, file, diag);
                    }
                    w.dedent();
                }
            });
            w.writeln("} else {", None);
            w.indent();
            w.writeln(&format!("throw ${};", ex_var), None);
            w.dedent();
            w.writeln("}", None);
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
                    "${} = \\Cf\\dbinfo(\\Cf\\Datasources::get({}), '{}', {}, {}, {}); $GLOBALS['variables']['{}'] = &${};",
                    var,
                    ds,
                    info_type.replace('\'', "\\'"),
                    table_e,
                    pattern_e,
                    dbname_e,
                    var,
                    var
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
            let path = expr_gen::emit_expr(template, file, diag);
            // Resolve then `include` here (not inside a helper) so the included
            // template shares this PHP scope — CF include semantics.
            let resolved = strip_string_quotes(&path)
                .filter(|p| !p.starts_with('/') && !p.contains(":\\") && !p.contains(":/"))
                .map(|p| replace_cfm_extension(p))
                .map(|p| format!("\\Cf\\resolve_include_php(__DIR__ . '/{}')", p))
                .unwrap_or_else(|| format!("\\Cf\\resolve_include_php({})", path));
            w.writeln(&format!("include {};", resolved), Some(loc));
        }

        Statement::Abort { status_code, message: _, loc } => {
            if let Some(sc) = status_code {
                let code = expr_gen::emit_expr(sc, file, diag);
                w.writeln(&format!("http_response_code({});", code), Some(loc));
            }
            w.writeln("exit();", Some(loc));
        }

        Statement::Location { url, loc, .. } => {
            let u = expr_gen::emit_expr(url, file, diag);
            w.writeln(&format!("header('Location: ' . {});", u), Some(loc));
            w.writeln("exit;", None);
        }

        Statement::Lock { name, scope, timeout: _, lock_type, body, loc } => {
            diag.warning(codes::W003, file, loc.start_line, loc.start_col,
                "cflock has no direct PHP equivalent; advisory comment emitted");
            let name_str = name.as_ref().map(|n| expr_gen::emit_expr(n, file, diag)).unwrap_or_default();
            let scope_str = scope.as_deref().unwrap_or("");
            w.writeln(&format!("// LOCK (scope: '{}', name: '{}', type: {}) {{", scope_str, name_str, lock_type), Some(loc));
            for s in body { emit_statement(s, w, file, diag); }
            w.writeln("// } END LOCK", None);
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
            w.writeln(&format!("$ch = curl_init({});", u), Some(loc));
            w.writeln("curl_setopt($ch, CURLOPT_RETURNTRANSFER, true);", None);
            if !method.is_empty() && method.to_uppercase() == "POST" {
                w.writeln("curl_setopt($ch, CURLOPT_POST, true);", None);
            }
            if let Some(t) = timeout {
                let tv = expr_gen::emit_expr(t, file, diag);
                w.writeln(&format!("curl_setopt($ch, CURLOPT_TIMEOUT, {});", tv), None);
            }
            if let (Some(u), Some(p)) = (username, password) {
                let uv = expr_gen::emit_expr(u, file, diag);
                let pv = expr_gen::emit_expr(p, file, diag);
                w.writeln(&format!("curl_setopt($ch, CURLOPT_USERPWD, {} . ':' . {});", uv, pv), None);
            }
            for param in params {
                let pv = expr_gen::emit_expr(&param.value, file, diag);
                match param.param_type.to_lowercase().as_str() {
                    "formfield" => w.writeln(&format!("curl_setopt($ch, CURLOPT_POSTFIELDS, {});", pv), None),
                    "header" => w.writeln(&format!("curl_setopt($ch, CURLOPT_HTTPHEADER, [{}]);", pv), None),
                    "cookie" => w.writeln(&format!("curl_setopt($ch, CURLOPT_COOKIE, {});", pv), None),
                    "body" => w.writeln(&format!("curl_setopt($ch, CURLOPT_POSTFIELDS, {});", pv), None),
                    "file" => w.writeln(&format!("curl_setopt($ch, CURLOPT_INFILE, fopen({}, 'r'));", pv), None),
                    _ => {}
                }
            }
            let result_var = result.as_deref().unwrap_or("__http_result");
            w.writeln(&format!("${} = curl_exec($ch);", result_var), None);
            w.writeln("curl_close($ch);", None);
        }

        Statement::File { action, file: file_path, output, source, destination, variable, filefield, nameconflict, loc } => {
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
                    w.writeln(
                        &format!("$GLOBALS['variables']['{0}'] = &${0};", var),
                        None,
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
                    let ff = filefield.as_deref().unwrap_or("file");
                    let nc = nameconflict.as_deref().unwrap_or("overwrite");
                    w.writeln(&format!("/* cffile upload: nameconflict={} */", nc), Some(loc));
                    w.writeln(
                        &format!(
                            "move_uploaded_file($_FILES['{}']['tmp_name'], {} . '/' . $_FILES['{}']['name']);",
                            ff,
                            dst.unwrap_or_default(),
                            ff
                        ),
                        None,
                    );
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
                    w.writeln(
                        &format!("$GLOBALS['variables']['{0}'] = &${0};", var),
                        None,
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

        Statement::Mail { to, from, subject, body, loc, .. } => {
            let _ = body; // body nodes: capture via output buffer when mail is fully wired
            let tv = expr_gen::emit_expr(to, file, diag);
            let sv = expr_gen::emit_expr(subject, file, diag);
            let fv = expr_gen::emit_expr(from, file, diag);
            w.writeln("/* cfmail — using PHP mail(); consider PHPMailer for production */", Some(loc));
            w.writeln(&format!("mail({}, {}, '', 'From: ' . {});", tv, sv, fv), None);
        }

        Statement::Dump { var, label, loc } => {
            let v = expr_gen::emit_expr(var, file, diag);
            if let Some(l) = label {
                let lv = expr_gen::emit_expr(l, file, diag);
                w.writeln(&format!("echo '<pre><strong>' . {} . '</strong>'; var_dump({}); echo '</pre>';", lv, v), Some(loc));
            } else {
                w.writeln(&format!("echo '<pre>'; var_dump({}); echo '</pre>';", v), Some(loc));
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

        Statement::Content { content_type, file: content_file, loc, .. } => {
            if let Some(ct) = content_type {
                let ctv = expr_gen::emit_expr(ct, file, diag);
                w.writeln(&format!("header('Content-Type: ' . {});", ctv), Some(loc));
            }
            if let Some(cf) = content_file {
                let cfv = expr_gen::emit_expr(cf, file, diag);
                w.writeln(&format!("readfile({});", cfv), None);
            }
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
                w.writeln(
                    "if (isset($GLOBALS['variables']) && \\is_array($GLOBALS['variables'])) { extract($GLOBALS['variables'], EXTR_OVERWRITE | EXTR_REFS); }",
                    None,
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
                        "if (\\Cf\\module_end($__cf_m_{}, $__cf_gen_{})) {{ if (isset($GLOBALS['variables']) && \\is_array($GLOBALS['variables'])) {{ extract($GLOBALS['variables'], EXTR_OVERWRITE | EXTR_REFS); }} goto __cf_loop_{}; }}",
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
            // New caller variables land in $GLOBALS['variables']; bring them into locals.
            w.writeln(
                "if (isset($GLOBALS['variables']) && \\is_array($GLOBALS['variables'])) { extract($GLOBALS['variables'], EXTR_OVERWRITE | EXTR_REFS); }",
                None,
            );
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
                w.writeln(
                    &format!("$GLOBALS['variables']['{0}'] = &${0};", lower),
                    None,
                );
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
        w.writeln(
            &format!("$GLOBALS['variables']['{0}'] = &${0};", lower),
            None,
        );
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
                // Escape the string for PHP
                let escaped = text.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
                w.writeln(&format!("echo \"{}\";", escaped), Some(loc));
            }
            TemplateNode::CfTag { stmt, .. } => {
                if let Statement::Expr { expr, loc } = stmt.as_ref() {
                    let e = expr_gen::emit_expr(expr, file, diag);
                    // CF renders booleans as "true"/"false"; bare PHP echo hides false.
                    w.writeln(&format!("echo \\Cf\\Value::string({});", e), Some(loc));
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
                &format!("$this->variables['{}'] = {};", rest, php_value),
                None,
            );
        } else {
            w.writeln(
                &format!("$GLOBALS['variables']['{}'] = {};", rest, php_value),
                None,
            );
            w.writeln(&format!("${0} = &$GLOBALS['variables']['{0}'];", rest), None);
        }
    } else if let Some(rest) = lower.strip_prefix("this.") {
        w.writeln(&format!("$this->{} = {};", rest, php_value), None);
    } else if php_value == format!("${}", lower) {
        // 1:1 mapping — loop already iterates on `$name`; just mirror into variables scope.
        if !emit_ctx::in_class() {
            w.writeln(
                &format!("$GLOBALS['variables']['{0}'] = &${0};", lower),
                None,
            );
        }
    } else {
        w.writeln(&format!("${} = {};", lower, php_value), None);
        if !emit_ctx::in_class() {
            w.writeln(
                &format!("$GLOBALS['variables']['{0}'] = &${0};", lower),
                None,
            );
        }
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
            w.writeln(&format!("while (\\Cf\\Value::asBool({})) {{", c), Some(loc));
        }
        LoopKind::ScriptFor { var, init, cond, step_value } => {
            let i = expr_gen::emit_expr(init, file, diag);
            let c = expr_gen::emit_expr(cond, file, diag);
            let sv = expr_gen::emit_expr(step_value, file, diag);
            let driver = loop_driver_var(var);
            w.writeln(
                &format!(
                    "for (${0} = {1}; \\Cf\\Value::asBool({2}); ${0} = {3}) {{",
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
            w.writeln(&format!("}} while (\\Cf\\Value::asBool({}));", c), None);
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
                "if (!isset($GLOBALS['variables'][$param]) && !isset(${$param})) { throw new \\Cf\\ExpressionException('Parameter is required.'); }",
                None,
            );
        } else if default.is_some() {
            w.writeln(
                &format!(
                    "if (!array_key_exists($param, $GLOBALS['variables'] ?? []) && !isset(${{$param}})) {{ $GLOBALS['variables'][$param] = {}; ${{$param}} = &$GLOBALS['variables'][$param]; }}",
                    dv
                ),
                None,
            );
        }
        w.writeln(
            "$__p = $GLOBALS['variables'][$param] ?? ${$param} ?? null;",
            None,
        );
    } else if let Some((scope, var)) = name.split_once('.') {
        let var = var.to_lowercase();
        let target = crate::codegen::scope_map::map_scope(
            scope,
            &var,
            file,
            loc.start_line,
            loc.start_col,
            diag,
        );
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
        w.writeln(&format!("$__p = {};", target), None);
        if scope.eq_ignore_ascii_case("variables") {
            w.writeln(&format!("${0} = &{1};", var, target), None);
        }
    } else {
        let pname = name.to_lowercase();
        if required && default.is_none() {
            w.writeln(
                &format!(
                    "if (!isset(${0}) && !array_key_exists('{0}', $GLOBALS['variables'] ?? [])) {{ throw new \\Cf\\ExpressionException('Parameter is required.'); }}",
                    pname
                ),
                Some(loc),
            );
        } else if default.is_some() {
            // Treat explicit null as present (array_key_exists), matching CF cfparam.
            w.writeln(
                &format!(
                    "if (!isset(${0}) && !array_key_exists('{0}', $GLOBALS['variables'] ?? [])) {{ ${0} = {1}; }}",
                    pname, dv
                ),
                Some(loc),
            );
        }
        w.writeln(
            &format!(
                "$__p = ${0} ?? $GLOBALS['variables']['{0}'] ?? null;",
                pname
            ),
            None,
        );
        w.writeln(
            &format!("$GLOBALS['variables']['{0}'] = &${0}; ${0} = $__p;", pname),
            None,
        );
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

/// PHP signature + `args_finish` map for a UDF/closure.
/// Declared params are real formals; `...$arguments` catches extras into the CF bag.
/// Returns `(signature, formals_map_expr)` e.g. `("$a, $b = 1, ...$arguments", "['a' => $a, 'b' => $b]")`.
fn php_single_quoted(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn literal_default_string(e: &Expression) -> Option<serde_json::Value> {
    match e {
        Expression::StringLiteral { value, .. } => Some(serde_json::Value::String(value.clone())),
        Expression::NumberLiteral { value, .. } => {
            if value.fract() == 0.0 && value.abs() < 1e15 {
                Some(serde_json::Value::String(format!("{}", *value as i64)))
            } else {
                Some(serde_json::Value::String(format!("{}", value)))
            }
        }
        Expression::BoolLiteral { value, .. } => {
            Some(serde_json::Value::String(value.to_string()))
        }
        _ => None,
    }
}

/// JSON metadata (name/type/hint/params…) embedded as a class constant and read by
/// `getMetaData()` / `getComponentMetaData()`.
fn component_meta_json(
    display_name: Option<&str>,
    hint: Option<&str>,
    properties: &[PropertyDecl],
    functions: &[Statement],
) -> String {
    use serde_json::{json, Map, Value};
    let mut root = Map::new();
    if let Some(d) = display_name {
        root.insert("displayname".into(), json!(d));
    }
    if let Some(h) = hint {
        root.insert("hint".into(), json!(h));
    }
    let props: Vec<Value> = properties
        .iter()
        .filter(|p| !p.name.is_empty())
        .map(|p| {
            let mut m = Map::new();
            m.insert("name".into(), json!(p.name));
            m.insert("type".into(), json!(p.type_hint.clone().unwrap_or_else(|| "any".into())));
            if let Some(d) = p.default.as_ref().and_then(literal_default_string) {
                m.insert("default".into(), d);
            }
            m.insert("required".into(), json!(p.required));
            if let Some(h) = &p.hint {
                m.insert("hint".into(), json!(h));
            }
            if let Some(g) = p.getter {
                m.insert("getter".into(), json!(g));
            }
            if let Some(st) = p.setter {
                m.insert("setter".into(), json!(st));
            }
            Value::Object(m)
        })
        .collect();
    root.insert("properties".into(), Value::Array(props));
    let fns: Vec<Value> = functions
        .iter()
        .filter_map(|f| match f {
            Statement::FunctionDecl {
                name, access, return_type, output, args, hint, display_name, ..
            } => {
                let mut m = Map::new();
                m.insert("name".into(), json!(name));
                m.insert(
                    "access".into(),
                    json!(match access {
                        AccessModifier::Public => "public",
                        AccessModifier::Private => "private",
                        AccessModifier::Protected => "protected",
                        AccessModifier::Remote => "remote",
                        AccessModifier::Package => "package",
                    }),
                );
                m.insert(
                    "returntype".into(),
                    json!(return_type.clone().unwrap_or_else(|| "any".into())),
                );
                m.insert("output".into(), json!(*output));
                if let Some(h) = hint {
                    m.insert("hint".into(), json!(h));
                }
                if let Some(d) = display_name {
                    m.insert("displayname".into(), json!(d));
                }
                let params: Vec<Value> = args
                    .iter()
                    .map(|a| {
                        let mut pm = Map::new();
                        pm.insert("name".into(), json!(a.name));
                        pm.insert(
                            "type".into(),
                            json!(a.type_hint.clone().unwrap_or_else(|| "any".into())),
                        );
                        pm.insert("required".into(), json!(a.required));
                        if let Some(d) = a.default.as_ref().and_then(literal_default_string) {
                            pm.insert("default".into(), d);
                        }
                        if let Some(h) = &a.hint {
                            pm.insert("hint".into(), json!(h));
                        }
                        Value::Object(pm)
                    })
                    .collect();
                m.insert("parameters".into(), Value::Array(params));
                Some(Value::Object(m))
            }
            _ => None,
        })
        .collect();
    root.insert("functions".into(), Value::Array(fns));
    Value::Object(root).to_string()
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
                w.writeln(
                    &format!(
                        "return \\array_key_exists('{0}', $this->variables) ? $this->variables['{0}'] : $this->{1};",
                        key, field
                    ),
                    None,
                );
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
                w.writeln(&format!("$this->variables['{}'] = $value;", key), None);
                w.writeln(&format!("$this->{} = $value;", field), None);
                w.writeln("return $this;", None);
                w.dedent();
                w.writeln("}", None);
            }
        }
    }
}

pub fn emit_udf_signature(
    args: &[ArgumentDecl],
    file: &str,
    diag: &mut DiagnosticCollector,
) -> (String, String) {
    emit_udf_signature_ex(args, file, diag, false)
}

/// Like `emit_udf_signature`; `relax_required` emits required formals as optional (ArgOmit).
pub fn emit_udf_signature_ex(
    args: &[ArgumentDecl],
    file: &str,
    diag: &mut DiagnosticCollector,
    relax_required: bool,
) -> (String, String) {
    let mut params = Vec::new();
    let mut finish = Vec::new();
    for a in args {
        let pname = a.name.to_lowercase();
        finish.push(format!("'{}' => ${}", pname, pname));
        if let Some(d) = &a.default {
            if default_is_php_constant(d) {
                let dv = emit_typed_default(d, a.type_hint.as_deref(), file, diag);
                params.push(format!("${} = {}", pname, dv));
            } else {
                // Non-constant CF default applied in the prologue.
                params.push(format!("${} = new \\Cf\\ArgOmit()", pname));
            }
        } else if a.required && !relax_required {
            params.push(format!("${}", pname));
        } else {
            // Optional with no default — omit vs explicit null via ArgOmit.
            params.push(format!("${} = new \\Cf\\ArgOmit()", pname));
        }
    }
    params.push("...$arguments".to_string());
    (
        params.join(", "),
        format!("[{}]", finish.join(", ")),
    )
}

/// `$local`, `args_finish`, defaults/required, formal↔arguments aliases, type checks.
pub fn emit_udf_prologue(
    w: &mut PhpWriter,
    args: &[ArgumentDecl],
    formals_map: &str,
    file: &str,
    diag: &mut DiagnosticCollector,
) {
    w.writeln("$local = [];", None);
    w.writeln(
        &format!(
            "$arguments = \\Cf\\args_finish({}, $arguments);",
            formals_map
        ),
        None,
    );
    for a in args {
        let pname = a.name.to_lowercase();
        if let Some(d) = &a.default {
            let dv = emit_typed_default(d, a.type_hint.as_deref(), file, diag);
            // Constant defaults already sit on the formal; still fill bag if omitted
            // via argumentCollection edge paths. Non-constants always apply here.
            w.writeln(
                &format!(
                    "if (!\\Cf\\arg_has($arguments, '{0}')) {{ $arguments['{0}'] = {1}; }}",
                    pname, dv
                ),
                None,
            );
        } else if a.required {
            w.writeln(
                &format!(
                    "if (!\\Cf\\arg_has($arguments, '{0}')) {{ throw new \\Cf\\ExpressionException('Missing required argument: {0}'); }}",
                    pname
                ),
                None,
            );
        }
        // Alias formal ↔ arguments entry (CF pass-by-ref for complex values).
        w.writeln(
            &format!(
                "if (\\Cf\\arg_has($arguments, '{0}')) {{ ${0} = &$arguments['{0}']; }} else {{ ${0} = null; }}",
                pname
            ),
            None,
        );
        match a.type_hint.as_deref().map(|t| t.to_lowercase()).as_deref() {
            Some("boolean") | Some("bool") => {
                w.writeln(
                    &format!(
                        "if (\\Cf\\arg_has($arguments, '{0}')) {{ ${0} = \\Cf\\Value::requireBool(${0}); $arguments['{0}'] = ${0}; }}",
                        pname
                    ),
                    None,
                );
            }
            Some("numeric") | Some("number") | Some("float") | Some("integer") | Some("int") => {
                w.writeln(
                    &format!(
                        "if (\\Cf\\arg_has($arguments, '{0}')) {{ ${0} = \\Cf\\Value::number(${0}); $arguments['{0}'] = ${0}; }}",
                        pname
                    ),
                    None,
                );
            }
            Some("array") => {
                w.writeln(
                    &format!(
                        "if (\\Cf\\arg_has($arguments, '{0}') && !\\Cf\\Value::isList(${0})) {{ throw new \\Cf\\ExpressionException('Argument {0} is not of type array'); }}",
                        pname
                    ),
                    None,
                );
            }
            Some("struct") => {
                w.writeln(
                    &format!(
                        "if (\\Cf\\arg_has($arguments, '{0}') && !\\Cf\\is_structish(${0})) {{ throw new \\Cf\\ExpressionException('Argument {0} is not of type struct'); }}",
                        pname
                    ),
                    None,
                );
            }
            Some("query") => {
                w.writeln(
                    &format!(
                        "if (\\Cf\\arg_has($arguments, '{0}') && !\\Cf\\is_query(${0})) {{ throw new \\Cf\\ExpressionException('Argument {0} is not of type query'); }}",
                        pname
                    ),
                    None,
                );
            }
            Some("binary") => {
                w.writeln(
                    &format!(
                        "if (\\Cf\\arg_has($arguments, '{0}')) {{ ${0} = \\Cf\\Value::asBinary(${0}); $arguments['{0}'] = ${0}; }}",
                        pname
                    ),
                    None,
                );
            }
            Some(th) if !th.is_empty() && th != "any" && th != "string" => {
                // Component / interface / other typed args (e.g. `components.Greeter`).
                let esc = th.replace('\\', "\\\\").replace('\'', "\\'");
                w.writeln(
                    &format!(
                        "if (\\Cf\\arg_has($arguments, '{0}')) {{ \\Cf\\param_assert_type(${0}, '{1}'); }}",
                        pname, esc
                    ),
                    None,
                );
            }
            _ => {}
        }
    }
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

/// Replace .cfm or .cfc extension with .php.
fn replace_cfm_extension(path: &str) -> String {
    if path.to_lowercase().ends_with(".cfm") || path.to_lowercase().ends_with(".cfc") {
        format!("{}.php", &path[..path.len() - 4])
    } else {
        path.to_string()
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
    let result_var = name
        .or(result)
        .unwrap_or("__query_result")
        .to_lowercase();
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

    if let Some(rt) = return_type {
        if rt != "query" {
            w.writeln(
                &format!(
                    "/* cfquery returntype='{}': result left as query object */",
                    rt.replace('\'', "\\'")
                ),
                Some(loc),
            );
        }
    }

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
                "list(${}, $meta) = \\Cf\\qoq({}, {}, {});",
                result_var, sql_expr, binds_expr, max_e
            ),
            Some(loc),
        );
    } else if dbtype == Some("hql") {
        w.writeln(
            &format!(
                "/* UNSUPPORTED dbtype=hql */ ${} = \\Cf\\query_from_rows([]); $meta = [];",
                result_var
            ),
            Some(loc),
        );
    } else {
        let ds = match datasource {
            Some(expr) => expr_gen::emit_expr(expr, file, diag),
            None => "null".to_string(),
        };
        w.writeln(&format!("$pdo = \\Cf\\Datasources::get({});", ds), Some(loc));
        w.writeln(
            &format!(
                "list(${}, $meta) = \\Cf\\sql_run($pdo, {}, {}, {}, {});",
                result_var, sql_expr, binds_expr, max_e, opts_expr
            ),
            None,
        );
    }

    if let Some(rs) = result_struct {
        w.writeln(
            &format!(
                "${} = $meta; $GLOBALS['variables']['{}'] = &${};",
                rs, rs, rs
            ),
            None,
        );
    }
    w.writeln(
        &format!(
            "$GLOBALS['variables']['{}'] = &${};",
            result_var, result_var
        ),
        None,
    );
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
                        "${0} = $proc['outs']['{0}'] ?? null; $GLOBALS['variables']['{0}'] = &${0};",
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
                "${0} = $proc['results']['{0}'] ?? \\Cf\\query_from_rows([]); $GLOBALS['variables']['{0}'] = &${0};",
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
                "${0} = $proc['result']; $GLOBALS['variables']['{0}'] = &${0};",
                meta_var
            ),
            None,
        );
    }
}

/// Emit the base of a nested FieldAccess assignment, auto-vivifying structs along the way.
fn emit_ensure_lvalue_base(
    expr: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    match expr {
        Expression::FieldAccess { object, field, .. } => {
            format!(
                "\\Cf\\Access::ensureProperty({}, '{}')",
                emit_ensure_lvalue_base(object, file, diag),
                field.replace('\\', "\\\\").replace('\'', "\\'")
            )
        }
        other => expr_gen::emit_expr(other, file, diag),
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
    if scope.is_none() && name.eq_ignore_ascii_case("variables") {
        base = if emit_ctx::in_class() {
            "$this->variables".to_string()
        } else {
            "$GLOBALS['variables']".to_string()
        };
    } else if scope.is_none() && name.eq_ignore_ascii_case("arguments") {
        base = "$arguments".to_string();
    }

    // `q.col[row] = v` — Field then Index as the last two segments.
    if path.len() >= 2 {
        if let (PathSegment::Field(f), PathSegment::Index(i)) =
            (&path[path.len() - 2], &path[path.len() - 1])
        {
            let mut parent = base.clone();
            for seg in path.iter().take(path.len() - 2) {
                match seg {
                    PathSegment::Field(ff) => {
                        parent = format!(
                            "\\Cf\\Access::property({}, '{}')",
                            parent,
                            ff.replace('\\', "\\\\").replace('\'', "\\'")
                        );
                    }
                    PathSegment::Index(ii) => {
                        parent = expr_gen::emit_index_get(&parent, ii, file, diag);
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

    // Navigate to parent of the last segment; Field intermediates auto-vivify.
    let last = path.len() - 1;
    let mut parent = base;
    for seg in path.iter().take(last) {
        match seg {
            PathSegment::Field(f) => {
                parent = format!(
                    "\\Cf\\Access::ensureProperty({}, '{}')",
                    parent,
                    f.replace('\\', "\\\\").replace('\'', "\\'")
                );
            }
            PathSegment::Index(i) => {
                parent = expr_gen::emit_index_get(&parent, i, file, diag);
            }
        }
    }

    match &path[last] {
        PathSegment::Field(f) => {
            w.writeln(
                &format!(
                    "\\Cf\\Access::setProperty({}, '{}', {});",
                    parent,
                    f.replace('\\', "\\\\").replace('\'', "\\'"),
                    value_php
                ),
                Some(loc),
            );
        }
        PathSegment::Index(i) => {
            if expr_gen::fold_cf_list_index(i).is_some() {
                let slot = expr_gen::emit_index_lvalue(&parent, i, file, diag);
                w.writeln(&format!("{} = {};", slot, value_php), Some(loc));
            } else {
                let idx = expr_gen::emit_expr(i, file, diag);
                w.writeln(
                    &format!("\\Cf\\Access::set({}, {}, {});", parent, idx, value_php),
                    Some(loc),
                );
            }
        }
    }
}
