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
        Statement::Output {
            body,
            start_row,
            max_rows,
            ..
        } => {
            if let Some(e) = start_row {
                v.visit_expression(e);
            }
            if let Some(e) = max_rows {
                v.visit_expression(e);
            }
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
        Statement::Switch {
            discriminant,
            cases,
            default,
            ..
        } => {
            v.visit_expression(discriminant);
            for c in cases {
                for val in &c.values {
                    v.visit_expression(val);
                }
                for s in &c.body {
                    v.visit_statement(s);
                }
            }
            if let Some(body) = default {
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
                LoopKind::Query {
                    start_row,
                    end_row,
                    ..
                } => {
                    if let Some(e) = start_row {
                        v.visit_expression(e);
                    }
                    if let Some(e) = end_row {
                        v.visit_expression(e);
                    }
                }
                LoopKind::Condition { cond } | LoopKind::DoWhile { cond } => {
                    v.visit_expression(cond)
                }
                LoopKind::ScriptFor { init, cond, step_value, .. } => {
                    v.visit_expression(init);
                    v.visit_expression(cond);
                    v.visit_expression(step_value);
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
            init_body,
            functions,
            static_body,
            ..
        } => {
            for p in properties {
                if let Some(d) = &p.default {
                    v.visit_expression(d);
                }
            }
            for s in init_body {
                v.visit_statement(s);
            }
            for s in static_body {
                v.visit_statement(s);
            }
            for f in functions {
                v.visit_statement(f);
            }
        }
        Statement::InterfaceDecl { functions, .. } => {
            for f in functions {
                v.visit_statement(f);
            }
        }
        Statement::StaticBlock { body, .. } => {
            for s in body {
                v.visit_statement(s);
            }
        }
        Statement::Property { default, .. } => {
            if let Some(d) = default {
                v.visit_expression(d);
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
        Statement::Query {
            body,
            datasource,
            max_rows,
            timeout,
            username,
            password,
            cached_within,
            cached_after,
            ..
        } => {
            if let Some(ds) = datasource {
                v.visit_expression(ds);
            }
            if let Some(e) = max_rows {
                v.visit_expression(e);
            }
            if let Some(e) = timeout {
                v.visit_expression(e);
            }
            if let Some(e) = username {
                v.visit_expression(e);
            }
            if let Some(e) = password {
                v.visit_expression(e);
            }
            if let Some(e) = cached_within {
                v.visit_expression(e);
            }
            if let Some(e) = cached_after {
                v.visit_expression(e);
            }
            for node in body {
                if let QueryBodyNode::QueryParam(p) = node {
                    v.visit_expression(&p.value);
                    if let Some(e) = &p.max_length {
                        v.visit_expression(e);
                    }
                    if let Some(e) = &p.scale {
                        v.visit_expression(e);
                    }
                }
            }
        }
        Statement::StoredProc {
            procedure,
            datasource,
            params,
            results,
            ..
        } => {
            v.visit_expression(procedure);
            if let Some(ds) = datasource {
                v.visit_expression(ds);
            }
            for p in params {
                if let Some(val) = &p.value {
                    v.visit_expression(val);
                }
                if let Some(e) = &p.max_length {
                    v.visit_expression(e);
                }
                if let Some(e) = &p.scale {
                    v.visit_expression(e);
                }
            }
            for r in results {
                if let Some(e) = &r.max_rows {
                    v.visit_expression(e);
                }
            }
        }
        Statement::DbInfo {
            datasource,
            table,
            pattern,
            dbname,
            ..
        } => {
            if let Some(e) = datasource {
                v.visit_expression(e);
            }
            if let Some(e) = table {
                v.visit_expression(e);
            }
            if let Some(e) = pattern {
                v.visit_expression(e);
            }
            if let Some(e) = dbname {
                v.visit_expression(e);
            }
        }
        Statement::Insert {
            datasource,
            username,
            password,
            ..
        }
        | Statement::Update {
            datasource,
            username,
            password,
            ..
        } => {
            if let Some(e) = datasource {
                v.visit_expression(e);
            }
            if let Some(e) = username {
                v.visit_expression(e);
            }
            if let Some(e) = password {
                v.visit_expression(e);
            }
        }
        Statement::Include { template, .. } => v.visit_expression(template),
        Statement::Module {
            template,
            attribute_collection,
            attributes,
            body,
            ..
        } => {
            v.visit_expression(template);
            if let Some(c) = attribute_collection {
                v.visit_expression(c);
            }
            for (_, e) in attributes {
                v.visit_expression(e);
            }
            for n in body {
                v.visit_template_node(n);
            }
        }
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
        Statement::Sleep { time, .. } => v.visit_expression(time),
        Statement::Xml { variable, body, .. } => {
            v.visit_expression(variable);
            for n in body {
                v.visit_template_node(n);
            }
        }
        Statement::HtmlHead { text, body, .. } => {
            if let Some(e) = text {
                v.visit_expression(e);
            }
            for n in body {
                v.visit_template_node(n);
            }
        }
        Statement::HtmlBody { text, body, .. } => {
            if let Some(e) = text {
                v.visit_expression(e);
            }
            for n in body {
                v.visit_template_node(n);
            }
        }
        Statement::Execute {
            name,
            arguments,
            variable,
            output_file,
            timeout,
            body,
            ..
        } => {
            v.visit_expression(name);
            if let Some(e) = arguments {
                v.visit_expression(e);
            }
            if let Some(e) = variable {
                v.visit_expression(e);
            }
            if let Some(e) = output_file {
                v.visit_expression(e);
            }
            if let Some(e) = timeout {
                v.visit_expression(e);
            }
            for n in body {
                v.visit_template_node(n);
            }
        }
        Statement::Timer { label, body, .. } => {
            if let Some(e) = label {
                v.visit_expression(e);
            }
            for n in body {
                v.visit_template_node(n);
            }
        }
        Statement::Trace {
            text,
            var,
            category,
            body,
            ..
        } => {
            if let Some(e) = text {
                v.visit_expression(e);
            }
            if let Some(e) = var {
                v.visit_expression(e);
            }
            if let Some(e) = category {
                v.visit_expression(e);
            }
            for n in body {
                v.visit_template_node(n);
            }
        }
        Statement::Wddx {
            input,
            output,
            top_level_variable,
            ..
        } => {
            v.visit_expression(input);
            if let Some(e) = output {
                v.visit_expression(e);
            }
            if let Some(e) = top_level_variable {
                v.visit_expression(e);
            }
        }
        Statement::Thread {
            name,
            duration,
            timeout,
            body,
            ..
        } => {
            if let Some(e) = name {
                v.visit_expression(e);
            }
            if let Some(e) = duration {
                v.visit_expression(e);
            }
            if let Some(e) = timeout {
                v.visit_expression(e);
            }
            for n in body {
                v.visit_template_node(n);
            }
        }
        Statement::Zip {
            file,
            source,
            destination,
            entry_path,
            filter,
            variable,
            params,
            ..
        } => {
            v.visit_expression(file);
            for e in [source, destination, entry_path, filter, variable]
                .into_iter()
                .flatten()
            {
                v.visit_expression(e);
            }
            for p in params {
                for e in [&p.source, &p.entry_path, &p.content, &p.filter]
                    .into_iter()
                    .flatten()
                {
                    v.visit_expression(e);
                }
            }
        }
        Statement::Ftp {
            server,
            username,
            password,
            port,
            timeout,
            local_file,
            remote_file,
            directory,
            existing,
            new_name,
            ..
        } => {
            for e in [
                server, username, password, port, timeout, local_file, remote_file, directory,
                existing, new_name,
            ]
            .into_iter()
            .flatten()
            {
                v.visit_expression(e);
            }
        }
        Statement::Ldap {
            server,
            port,
            username,
            password,
            start,
            filter,
            attributes,
            dn,
            ..
        } => {
            v.visit_expression(server);
            for e in [port, username, password, start, filter, attributes, dn]
                .into_iter()
                .flatten()
            {
                v.visit_expression(e);
            }
        }
        Statement::FileUpload {
            url,
            max_files,
            max_file_size,
            extension_filter,
            label,
            ..
        } => {
            for e in [url, max_files, max_file_size, extension_filter, label]
                .into_iter()
                .flatten()
            {
                v.visit_expression(e);
            }
        }
        Statement::Image { attrs, .. }
        | Statement::Feed { attrs, .. }
        | Statement::Spreadsheet { attrs, .. } => {
            for (_, e) in attrs {
                v.visit_expression(e);
            }
        }
        Statement::Service { attrs, body, .. } => {
            for (_, e) in attrs {
                v.visit_expression(e);
            }
            for n in body {
                v.visit_template_node(n);
            }
        }
        Statement::UiWidget { attrs, body, .. } => {
            for (_, e) in attrs {
                v.visit_expression(e);
            }
            for n in body {
                v.visit_template_node(n);
            }
        }
        Statement::ProcessingDirective { body, .. } => {
            for n in body {
                v.visit_template_node(n);
            }
        }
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
        Expression::InlineComponent {
            properties,
            init_body,
            functions,
            static_body,
            ..
        } => {
            for p in properties {
                if let Some(d) = &p.default {
                    v.visit_expression(d);
                }
            }
            for s in init_body {
                v.visit_statement(s);
            }
            for s in static_body {
                v.visit_statement(s);
            }
            for f in functions {
                v.visit_statement(f);
            }
        }
        Expression::New { args, .. } => {
            for arg in args {
                match arg {
                    Argument::Positional(e) => v.visit_expression(e),
                    Argument::Named { value, .. } => v.visit_expression(value),
                }
            }
        }
        _ => {}
    }
}
