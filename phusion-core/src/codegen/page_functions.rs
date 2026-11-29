//! Statically linked page functions. Included templates share their caller's PHP scope.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use crate::ast::nodes::*;
use crate::ast::visitor::{walk_expression, walk_statement, Visitor};
use crate::diagnostics::DiagnosticCollector;

use super::{call_signature::CallSignature, emit_ctx};

#[derive(Clone)]
pub(super) struct PageFunction {
    pub php_name: String,
    signature: CallSignature,
    pub captures: Vec<String>,
    pub guard_repeated_include: bool,
}

impl PageFunction {
    pub fn callable(&self) -> String {
        if self.captures.is_empty() {
            format!("'{}'", self.php_name)
        } else {
            format!("${}", self.php_name)
        }
    }

    pub fn direct_call(
        &self,
        args: &[Argument],
        file: &str,
        diag: &mut DiagnosticCollector,
    ) -> Option<String> {
        let args = self.signature.bind(args, file, diag)?;
        let callee = if self.captures.is_empty() {
            self.php_name.clone()
        } else {
            self.callable()
        };
        Some(format!("{callee}({args})"))
    }
}

thread_local! {
    static FUNCTIONS: RefCell<BTreeMap<String, PageFunction>> = const { RefCell::new(BTreeMap::new()) };
}

pub(super) fn with_page_functions<R>(nodes: &[TemplateNode], emit: impl FnOnce() -> R) -> R {
    let symbols = index(nodes);
    FUNCTIONS.with(|functions| {
        let previous = functions.replace(symbols);
        let result = emit();
        functions.replace(previous);
        result
    })
}

pub(super) fn lookup(name: &str) -> Option<PageFunction> {
    FUNCTIONS.with(|functions| functions.borrow().get(&name.to_ascii_lowercase()).cloned())
}

fn index(nodes: &[TemplateNode]) -> BTreeMap<String, PageFunction> {
    let mut declarations = BTreeMap::new();
    visit_unconditional(nodes, &mut |stmt| {
        if let Statement::FunctionDecl { name, .. } = stmt {
            declarations.insert(name.to_ascii_lowercase(), stmt);
        }
    });
    if declarations.is_empty() {
        return BTreeMap::new();
    }

    let mut uses = PageUse::default();
    for node in nodes {
        uses.visit_template_node(node);
    }
    // A function library has no template statements that could call a
    // later declaration before its conditional PHP declaration has run.
    let function_library = nodes.iter().all(|node| match node {
        TemplateNode::CfTag { stmt, .. } => matches!(stmt.as_ref(), Statement::FunctionDecl { .. }),
        TemplateNode::ScriptBlock { stmts, .. } => stmts.iter().all(|stmt| matches!(stmt, Statement::FunctionDecl { .. })),
        TemplateNode::HtmlLiteral { text, .. } => text.trim().is_empty(),
    });
    declarations
        .into_iter()
        .filter_map(|(key, declaration)| {
            let Statement::FunctionDecl {
                name, args, body, ..
            } = declaration
            else {
                return None;
            };
            if uses.variables.contains(&emit_ctx::php_ident(name)) {
                return None;
            }
            let captures = if uses.dynamic_lookup
                || !uses.calls_in_page.contains(&key)
                || uses.uncertain_calls.contains(&key)
                || uses
                    .referenced_variables
                    .contains(&emit_ctx::php_ident(name))
            {
                Vec::new()
            } else {
                capture_page_variables(&uses.variables, args, body)
            };
            let php_name = if captures.is_empty() {
                emit_ctx::register_udf(name)
            } else {
                emit_ctx::php_ident(name)
            };
            Some((
                key,
                PageFunction {
                    php_name,
                    signature: CallSignature::from_formals(args),
                    captures,
                    guard_repeated_include: function_library,
                },
            ))
        })
        .collect()
}

fn visit_unconditional<'a>(nodes: &'a [TemplateNode], visit: &mut impl FnMut(&'a Statement)) {
    fn statement<'a>(stmt: &'a Statement, visit: &mut impl FnMut(&'a Statement)) {
        match stmt {
            Statement::Silent { body, .. } => visit_unconditional(body, visit),
            Statement::Try {
                body,
                catches,
                finally: None,
                ..
            } if catches.is_empty() => {
                for stmt in body {
                    statement(stmt, visit);
                }
            }
            _ => visit(stmt),
        }
    }
    for node in nodes {
        match node {
            TemplateNode::CfTag { stmt, .. } => statement(stmt, visit),
            TemplateNode::ScriptBlock { stmts, .. } => {
                for stmt in stmts {
                    statement(stmt, visit);
                }
            }
            TemplateNode::HtmlLiteral { .. } => {}
        }
    }
}

#[derive(Default)]
struct PageUse {
    depth: usize,
    variables: BTreeSet<String>,
    declarations_seen: BTreeSet<String>,
    calls_in_page: BTreeSet<String>,
    uncertain_calls: BTreeSet<String>,
    referenced_variables: BTreeSet<String>,
    dynamic_lookup: bool,
}

impl Visitor for PageUse {
    fn visit_statement(&mut self, stmt: &Statement) {
        if matches!(stmt, Statement::Include { .. } | Statement::Invoke { .. }) {
            self.dynamic_lookup = true;
        }
        if self.depth == 0 {
            if let Statement::Set {
                target: Expression::Variable { scope, name, .. },
                ..
            } = stmt
            {
                if matches!(scope.as_deref(), None | Some("local" | "variables")) {
                    self.variables.insert(emit_ctx::php_ident(name));
                }
            }
        }
        let declaration = if let Statement::FunctionDecl { name, .. } = stmt {
            if self.depth == 0 {
                self.declarations_seen.insert(name.to_ascii_lowercase());
            }
            true
        } else {
            false
        };
        self.depth += usize::from(declaration);
        walk_statement(self, stmt);
        self.depth -= usize::from(declaration);
    }

    fn visit_expression(&mut self, expr: &Expression) {
        if let Expression::FunctionCall { name, .. } = expr {
            let name = name.to_ascii_lowercase();
            if matches!(
                name.as_str(),
                "invoke" | "evaluate" | "getvariable" | "functionexists"
            ) {
                self.dynamic_lookup = true;
            }
            if self.depth == 0 {
                self.calls_in_page.insert(name.clone());
            }
            if self.depth != 0 || !self.declarations_seen.contains(&name) {
                self.uncertain_calls.insert(name);
            }
        }
        if let Expression::Variable { scope, name, .. } = expr {
            if matches!(scope.as_deref(), None | Some("variables")) {
                self.referenced_variables.insert(emit_ctx::php_ident(name));
            }
        }
        let nested = matches!(
            expr,
            Expression::Closure { .. } | Expression::InlineComponent { .. }
        );
        self.depth += usize::from(nested);
        walk_expression(self, expr);
        self.depth -= usize::from(nested);
    }
}

fn capture_page_variables(
    page: &BTreeSet<String>,
    args: &[ArgumentDecl],
    body: &[Statement],
) -> Vec<String> {
    #[derive(Default)]
    struct References {
        locals: BTreeSet<String>,
        reads: BTreeSet<String>,
        nested: bool,
    }
    impl Visitor for References {
        fn visit_statement(&mut self, stmt: &Statement) {
            match stmt {
                Statement::Set {
                    target:
                        Expression::Variable {
                            scope: Some(scope),
                            name,
                            ..
                        },
                    ..
                } if scope.eq_ignore_ascii_case("local") => {
                    self.locals.insert(emit_ctx::php_ident(name));
                }
                Statement::FunctionDecl { .. } => {
                    self.nested = true;
                    return;
                }
                _ => {}
            }
            walk_statement(self, stmt);
        }
        fn visit_expression(&mut self, expr: &Expression) {
            match expr {
                Expression::Variable { scope, name, .. }
                    if matches!(scope.as_deref(), None | Some("variables")) =>
                {
                    self.reads.insert(emit_ctx::php_ident(name));
                }
                Expression::Closure { .. } | Expression::InlineComponent { .. } => {
                    self.nested = true;
                    return;
                }
                _ => {}
            }
            walk_expression(self, expr);
        }
    }

    let mut references = References::default();
    references
        .locals
        .extend(args.iter().map(|arg| emit_ctx::php_ident(&arg.name)));
    for arg in args {
        if let Some(default) = &arg.default {
            references.visit_expression(default);
        }
    }
    for stmt in body {
        references.visit_statement(stmt);
    }
    if references.nested {
        return Vec::new();
    }
    references
        .reads
        .intersection(page)
        .filter(|name| !references.locals.contains(*name))
        .cloned()
        .collect()
}
