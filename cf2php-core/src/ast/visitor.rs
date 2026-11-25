use crate::ast::nodes::*;

/// A visitor over the CFML AST. Override only the methods you need.
/// Default implementations walk into children automatically.
pub trait Visitor {
    fn visit_document(&mut self, doc: &Document) {
        walk_document(self, doc);
    }

    fn visit_template_node(&mut self, node: &TemplateNode) {
        walk_template_node(self, node);
    }

    fn visit_statement(&mut self, stmt: &Statement) {
        walk_statement(self, stmt);
    }

    fn visit_expression(&mut self, expr: &Expression) {
        walk_expression(self, expr);
    }
}

pub fn walk_document<V: Visitor + ?Sized>(v: &mut V, doc: &Document) {
    match doc {
        Document::Template { nodes, .. } => {
            for node in nodes {
                v.visit_template_node(node);
            }
        }
        Document::Component { decl, .. } => {
            v.visit_statement(decl);
        }
    }
}

pub fn walk_template_node<V: Visitor + ?Sized>(v: &mut V, node: &TemplateNode) {
    match node {
        TemplateNode::HtmlLiteral { .. } => {}
        TemplateNode::CfTag { stmt, .. } => v.visit_statement(stmt),
        TemplateNode::ScriptBlock { stmts, .. } => {
            for stmt in stmts {
                v.visit_statement(stmt);
            }
        }
    }
}

pub fn walk_statement<V: Visitor + ?Sized>(v: &mut V, stmt: &Statement) {
    match stmt {
        Statement::Set { target, value, .. } => {
            v.visit_expression(target);
            v.visit_expression(value);
        }
        Statement::Param { default, .. } => {
            if let Some(d) = default {
                v.visit_expression(d);
            }
        }
        Statement::Output { body, .. } => {
            for node in body {
                v.visit_template_node(node);
            }
        }
        Statement::If {
            condition,
            consequent,
            alternates,
            else_body,
            ..
        } => {
            v.visit_expression(condition);
            for s in consequent {
                v.visit_statement(s);
            }
            for alt in alternates {
                v.visit_expression(&alt.condition);
                for s in &alt.body {
                    v.visit_statement(s);
                }
            }
            if let Some(body) = else_body {
                for s in body {
                    v.visit_statement(s);
                }
            }
        }
        Statement::Loop { kind, body, .. } => {
            match kind {
                LoopKind::Index { from, to, step, .. } => {
                    v.visit_expression(from);
                    v.visit_expression(to);
                    if let Some(s) = step {
                        v.visit_expression(s);
                    }
                }
                LoopKind::List { list, delim, .. } => {
                    v.visit_expression(list);
                    if let Some(d) = delim {
                        v.visit_expression(d);
                    }
                }
                LoopKind::Array { array, .. } => v.visit_expression(array),
                LoopKind::Collection { collection, .. } => v.visit_expression(collection),
                LoopKind::Query { .. } => {}
                LoopKind::Condition { cond } | LoopKind::DoWhile { cond } => {
                    v.visit_expression(cond)
                }
            }
            for s in body {
                v.visit_statement(s);
            }
        }
        Statement::Break { .. } | Statement::Continue { .. } => {}
        Statement::Return { value, .. } | Statement::Return_ { value, .. } => {
            if let Some(e) = value {
                v.visit_expression(e);
            }
        }
        Statement::FunctionDecl { args, body, .. } => {
            for arg in args {
                if let Some(d) = &arg.default {
                    v.visit_expression(d);
                }
            }
            for s in body {
                v.visit_statement(s);
            }
        }
        Statement::ComponentDecl {
            properties,
            functions,
            ..
        } => {
            for p in properties {
                if let Some(d) = &p.default {
                    v.visit_expression(d);
                }
            }
            for f in functions {
                v.visit_statement(f);
            }
        }
        Statement::Try {
            body,
            catches,
            finally,
            ..
        } => {
            for s in body {
                v.visit_statement(s);
            }
            for c in catches {
                for s in &c.body {
                    v.visit_statement(s);
                }
            }
            if let Some(fin) = finally {
                for s in fin {
                    v.visit_statement(s);
                }
            }
        }
        Statement::Throw {
            message,
            detail,
            error_code,
            extended_info,
            ..
        } => {
            if let Some(e) = message {
                v.visit_expression(e);
            }
            if let Some(e) = detail {
                v.visit_expression(e);
            }
            if let Some(e) = error_code {
                v.visit_expression(e);
            }
            if let Some(e) = extended_info {
                v.visit_expression(e);
            }
        }
        Statement::Query { body, datasource, .. } => {
            if let Some(ds) = datasource {
                v.visit_expression(ds);
            }
            for node in body {
                if let QueryBodyNode::QueryParam(p) = node {
                    v.visit_expression(&p.value);
                }
            }
        }
        Statement::Include { template, .. } => v.visit_expression(template),
        Statement::Invoke {
            component,
            arg_collection,
            named_args,
            ..
        } => {
            if let Some(c) = component {
                v.visit_expression(c);
            }
            if let Some(a) = arg_collection {
                v.visit_expression(a);
            }
            for (_, e) in named_args {
                v.visit_expression(e);
            }
        }
        Statement::Abort { status_code, message, .. } => {
            if let Some(e) = status_code {
                v.visit_expression(e);
            }
            if let Some(e) = message {
                v.visit_expression(e);
            }
        }
        Statement::Location { url, .. } => v.visit_expression(url),
        Statement::Lock { name, timeout, body, .. } => {
            if let Some(e) = name {
                v.visit_expression(e);
            }
            if let Some(e) = timeout {
                v.visit_expression(e);
            }
            for s in body {
                v.visit_statement(s);
            }
        }
        Statement::Transaction { body, .. } => {
            for s in body {
                v.visit_statement(s);
            }
        }
        Statement::Http { url, params, .. } => {
            v.visit_expression(url);
            for p in params {
                v.visit_expression(&p.value);
            }
        }
        Statement::File { file, output, source, destination, .. } => {
            if let Some(e) = file { v.visit_expression(e); }
            if let Some(e) = output { v.visit_expression(e); }
            if let Some(e) = source { v.visit_expression(e); }
            if let Some(e) = destination { v.visit_expression(e); }
        }
        Statement::Dump { var, label, .. } => {
            v.visit_expression(var);
            if let Some(e) = label { v.visit_expression(e); }
        }
        Statement::Log { text, .. } => v.visit_expression(text),
        Statement::Expr { expr, .. } => v.visit_expression(expr),
        _ => {}
    }
}

pub fn walk_expression<V: Visitor + ?Sized>(v: &mut V, expr: &Expression) {
    match expr {
        Expression::BinaryOp { lhs, rhs, .. } => {
            v.visit_expression(lhs);
            v.visit_expression(rhs);
        }
        Expression::UnaryOp { expr, .. } => v.visit_expression(expr),
        Expression::FunctionCall { args, .. } => {
            for arg in args {
                match arg {
                    Argument::Positional(e) => v.visit_expression(e),
                    Argument::Named { value, .. } => v.visit_expression(value),
                }
            }
        }
        Expression::MethodCall { object, args, .. } => {
            v.visit_expression(object);
            for arg in args {
                match arg {
                    Argument::Positional(e) => v.visit_expression(e),
                    Argument::Named { value, .. } => v.visit_expression(value),
                }
            }
        }
        Expression::FieldAccess { object, .. } => v.visit_expression(object),
        Expression::Subscript { base, index, .. } => {
            v.visit_expression(base);
            v.visit_expression(index);
        }
        Expression::ArrayLiteral { elements, .. } => {
            for e in elements {
                v.visit_expression(e);
            }
        }
        Expression::StructLiteral { entries, .. } => {
            for (k, val) in entries {
                v.visit_expression(k);
                v.visit_expression(val);
            }
        }
        Expression::Ternary { cond, then_expr, else_expr, .. } => {
            v.visit_expression(cond);
            v.visit_expression(then_expr);
            v.visit_expression(else_expr);
        }
        Expression::Interpolated { parts, .. } => {
            for part in parts {
                if let InterpolatedPart::Expr(e) = part {
                    v.visit_expression(e);
                }
            }
        }
        Expression::Variable { path, .. } => {
            for seg in path {
                if let PathSegment::Index(e) = seg {
                    v.visit_expression(e);
                }
            }
        }
        Expression::Closure { body, .. } => {
            for s in body {
                v.visit_statement(s);
            }
        }
        _ => {}
    }
}
