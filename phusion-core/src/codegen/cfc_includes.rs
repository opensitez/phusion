//! Expand static `include "….cfm"` inside CFC bodies into constructor statements
//! and real methods (CF injects included `function` decls onto the component).
//!
//! Also folds Masa/Mura `depth=N` + `#repeatString('../',depth)#path.cfm` into a
//! plain relative path **before** emit, so PHP is `include __DIR__.'/../…php'`.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::ast::nodes::*;
use crate::diagnostics::DiagnosticCollector;
use crate::parser;

const MAX_DEPTH: usize = 32;

/// Expand static includes in a parsed CFC so Application-style method includes
/// become real `FunctionDecl`s and settings includes land in the constructor body.
pub fn expand_component_static_includes(
    doc: &mut Document,
    cfc_path: &Path,
    diag: &mut DiagnosticCollector,
) {
    let Document::Component { decl, .. } = doc else {
        return;
    };
    let Statement::ComponentDecl {
        init_body,
        functions,
        ..
    } = decl.as_mut()
    else {
        return;
    };

    // Fold `depth=3` + `#repeatString('../',depth)#…` → static `"../../../…"`.
    let nums = collect_fold_nums(init_body);
    for s in init_body.iter_mut() {
        rewrite_include_paths(s, &nums);
    }
    for s in functions.iter_mut() {
        rewrite_include_paths(s, &nums);
    }

    let base = cfc_path.parent().unwrap_or_else(|| Path::new("."));
    let mut visited = HashSet::new();
    if let Ok(canon) = std::fs::canonicalize(cfc_path) {
        visited.insert(canon);
    } else {
        visited.insert(cfc_path.to_path_buf());
    }
    let (new_init, from_init) =
        expand_stmt_list(std::mem::take(init_body), base, diag, &mut visited, 0);
    *init_body = new_init;
    let (fn_bodies, from_fns) =
        expand_stmt_list(std::mem::take(functions), base, diag, &mut visited, 0);
    *functions = fn_bodies;
    // Repeated includes execute their statements each time, but a method is declared once.
    let mut declared = HashSet::new();
    functions.extend(from_init.into_iter().chain(from_fns).filter(|function| {
        let loc = function.loc();
        declared.insert((loc.file.clone(), loc.start_line, loc.start_col))
    }));
}

fn collect_fold_nums(stmts: &[Statement]) -> HashMap<String, i64> {
    let mut m = HashMap::new();
    for s in stmts {
        if let Statement::Set {
            target:
                Expression::Variable {
                    name, path, ..
                },
            value: Expression::NumberLiteral { value, .. },
            ..
        } = s
        {
            if path.is_empty() && value.fract() == 0.0 {
                m.insert(name.to_lowercase(), *value as i64);
            }
        }
    }
    m
}

fn strip_leading_dotdot(path: &str) -> String {
    let mut s = path.replace('\\', "/");
    while s.starts_with("../") {
        s = s[3..].to_string();
    }
    while s.starts_with("./") {
        s = s[2..].to_string();
    }
    s
}

fn rewrite_include_paths(stmt: &mut Statement, nums: &HashMap<String, i64>) {
    match stmt {
        Statement::Include { template, run_once: None, loc } => {
            if let Some(path) = fold_path_expr(template, nums) {
                // Masa depth includes are app-root paths — drop the `../` climb
                // and keep a leading `/` so emit uses PHUSION_APP, not __DIR__.
                let path = if path.starts_with("../") {
                    format!("/{}", strip_leading_dotdot(&path))
                } else {
                    path
                };
                *template = Expression::StringLiteral {
                    value: path,
                    loc: loc.clone(),
                };
            }
        }
        Statement::FunctionDecl { body, .. }
        | Statement::Loop { body, .. }
        | Statement::Lock { body, .. }
        | Statement::Transaction { body, .. } => {
            for s in body.iter_mut() {
                rewrite_include_paths(s, nums);
            }
        }
        Statement::If {
            consequent,
            alternates,
            else_body,
            ..
        } => {
            for s in consequent.iter_mut() {
                rewrite_include_paths(s, nums);
            }
            for a in alternates.iter_mut() {
                for s in a.body.iter_mut() {
                    rewrite_include_paths(s, nums);
                }
            }
            if let Some(eb) = else_body {
                for s in eb.iter_mut() {
                    rewrite_include_paths(s, nums);
                }
            }
        }
        Statement::Try {
            body,
            catches,
            finally,
            ..
        } => {
            for s in body.iter_mut() {
                rewrite_include_paths(s, nums);
            }
            for c in catches.iter_mut() {
                for s in c.body.iter_mut() {
                    rewrite_include_paths(s, nums);
                }
            }
            if let Some(fb) = finally {
                for s in fb.iter_mut() {
                    rewrite_include_paths(s, nums);
                }
            }
        }
        _ => {}
    }
}

fn fold_path_expr(expr: &Expression, nums: &HashMap<String, i64>) -> Option<String> {
    match expr {
        Expression::StringLiteral { value, .. } => Some(value.clone()),
        Expression::NumberLiteral { value, .. } if value.fract() == 0.0 => {
            Some(format!("{}", *value as i64))
        }
        Expression::Variable {
            scope, name, path, ..
        } if path.is_empty() => {
            match scope.as_deref() {
                None | Some("") | Some("variables") | Some("this") | Some("local") => {}
                _ => return None,
            }
            nums.get(&name.to_lowercase()).map(|n| format!("{n}"))
        }
        Expression::FunctionCall { name, args, .. }
            if name.eq_ignore_ascii_case("repeatString")
                || name.eq_ignore_ascii_case("repeat") =>
        {
            let needle = args.get(0).and_then(arg_expr).and_then(|e| fold_path_expr(e, nums))?;
            let count = args.get(1).and_then(arg_expr).and_then(|e| {
                match e {
                    Expression::NumberLiteral { value, .. } if value.fract() == 0.0 => {
                        Some(*value as i64)
                    }
                    Expression::Variable { name, path, .. } if path.is_empty() => {
                        nums.get(&name.to_lowercase()).copied()
                    }
                    _ => fold_path_expr(e, nums).and_then(|s| s.parse().ok()),
                }
            })?;
            if !(0..=64).contains(&count) {
                return None;
            }
            Some(needle.repeat(count as usize))
        }
        Expression::BinaryOp {
            op: BinaryOperator::Concat,
            lhs,
            rhs,
            ..
        } => Some(format!(
            "{}{}",
            fold_path_expr(lhs, nums)?,
            fold_path_expr(rhs, nums)?
        )),
        Expression::Interpolated { parts, .. } => {
            let mut out = String::new();
            for p in parts {
                match p {
                    InterpolatedPart::Literal(s) => out.push_str(s),
                    InterpolatedPart::Expr(e) => out.push_str(&fold_path_expr(e, nums)?),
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

fn expand_stmt_list(
    stmts: Vec<Statement>,
    base: &Path,
    diag: &mut DiagnosticCollector,
    visited: &mut HashSet<PathBuf>,
    depth: usize,
) -> (Vec<Statement>, Vec<Statement>) {
    let mut out = Vec::new();
    let mut hoisted_fns = Vec::new();
    for stmt in stmts {
        match stmt {
            Statement::Include {
                template: Expression::StringLiteral { value, .. },
                run_once: None,
                loc,
            } if !value.is_empty() && !value.contains('#') => {
                if depth >= MAX_DEPTH {
                    out.push(Statement::Include {
                        template: Expression::StringLiteral {
                            value: value.clone(),
                            loc: loc.clone(),
                        },
                        run_once: None,
                        loc,
                    });
                    continue;
                }
                let Some(resolved) = resolve_include_path(base, &value) else {
                    out.push(Statement::Include {
                        template: Expression::StringLiteral {
                            value,
                            loc: loc.clone(),
                        },
                        run_once: None,
                        loc,
                    });
                    continue;
                };
                let key = std::fs::canonicalize(&resolved).unwrap_or_else(|_| resolved.clone());
                if visited.contains(&key) {
                    continue;
                }
                let Ok(src) = std::fs::read_to_string(&resolved) else {
                    out.push(Statement::Include {
                        template: Expression::StringLiteral {
                            value,
                            loc: loc.clone(),
                        },
                        run_once: None,
                        loc,
                    });
                    continue;
                };
                let file_name = resolved.to_string_lossy().into_owned();
                let Ok(included) = parser::parse(&src, &file_name, diag) else {
                    out.push(Statement::Include {
                        template: Expression::StringLiteral {
                            value,
                            loc: loc.clone(),
                        },
                        run_once: None,
                        loc,
                    });
                    continue;
                };
                let (init_part, fn_part) = split_included_doc(included);
                let include_base = resolved.parent().unwrap_or(base);
                visited.insert(key.clone());
                let (exp_init, more_a) =
                    expand_stmt_list(init_part, include_base, diag, visited, depth + 1);
                let (exp_fns, more_b) =
                    expand_stmt_list(fn_part, include_base, diag, visited, depth + 1);
                visited.remove(&key);
                out.extend(exp_init);
                hoisted_fns.extend(more_a);
                hoisted_fns.extend(exp_fns);
                hoisted_fns.extend(more_b);
            }
            Statement::Try { body, mut catches, finally, loc } => {
                let mut expand = |stmts| {
                    let (body, functions) = expand_stmt_list(stmts, base, diag, visited, depth);
                    hoisted_fns.extend(functions);
                    body
                };
                let body = expand(body);
                for catch in &mut catches {
                    catch.body = expand(std::mem::take(&mut catch.body));
                }
                let finally = finally.map(expand);
                out.push(Statement::Try { body, catches, finally, loc });
            }
            Statement::FunctionDecl {
                body,
                loc,
                name,
                access,
                return_type,
                output,
                args,
                hint,
                display_name,
                roles,
                is_static,
                is_final,
                is_abstract,
                is_async,
                extra,
            } => {
                let (new_body, nested_fns) =
                    expand_stmt_list(body, base, diag, visited, depth);
                hoisted_fns.extend(nested_fns);
                out.push(Statement::FunctionDecl {
                    name,
                    access,
                    return_type,
                    output,
                    args,
                    body: new_body,
                    hint,
                    display_name,
                    roles,
                    is_static,
                    is_final,
                    is_abstract,
                    is_async,
                    extra,
                    loc,
                });
            }
            other => out.push(other),
        }
    }
    (out, hoisted_fns)
}

fn resolve_include_path(base: &Path, lit: &str) -> Option<PathBuf> {
    let lit = lit.replace('\\', "/");
    let rel = lit.trim_start_matches('/');
    // App-root style (`core/appcfc/…`) or `/…`: walk up from the CFC until found.
    if lit.starts_with('/') || !lit.starts_with('.') {
        let mut dir = Some(base);
        while let Some(d) = dir {
            let p = d.join(rel);
            if p.is_file() {
                return Some(p);
            }
            dir = d.parent();
        }
    }
    let cand = base.join(&lit);
    if cand.is_file() {
        Some(cand)
    } else {
        None
    }
}

fn split_included_doc(doc: Document) -> (Vec<Statement>, Vec<Statement>) {
    match doc {
        Document::Component { decl, .. } => match *decl {
            Statement::ComponentDecl {
                init_body,
                functions,
                ..
            } => (init_body, functions),
            other => (vec![other], vec![]),
        },
        Document::Template { nodes, .. } => {
            let mut init = Vec::new();
            let mut fns = Vec::new();
            for node in nodes {
                match node {
                    TemplateNode::CfTag { stmt, .. } => match *stmt {
                        f @ Statement::FunctionDecl { .. } => fns.push(f),
                        other => init.push(other),
                    },
                    TemplateNode::ScriptBlock { stmts, .. } => {
                        for s in stmts {
                            match s {
                                f @ Statement::FunctionDecl { .. } => fns.push(f),
                                other => init.push(other),
                            }
                        }
                    }
                    TemplateNode::HtmlLiteral { .. } => {}
                }
            }
            (init, fns)
        }
    }
}
