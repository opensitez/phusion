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
            let t = expr_gen::emit_expr(target, file, diag);
            let v = expr_gen::emit_expr(value, file, diag);
            w.writeln(&format!("{} = {};", t, v), Some(loc));
        }

        Statement::Param { name, default, required, loc, .. } => {
            if *required {
                w.writeln(
                    &format!("if (!isset(${0})) {{ throw new \\InvalidArgumentException('Parameter {0} is required.'); }}", name),
                    Some(loc),
                );
            } else if let Some(d) = default {
                let dv = expr_gen::emit_expr(d, file, diag);
                w.writeln(&format!("if (!isset(${0})) {{ ${0} = {1}; }}", name, dv), Some(loc));
            }
        }

        Statement::Output { body, loc } => {
            emit_template_nodes(body, w, file, diag, loc);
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

        Statement::FunctionDecl { name, access, return_type, args, body, loc, .. } => {
            let params = emit_param_list(args, file, diag);
            let ret = return_type.as_deref().map(|r| format!(": {}", php_type(r))).unwrap_or_default();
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
            for s in body { emit_statement(s, w, file, diag); }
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
            w.writeln("try {", Some(loc));
            w.indent();
            for s in body { emit_statement(s, w, file, diag); }
            w.dedent();
            for c in catches {
                let php_exc = cf_exception_class(&c.cf_type);
                w.writeln(&format!("}} catch ({} ${}) {{", php_exc, c.var_name), None);
                w.indent();
                for s in &c.body { emit_statement(s, w, file, diag); }
                w.dedent();
            }
            if let Some(fin) = finally {
                w.writeln("} finally {", None);
                w.indent();
                for s in fin { emit_statement(s, w, file, diag); }
                w.dedent();
            }
            w.writeln("}", None);
        }

        Statement::Throw { cf_type, message, detail, loc, .. } => {
            let cls = cf_exception_class(cf_type);
            let msg = message.as_ref().map(|e| expr_gen::emit_expr(e, file, diag)).unwrap_or_else(|| "\"\"".to_string());
            if let Some(d) = detail {
                let det = expr_gen::emit_expr(d, file, diag);
                w.writeln(&format!("throw new {}({} . \": \" . {});", cls, msg, det), Some(loc));
            } else {
                w.writeln(&format!("throw new {}({});", cls, msg), Some(loc));
            }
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
                w.writeln("session_start();", Some(loc));
            }
            w.writeln(&format!("define('APP_NAME', '{}');", name), Some(loc));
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
            let e = expr_gen::emit_expr(expr, file, diag);
            w.writeln(&format!("{};", e), Some(loc));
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
            let s = step.as_ref().map(|e| expr_gen::emit_expr(e, file, diag)).unwrap_or_else(|| "1".to_string());
            w.writeln(&format!("for (${0} = {1}; ${0} <= {2}; ${0} += {3}) {{", var, f, t, s), Some(loc));
        }
        LoopKind::List { var, list, delim } => {
            let l = expr_gen::emit_expr(list, file, diag);
            let d = delim.as_ref().map(|e| expr_gen::emit_expr(e, file, diag)).unwrap_or_else(|| "\",\"".to_string());
            w.writeln(&format!("foreach (explode({1}, {2}) as ${0}) {{", var, d, l), Some(loc));
        }
        LoopKind::Array { var, array } => {
            let a = expr_gen::emit_expr(array, file, diag);
            w.writeln(&format!("foreach ({} as ${}) {{", a, var), Some(loc));
        }
        LoopKind::Query { query_name } => {
            w.writeln(&format!("foreach (${} as $__row) {{", query_name), Some(loc));
        }
        LoopKind::Condition { cond } => {
            let c = expr_gen::emit_expr(cond, file, diag);
            w.writeln(&format!("while ({}) {{", c), Some(loc));
        }
    }
    w.indent();
    for s in body { emit_statement(s, w, file, diag); }
    w.dedent();
    w.writeln("}", None);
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
        let type_hint = a.type_hint.as_deref().map(|t| format!("{} ", php_type(t))).unwrap_or_default();
        if let Some(d) = &a.default {
            let dv = emit_typed_default(d, a.type_hint.as_deref(), file, diag);
            format!("{}${} = {}", type_hint, a.name, dv)
        } else if a.required {
            format!("{}${}", type_hint, a.name)
        } else {
            format!("{}${} = null", type_hint, a.name)
        }
    }).collect::<Vec<_>>().join(", ")
}

/// Map a ColdFusion type name to a PHP type hint.
fn php_type(cf_type: &str) -> &str {
    match cf_type.to_lowercase().as_str() {
        "string" => "string",
        "numeric" | "number" | "float" => "float",
        "integer" | "int" => "int",
        "boolean" | "bool" => "bool",
        "array" => "array",
        "struct" => "array",
        "query" => "array",
        "void" => "void",
        "any" | "" => "",
        _ => "mixed",
    }
}

/// Map a ColdFusion exception type to a PHP exception class name.
pub fn cf_exception_class(cf_type: &str) -> String {
    match cf_type {
        "Any" => "\\Throwable".to_string(),
        "Application" => "CfApplicationException".to_string(),
        "Database" => "CfDatabaseException".to_string(),
        "Template" => "CfTemplateException".to_string(),
        "Security" => "CfSecurityException".to_string(),
        "Object" => "CfObjectException".to_string(),
        "MissingInclude" => "CfMissingIncludeException".to_string(),
        "Expression" => "CfExpressionException".to_string(),
        "Lock" => "CfLockException".to_string(),
        "SearchEngine" => "CfSearchEngineException".to_string(),
        other => format!("Cf{}Exception", other),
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
