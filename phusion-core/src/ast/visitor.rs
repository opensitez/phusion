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
        Statement::Application { attributes, .. } => {
            for (_, value) in attributes {
                v.visit_expression(value);
            }
        }
        Statement::Content { content_type, reset, file, delete_file, filename, variable, .. } => {
            for value in [content_type, reset, file, delete_file, filename, variable].into_iter().flatten() {
                v.visit_expression(value);
            }
        }
        Statement::Set { target, value, .. } => {
            v.visit_expression(target);
            v.visit_expression(value);
        }
        Statement::SetChain { targets, value, .. } => {
            for target in targets {
                v.visit_expression(target);
            }
            v.visit_expression(value);
        }
        Statement::Param { name_expr, default, min, max, .. } => {
            for expr in [name_expr, default, min, max].into_iter().flatten() {
                v.visit_expression(expr);
            }
        }
        Statement::Output {
            body,
            query_expr,
            start_row,
            max_rows,
            group_case_sensitive,
            ..
        } => {
            if let Some(expr) = query_expr {
                v.visit_expression(expr);
            }
            if let Some(e) = start_row {
                v.visit_expression(e);
            }
            if let Some(e) = max_rows {
                v.visit_expression(e);
            }
            if let Some(e) = group_case_sensitive { v.visit_expression(e); }
            for node in body {
                v.visit_template_node(node);
            }
        }
        Statement::SaveContent { variable, body, append, trim, .. } => {
            v.visit_expression(variable);
            for e in [append, trim].into_iter().flatten() {
                v.visit_expression(e);
            }
            for node in body {
                v.visit_template_node(node);
            }
        }
        Statement::Silent { body, .. } => {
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
                if let Some(delimiters) = &c.delimiters {
                    v.visit_expression(delimiters);
                }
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
                    source,
                    start_row,
                    end_row,
                    max_rows,
                    group_case_sensitive,
                    ..
                } => {
                    if let QueryLoopSource::Value(expr) | QueryLoopSource::InterpolatedName(expr) = source {
                        v.visit_expression(expr);
                    }
                    for e in [start_row, end_row, max_rows, group_case_sensitive].into_iter().flatten() {
                        v.visit_expression(e);
                    }
                }
                LoopKind::Times { count } => v.visit_expression(count),
                LoopKind::File { path, start_line, end_line, characters, charset, .. } => {
                    v.visit_expression(path);
                    for e in [start_line, end_line, characters, charset].into_iter().flatten() {
                        v.visit_expression(e);
                    }
                }
                LoopKind::Condition { cond } | LoopKind::DoWhile { cond } => {
                    v.visit_expression(cond)
                }
                LoopKind::ScriptFor { init, cond, step_value, step_target, .. } => {
                    for expr in [init, cond, step_target, step_value].into_iter().flatten() {
                        v.visit_expression(expr);
                    }
                }
            }
            for s in body {
                v.visit_statement(s);
            }
        }
        Statement::Break { .. } | Statement::Continue { .. } | Statement::Retry { .. } => {}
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
        Statement::AppendQuerySql { fragment, .. } => walk_query_body(v, std::slice::from_ref(fragment.as_ref())),
        Statement::Query {
            body,
            datasource,
            attribute_collection,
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
            if let Some(attrs) = attribute_collection {
                v.visit_expression(attrs);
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
            walk_query_body(v, body);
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
            name,
            info_type,
            attribute_collection,
            datasource,
            table,
            pattern,
            dbname,
            ..
        } => {
            for expr in [name, info_type, attribute_collection, datasource, table, pattern, dbname].into_iter().flatten() {
                v.visit_expression(expr);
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
        Statement::Include { template, run_once, .. } => {
            v.visit_expression(template);
            if let Some(e) = run_once { v.visit_expression(e); }
        }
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
            method,
            arg_collection,
            named_args,
            ..
        } => {
            if let Some(c) = component {
                v.visit_expression(c);
            }
            v.visit_expression(method);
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
        Statement::Location { url, status_code, .. } => {
            v.visit_expression(url);
            if let Some(e) = status_code { v.visit_expression(e); }
        }
        Statement::Header { name_expr, value, status_code, status_text, .. } => {
            for expr in [name_expr, value, status_code, status_text].into_iter().flatten() {
                v.visit_expression(expr);
            }
        }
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
        Statement::Http { url, params, options, .. } => {
            v.visit_expression(url);
            for p in params {
                v.visit_expression(&p.value);
            }
            for (_, value) in options {
                v.visit_expression(value);
            }
        }
        Statement::Mail { body, .. } => {
            for node in body { v.visit_template_node(node); }
        }
        Statement::MailPart { media_type, charset, wrap_text, body, .. } => {
            v.visit_expression(media_type);
            for value in [charset, wrap_text].into_iter().flatten() { v.visit_expression(value); }
            for node in body { v.visit_template_node(node); }
        }
        Statement::Timeout { timespan, on_timeout, on_error, body, .. } => {
            for value in [timespan, on_timeout, on_error].into_iter().flatten() { v.visit_expression(value); }
            for node in body { v.visit_template_node(node); }
        }
        Statement::File {
            file, output, source, destination, filefield, nameconflict, accept,
            strict, allowed_extensions, ..
        } => {
            for e in [
                file, output, source, destination, filefield, nameconflict, accept,
                strict, allowed_extensions,
            ].into_iter().flatten() {
                v.visit_expression(e);
            }
        }
        Statement::Dump { var, label, .. } => {
            v.visit_expression(var);
            if let Some(e) = label { v.visit_expression(e); }
        }
        Statement::Log { text, .. } => v.visit_expression(text),
        Statement::Expr { expr, .. } | Statement::Emit { expr, .. } => v.visit_expression(expr),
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

fn walk_query_body<V: Visitor + ?Sized>(v: &mut V, body: &[QueryBodyNode]) {
    for node in body {
        match node {
            QueryBodyNode::QueryParam(param) => {
                v.visit_expression(&param.value);
                if let Some(expr) = &param.max_length {
                    v.visit_expression(expr);
                }
                if let Some(expr) = &param.scale {
                    v.visit_expression(expr);
                }
            }
            QueryBodyNode::Conditional { branches, otherwise } => {
                for (condition, body) in branches {
                    v.visit_expression(condition);
                    walk_query_body(v, body);
                }
                walk_query_body(v, otherwise);
            }
            QueryBodyNode::SqlExpression(expr) => v.visit_expression(expr),
            QueryBodyNode::Control(stmt) => v.visit_statement(stmt),
            QueryBodyNode::SqlLiteral(_) => {}
        }
    }
}

pub fn walk_expression<V: Visitor + ?Sized>(v: &mut V, expr: &Expression) {
    match expr {
        Expression::BinaryOp { lhs, rhs, .. } => {
            v.visit_expression(lhs);
            v.visit_expression(rhs);
        }
        Expression::UnaryOp { expr, .. } => v.visit_expression(expr),
        Expression::FunctionCall { args, .. } | Expression::StaticMethodCall { args, .. } => {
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
        Expression::New { dynamic_name, args, .. } => {
            if let Some(name) = dynamic_name {
                v.visit_expression(name);
            }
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
