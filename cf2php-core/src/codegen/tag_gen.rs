use crate::ast::nodes::*;
use crate::codegen::{expr_gen, php_writer::PhpWriter};
use crate::diagnostics::{codes, DiagnosticCollector};

/// Emit PHP for a single `Statement` node (top-level / template context).
pub fn emit_statement(stmt: &Statement, w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector) {
    emit_statement_ctx(stmt, w, file, diag, false);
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
                                    let rlower = rhs_name.to_lowercase();
                                    w.writeln(&format!("${} = ${};", lower, rlower), Some(loc));
                                    w.writeln(
                                        &format!(
                                            "if (is_array(${0}) || is_object(${0})) {{ ${1} = &${0}; }}",
                                            rlower, lower
                                        ),
                                        None,
                                    );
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
                            w.writeln(
                                &format!("$GLOBALS['variables']['{}'] = {};", lower, v),
                                Some(loc),
                            );
                            w.writeln(
                                &format!("${0} = &$GLOBALS['variables']['{0}'];", lower),
                                None,
                            );
                        }
                        Some(s) if s.eq_ignore_ascii_case("local") => {
                            w.writeln(
                                &format!("$local['{}'] = {};", lower, v),
                                Some(loc),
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
                    let t = expr_gen::emit_expr(target, file, diag);
                    let lower = name.to_lowercase();
                    w.writeln(&format!("{} = {};", t, v), Some(loc));
                    // Keep bare $name aliased to the live variables entry after nested writes
                    w.writeln(
                        &format!("${0} = &$GLOBALS['variables']['{0}'];", lower),
                        None,
                    );
                }
                Expression::Subscript { base, index, .. } => {
                    let b = expr_gen::emit_expr(base, file, diag);
                    let i = expr_gen::emit_expr(index, file, diag);
                    w.writeln(
                        &format!("{}[__cf_idx({}, {})] = {};", b, b, i, v),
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
            default,
            required,
            loc,
            ..
        } => {
            let dv = default
                .as_ref()
                .map(|d| expr_gen::emit_expr(d, file, diag))
                .unwrap_or_else(|| "null".to_string());
            if let Some(ne) = name_expr {
                // Dynamic name: name="#targetName#"
                let ne_php = expr_gen::emit_expr(ne, file, diag);
                w.writeln(&format!("$__cf_pname = strtolower((string){});", ne_php), Some(loc));
                if *required {
                    w.writeln(
                        "if (!isset($GLOBALS['variables'][$__cf_pname]) && !isset(${$__cf_pname})) { throw new \\InvalidArgumentException('Parameter is required.'); }",
                        None,
                    );
                } else {
                    w.writeln(
                        &format!(
                            "if (!isset($GLOBALS['variables'][$__cf_pname]) && !isset(${{$__cf_pname}})) {{ $GLOBALS['variables'][$__cf_pname] = {}; ${{$__cf_pname}} = &$GLOBALS['variables'][$__cf_pname]; }}",
                            dv
                        ),
                        None,
                    );
                }
            } else if let Some((scope, var)) = name.split_once('.') {
                // Explicit scope: name="variables.explicitParam"
                let var = var.to_lowercase();
                let target = crate::codegen::scope_map::map_scope(
                    scope,
                    &var,
                    file,
                    loc.start_line,
                    loc.start_col,
                    diag,
                );
                if *required {
                    w.writeln(
                        &format!(
                            "if (!isset({0})) {{ throw new \\InvalidArgumentException('Parameter {1} is required.'); }}",
                            target, var
                        ),
                        Some(loc),
                    );
                } else {
                    w.writeln(
                        &format!("if (!isset({0})) {{ {0} = {1}; }}", target, dv),
                        Some(loc),
                    );
                }
                if scope.eq_ignore_ascii_case("variables") {
                    w.writeln(
                        &format!("${0} = &{1};", var, target),
                        None,
                    );
                }
            } else {
                let pname = name.to_lowercase();
                if *required {
                    w.writeln(
                        &format!("if (!isset(${0})) {{ throw new \\InvalidArgumentException('Parameter {0} is required.'); }}", pname),
                        Some(loc),
                    );
                } else if default.is_some() {
                    w.writeln(
                        &format!("if (!isset(${0})) {{ ${0} = {1}; }}", pname, dv),
                        Some(loc),
                    );
                }
                w.writeln(
                    &format!("$GLOBALS['variables']['{0}'] = &${0};", pname),
                    None,
                );
            }
        }

        Statement::Output { body, loc } => {
            emit_template_nodes(body, w, file, diag, loc);
        }

        Statement::If { condition, consequent, alternates, else_body, loc } => {
            let cond = expr_gen::emit_expr(condition, file, diag);
            w.writeln(&format!("if (__cf_bool({})) {{", cond), Some(loc));
            w.indent();
            for s in consequent { emit_statement(s, w, file, diag); }
            w.dedent();
            for alt in alternates {
                let ac = expr_gen::emit_expr(&alt.condition, file, diag);
                w.writeln(&format!("}} elseif (__cf_bool({})) {{", ac), None);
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

        Statement::Loop { kind, body, loc } => {
            emit_loop(kind, body, loc, w, file, diag);
        }

        Statement::Break { loc } => w.writeln("break;", Some(loc)),
        Statement::Continue { loc } => w.writeln("continue;", Some(loc)),

        Statement::Return { value, loc } | Statement::Return_ { value, loc } => {
            if let Some(v) = value {
                let pv = expr_gen::emit_expr(v, file, diag);
                // Optional CF returntype coercion/validation when set by FunctionDecl.
                w.writeln(&format!("$__cf_ret = {};", pv), Some(loc));
                w.writeln(
                    "if (isset($__cf_ret_coerce)) { if ($__cf_ret_coerce === 'boolean' || $__cf_ret_coerce === 'bool') { return __cf_to_bool($__cf_ret); } return __cf_as_numeric($__cf_ret); }",
                    None,
                );
                w.writeln("return $__cf_ret;", None);
            } else {
                w.writeln("return;", Some(loc));
            }
        }

        Statement::FunctionDecl { name, access, return_type, output, args, body, loc, .. } => {
            let params = emit_param_list(args, file, diag);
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
            if in_class {
                let vis = match access {
                    AccessModifier::Public | AccessModifier::Remote => "public",
                    AccessModifier::Private => "private",
                    AccessModifier::Protected => "protected",
                };
                let remote_comment = if *access == AccessModifier::Remote { " /* @remote */" } else { "" };
                w.writeln(&format!("{}{} function {}({}){} {{", vis, remote_comment, name, params, ret), Some(loc));
            } else {
                w.writeln(&format!("function {}({}){} {{", name, params, ret), Some(loc));
            }
            w.indent();
            // Build CF `arguments` / `local` scopes; coerce/validate typed params.
            w.writeln("$arguments = [];", None);
            w.writeln("$local = [];", None);
            for a in args {
                let pname = a.name.to_lowercase();
                match a.type_hint.as_deref().map(|t| t.to_lowercase()).as_deref() {
                    Some("boolean") | Some("bool") => {
                        w.writeln(&format!("${0} = __cf_to_bool(${0});", pname), None);
                    }
                    Some("numeric") | Some("number") | Some("float") | Some("integer")
                    | Some("int") => {
                        w.writeln(
                            &format!("${0} = __cf_as_numeric(${0});", pname),
                            None,
                        );
                    }
                    _ => {}
                }
                w.writeln(
                    &format!("$arguments['{0}'] = &${0};", pname),
                    None,
                );
            }
            let ret_coerce = return_type
                .as_deref()
                .map(|t| t.to_lowercase())
                .filter(|t| {
                    matches!(
                        t.as_str(),
                        "numeric" | "number" | "float" | "integer" | "int" | "boolean" | "bool"
                    )
                });
            if let Some(ref rc) = ret_coerce {
                w.writeln(&format!("$__cf_ret_coerce = '{}';", rc), None);
            }
            if !*output {
                w.writeln("ob_start();", None);
                w.writeln("try {", None);
                w.indent();
            }
            for s in body {
                emit_statement(s, w, file, diag);
            }
            if !*output {
                w.dedent();
                w.writeln("} finally {", None);
                w.indent();
                w.writeln("ob_end_clean();", None);
                w.dedent();
                w.writeln("}", None);
            }
            w.dedent();
            w.writeln("}", None);
        }

        Statement::ComponentDecl { name, extends, implements, properties, functions, loc, .. } => {
            let ext = extends.as_deref().map(|e| format!(" extends {}", e)).unwrap_or_default();
            let imp = if implements.is_empty() {
                String::new()
            } else {
                format!(" implements {}", implements.join(", "))
            };
            w.writeln(&format!("class {}{}{} {{", name, ext, imp), Some(loc));
            w.indent();
            for p in properties {
                let type_str = p.type_hint.as_deref().map(|t| format!("/** @var {} */ ", t)).unwrap_or_default();
                let default_str = p.default.as_ref()
                    .map(|d| format!(" = {}", emit_typed_default(d, p.type_hint.as_deref(), file, diag)))
                    .unwrap_or_default();
                w.writeln(&format!("{}public ${}{};", type_str, p.name, default_str), Some(&p.loc));
            }
            if !properties.is_empty() && !functions.is_empty() {
                w.blank_line();
            }
            for f in functions { emit_statement_ctx(f, w, file, diag, true); }
            w.dedent();
            w.writeln("}", None);
        }

        Statement::Try { body, catches, finally, loc } => {
            // PHP can only take the first matching catch type; emit one Throwable
            // catch and dispatch like CF (specifics in order, then `any`).
            w.writeln("try {", Some(loc));
            w.indent();
            for s in body {
                emit_statement(s, w, file, diag);
            }
            w.dedent();
            w.writeln("} catch (\\Throwable $__cf_ex) {", None);
            w.indent();
            let (specifics, anys): (Vec<_>, Vec<_>) = catches
                .iter()
                .partition(|c| !c.cf_type.eq_ignore_ascii_case("any"));
            w.writeln("if (false) {", None);
            for c in specifics.into_iter().chain(anys.into_iter()) {
                let v = c.var_name.to_lowercase();
                if c.cf_type.eq_ignore_ascii_case("any") {
                    w.writeln("} elseif (true) {", None);
                } else {
                    let ty = c.cf_type.replace('\\', "\\\\").replace('\'', "\\'");
                    w.writeln(
                        &format!(
                            "}} elseif (__cf_catch_match($__cf_ex, '{}')) {{",
                            ty
                        ),
                        None,
                    );
                }
                w.indent();
                w.writeln(&format!("${} = __cf_catch_wrap($__cf_ex);", v), None);
                if v != "cfcatch" {
                    w.writeln(&format!("$cfcatch = ${};", v), None);
                }
                w.writeln("$e = $__cf_ex;", None);
                for s in &c.body {
                    emit_statement(s, w, file, diag);
                }
                w.dedent();
            }
            w.writeln("} else {", None);
            w.indent();
            w.writeln("throw $__cf_ex;", None);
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
                    "throw new \\CfException('{}', {}, {}, {}, {});",
                    ty, msg, det, code, ext
                ),
                Some(loc),
            );
        }

        Statement::Query { name, datasource: _, result, body, loc } => {
            // Collect SQL text and params
            let mut sql_parts = Vec::new();
            let mut param_values = Vec::new();
            for node in body {
                match node {
                    QueryBodyNode::SqlLiteral(s) => sql_parts.push(s.trim().to_string()),
                    QueryBodyNode::QueryParam(p) => {
                        sql_parts.push("?".to_string());
                        param_values.push(expr_gen::emit_expr(&p.value, file, diag));
                    }
                }
            }
            let sql = sql_parts.join(" ");
            let params = format!("[{}]", param_values.join(", "));
            w.writeln(&format!("$__stmt = $pdo->prepare(\"{}\");", sql.replace('"', "\\\"")), Some(loc));
            w.writeln(&format!("$__stmt->execute({});", params), None);
            let result_var = name.as_deref().unwrap_or(result.as_deref().unwrap_or("__query_result"));
            w.writeln(&format!("${} = $__stmt->fetchAll(\\PDO::FETCH_ASSOC);", result_var), None);
        }

        Statement::Include { template, loc } => {
            let path = expr_gen::emit_expr(template, file, diag);
            // Strip outer quotes and replace extension if it's a plain string
            let php_path = strip_string_quotes(&path)
                .map(|p| replace_cfm_extension(p))
                .map(|p| format!("require_once __DIR__ . '/{}'", p))
                .unwrap_or_else(|| {
                    diag.warning(codes::W002, file, loc.start_line, loc.start_col, "Dynamic include path");
                    format!("require_once __DIR__ . '/' . {}", path)
                });
            w.writeln(&format!("{};", php_path), Some(loc));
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

        Statement::Transaction { action, body, loc } => {
            match action {
                TransactionAction::Begin => w.writeln("$pdo->beginTransaction();", Some(loc)),
                TransactionAction::Commit => w.writeln("$pdo->commit();", Some(loc)),
                TransactionAction::Rollback => w.writeln("$pdo->rollBack();", Some(loc)),
            }
            for s in body { emit_statement(s, w, file, diag); }
        }

        Statement::Application { name, session_management, session_timeout, application_timeout, loc } => {
            if *session_management {
                w.writeln("if (session_status() !== PHP_SESSION_ACTIVE) { session_start(); }", Some(loc));
                w.writeln("$session = &$_SESSION;", None);
            }
            if !name.is_empty() {
                w.writeln(&format!("define('APP_NAME', '{}');", name.replace('\'', "\\'")), Some(loc));
            }
            if let Some(st) = session_timeout {
                let sv = expr_gen::emit_expr(st, file, diag);
                w.writeln(&format!("define('SESSION_TIMEOUT', {});", sv), None);
            }
            if let Some(at) = application_timeout {
                let av = expr_gen::emit_expr(at, file, diag);
                w.writeln(&format!("define('APP_TIMEOUT', {});", av), None);
            }
        }

        Statement::Http { method, url, username, password, timeout, result, params, loc } => {
            let u = expr_gen::emit_expr(url, file, diag);
            w.writeln(&format!("$__ch = curl_init({});", u), Some(loc));
            w.writeln("curl_setopt($__ch, CURLOPT_RETURNTRANSFER, true);", None);
            if !method.is_empty() && method.to_uppercase() == "POST" {
                w.writeln("curl_setopt($__ch, CURLOPT_POST, true);", None);
            }
            if let Some(t) = timeout {
                let tv = expr_gen::emit_expr(t, file, diag);
                w.writeln(&format!("curl_setopt($__ch, CURLOPT_TIMEOUT, {});", tv), None);
            }
            if let (Some(u), Some(p)) = (username, password) {
                let uv = expr_gen::emit_expr(u, file, diag);
                let pv = expr_gen::emit_expr(p, file, diag);
                w.writeln(&format!("curl_setopt($__ch, CURLOPT_USERPWD, {} . ':' . {});", uv, pv), None);
            }
            for param in params {
                let pv = expr_gen::emit_expr(&param.value, file, diag);
                match param.param_type.to_lowercase().as_str() {
                    "formfield" => w.writeln(&format!("curl_setopt($__ch, CURLOPT_POSTFIELDS, {});", pv), None),
                    "header" => w.writeln(&format!("curl_setopt($__ch, CURLOPT_HTTPHEADER, [{}]);", pv), None),
                    "cookie" => w.writeln(&format!("curl_setopt($__ch, CURLOPT_COOKIE, {});", pv), None),
                    "body" => w.writeln(&format!("curl_setopt($__ch, CURLOPT_POSTFIELDS, {});", pv), None),
                    "file" => w.writeln(&format!("curl_setopt($__ch, CURLOPT_INFILE, fopen({}, 'r'));", pv), None),
                    _ => {}
                }
            }
            let result_var = result.as_deref().unwrap_or("__http_result");
            w.writeln(&format!("${} = curl_exec($__ch);", result_var), None);
            w.writeln("curl_close($__ch);", None);
        }

        Statement::File { action, file: file_path, output, source, destination, variable, filefield, nameconflict, loc } => {
            let fp = file_path.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            let out = output.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            let src = source.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            let dst = destination.as_ref().map(|e| expr_gen::emit_expr(e, file, diag));
            match action {
                FileAction::Read => {
                    let var = variable.as_deref().unwrap_or("__file_content");
                    w.writeln(&format!("${} = file_get_contents({});", var, fp.unwrap_or_default()), Some(loc));
                }
                FileAction::Write => {
                    w.writeln(&format!("file_put_contents({}, {});", fp.unwrap_or_default(), out.unwrap_or_default()), Some(loc));
                }
                FileAction::Append => {
                    w.writeln(&format!("file_put_contents({}, {}, FILE_APPEND);", fp.unwrap_or_default(), out.unwrap_or_default()), Some(loc));
                }
                FileAction::Delete => {
                    w.writeln(&format!("unlink({});", fp.unwrap_or_default()), Some(loc));
                }
                FileAction::Move | FileAction::Rename => {
                    w.writeln(&format!("rename({}, {});", src.unwrap_or_default(), dst.unwrap_or_default()), Some(loc));
                }
                FileAction::Copy => {
                    w.writeln(&format!("copy({}, {});", src.unwrap_or_default(), dst.unwrap_or_default()), Some(loc));
                }
                FileAction::Upload => {
                    let ff = filefield.as_deref().unwrap_or("file");
                    let nc = nameconflict.as_deref().unwrap_or("overwrite");
                    w.writeln(&format!("/* cffile upload: nameconflict={} */", nc), Some(loc));
                    w.writeln(&format!("move_uploaded_file($_FILES['{}']['tmp_name'], {} . '/' . $_FILES['{}']['name']);", ff, dst.unwrap_or_default(), ff), None);
                }
            }
        }

        Statement::Directory { action, directory, name, filter: _, new_directory, loc } => {
            let dir = expr_gen::emit_expr(directory, file, diag);
            match action {
                DirectoryAction::List => {
                    let var = name.as_deref().unwrap_or("__dir_list");
                    w.writeln(&format!("${} = scandir({});", var, dir), Some(loc));
                }
                DirectoryAction::Create => {
                    w.writeln(&format!("mkdir({}, 0755, true);", dir), Some(loc));
                }
                DirectoryAction::Delete => {
                    w.writeln(&format!("rmdir({});", dir), Some(loc));
                }
                DirectoryAction::Rename => {
                    let nd = new_directory.as_ref().map(|e| expr_gen::emit_expr(e, file, diag)).unwrap_or_default();
                    w.writeln(&format!("rename({}, {});", dir, nd), Some(loc));
                }
            }
        }

        Statement::Mail { to, from, subject, body, loc, .. } => {
            let tv = expr_gen::emit_expr(to, file, diag);
            let sv = expr_gen::emit_expr(subject, file, diag);
            let fv = expr_gen::emit_expr(from, file, diag);
            w.writeln("/* cfmail — using PHP mail(); consider PHPMailer for production */", Some(loc));
            w.writeln(&format!("mail({}, {}, $__mail_body, 'From: ' . {});", tv, sv, fv), None);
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
            } else {
                let e = expr_gen::emit_expr(expr, file, diag);
                w.writeln(&format!("{};", e), Some(loc));
            }
        }

        Statement::SaveContent { variable, body, loc } => {
            w.writeln("ob_start();", Some(loc));
            emit_template_nodes(body, w, file, diag, loc);
            let target = savecontent_target(variable, file, diag);
            w.writeln(&format!("{} = ob_get_clean();", target), Some(loc));
        }

        Statement::Silent { body, loc } => {
            w.writeln("ob_start();", Some(loc));
            emit_template_nodes(body, w, file, diag, loc);
            w.writeln("ob_end_clean();", Some(loc));
        }

        Statement::Rethrow { loc } => {
            // Matches cfcatch.message → $e mapping in expr_gen.
            w.writeln("throw $e;", Some(loc));
        }

        Statement::Exit { method, loc } => {
            match method.as_deref().map(|m| m.to_lowercase()).as_deref() {
                Some("loop") => w.writeln("break;", Some(loc)),
                Some("exittemplate") | Some("exittag") => w.writeln("return;", Some(loc)),
                _ => w.writeln("exit;", Some(loc)),
            }
        }

        Statement::Setting {
            enable_cfoutput_only,
            show_debug_output,
            request_timeout,
            loc,
        } => {
            if let Some(v) = enable_cfoutput_only {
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
        Statement::Module { template, name, loc, .. } => {
            let path = expr_gen::emit_expr(template, file, diag);
            let php_path = strip_string_quotes(&path)
                .map(|p| replace_cfm_extension(p))
                .map(|p| format!("require_once __DIR__ . '/{}'", p))
                .unwrap_or_else(|| format!("require_once __DIR__ . '/' . {}", path));
            w.writeln(&format!("{};", php_path), Some(loc));
            if let Some(n) = name {
                w.writeln(&format!("/* module call: {} */", n), None);
            }
        }

        Statement::Invoke { component, method, arg_collection, named_args, return_var, loc } => {
            let comp = component.as_ref().map(|c| expr_gen::emit_expr(c, file, diag));
            let col = arg_collection.as_ref().map(|a| expr_gen::emit_expr(a, file, diag));
            let named: Vec<String> = named_args.iter().map(|(n, v)| {
                format!("{}: {}", n, expr_gen::emit_expr(v, file, diag))
            }).collect();
            let args_str = if let Some(c) = &col {
                format!("...{}", c)
            } else {
                named.join(", ")
            };
            let call = match &comp {
                Some(c) => format!("(new {}())->{}({})", c, method, args_str),
                None => format!("{}({})", method, args_str),
            };
            if let Some(rv) = return_var {
                w.writeln(&format!("${} = {};", rv, call), Some(loc));
            } else {
                w.writeln(&format!("{};", call), Some(loc));
            }
        }
    }
}

fn emit_template_nodes(nodes: &[TemplateNode], w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector, _parent_loc: &SourceLocation) {
    for node in nodes {
        match node {
            TemplateNode::HtmlLiteral { text, loc } => {
                // Escape the string for PHP
                let escaped = text.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
                w.writeln(&format!("echo \"{}\";", escaped), Some(loc));
            }
            TemplateNode::CfTag { stmt, .. } => {
                if let Statement::Expr { expr, loc } = stmt.as_ref() {
                    let e = expr_gen::emit_expr(expr, file, diag);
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

fn emit_loop(kind: &LoopKind, body: &[Statement], loc: &SourceLocation, w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector) {
    match kind {
        LoopKind::Index { var, from, to, step } => {
            let f = expr_gen::emit_expr(from, file, diag);
            let t = expr_gen::emit_expr(to, file, diag);
            let s = step
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "1".to_string());
            let v = var.to_lowercase();
            // Numeric cast + step-aware bound so descending loops work
            w.writeln(
                &format!(
                    "for (${0} = (float)({1}); (((float)({3}) < 0) ? ${0} >= (float)({2}) : ${0} <= (float)({2})); ${0} += (float)({3})) {{",
                    v, f, t, s
                ),
                Some(loc),
            );
            w.writeln(&format!("$GLOBALS['variables']['{0}'] = &${0};", v), None);
        }
        LoopKind::List { var, list, delim } => {
            let l = expr_gen::emit_expr(list, file, diag);
            let d = delim
                .as_ref()
                .map(|e| expr_gen::emit_expr(e, file, diag))
                .unwrap_or_else(|| "\",\"".to_string());
            let v = var.to_lowercase();
            w.writeln(
                &format!("foreach (__cf_list_items({}, {}) as ${}) {{", l, d, v),
                Some(loc),
            );
            w.writeln(&format!("$GLOBALS['variables']['{0}'] = &${0};", v), None);
        }
        LoopKind::Array {
            var,
            index_var,
            array,
        } => {
            let a = expr_gen::emit_expr(array, file, diag);
            let v = var.to_lowercase();
            if let Some(iv) = index_var {
                let i = iv.to_lowercase();
                // item=element, index=1-based position
                w.writeln(
                    &format!(
                        "foreach ({} as $__cf_ai => ${}) {{ ${} = $__cf_ai + 1;",
                        a, v, i
                    ),
                    Some(loc),
                );
                w.writeln(&format!("$GLOBALS['variables']['{0}'] = &${0};", v), None);
                w.writeln(&format!("$GLOBALS['variables']['{0}'] = &${0};", i), None);
            } else {
                // Structs yield keys; list arrays yield values (CF for-in / cfloop array)
                w.writeln(
                    &format!("foreach (__cf_for_in({}) as ${}) {{", a, v),
                    Some(loc),
                );
                w.writeln(&format!("$GLOBALS['variables']['{0}'] = &${0};", v), None);
            }
        }
        LoopKind::Collection { item, collection } => {
            let c = expr_gen::emit_expr(collection, file, diag);
            let v = item.to_lowercase();
            // CF collection loops bind `item` to each key
            w.writeln(
                &format!("foreach ({} as ${} => $__cf_col_val) {{", c, v),
                Some(loc),
            );
            w.writeln(&format!("$GLOBALS['variables']['{0}'] = &${0};", v), None);
        }
        LoopKind::Query { query_name } => {
            w.writeln(
                &format!("foreach (${} as $__row) {{", query_name.to_lowercase()),
                Some(loc),
            );
        }
        LoopKind::Condition { cond } => {
            let c = expr_gen::emit_expr(cond, file, diag);
            w.writeln(&format!("while (__cf_bool({})) {{", c), Some(loc));
        }
        LoopKind::DoWhile { cond } => {
            let c = expr_gen::emit_expr(cond, file, diag);
            w.writeln("do {", Some(loc));
            w.indent();
            for s in body {
                emit_statement(s, w, file, diag);
            }
            w.dedent();
            w.writeln(&format!("}} while (__cf_bool({}));", c), None);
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

fn savecontent_target(
    variable: &Expression,
    file: &str,
    diag: &mut DiagnosticCollector,
) -> String {
    match variable {
        Expression::StringLiteral { value, .. } => {
            format!("${}", value.to_lowercase())
        }
        Expression::Variable {
            scope: None,
            name,
            path,
            ..
        } if path.is_empty() => {
            // variable="#targetName#" → write into the named var (CF names are case-insensitive).
            format!("${{strtolower((string)${})}}", name.to_lowercase())
        }
        other => {
            let e = expr_gen::emit_expr(other, file, diag);
            format!("${{strtolower((string){})}}", e)
        }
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

fn emit_param_list(args: &[ArgumentDecl], file: &str, diag: &mut DiagnosticCollector) -> String {
    args.iter().map(|a| {
        let th = a.type_hint.as_deref().unwrap_or("");
        let php_th = php_type(th);
        let type_hint = if php_th.is_empty() {
            String::new()
        } else {
            format!("{} ", php_th)
        };
        let pname = a.name.to_lowercase();
        if let Some(d) = &a.default {
            let dv = emit_typed_default(d, a.type_hint.as_deref(), file, diag);
            format!("{}${} = {}", type_hint, pname, dv)
        } else if a.required {
            format!("{}${}", type_hint, pname)
        } else {
            format!("{}${} = null", type_hint, pname)
        }
    }).collect::<Vec<_>>().join(", ")
}

/// Map a ColdFusion type name to a PHP type hint.
fn php_type(cf_type: &str) -> &str {
    match cf_type.to_lowercase().as_str() {
        "string" => "string",
        // Keep numeric loose so CF string-number coercion still works at the call site.
        "numeric" | "number" | "float" | "integer" | "int" => "",
        // Booleans are coerced via __cf_to_bool (accepts "yes"/"no").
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
        "\\CfException".to_string()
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
