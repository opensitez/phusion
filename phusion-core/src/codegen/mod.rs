pub mod cfc_includes;
mod call_signature;
pub mod emit_ctx;
pub mod expr_gen;
pub mod fn_map;
mod page_functions;
pub mod pdo_dsn;
pub mod php_writer;
pub mod scope_map;
pub mod tag_gen;
pub mod script_gen;
pub mod udf_emit;

use crate::ast::nodes::*;
use crate::cli::Options;
use crate::diagnostics::DiagnosticCollector;
use crate::sourcemap::SourceMap;
use php_writer::PhpWriter;

/// Top-level code generation entry point.
/// Returns the PHP source string and an optional source map.
pub fn generate(
    doc: &Document,
    file_name: &str,
    opts: &Options,
    diag: &mut DiagnosticCollector,
) -> (String, Option<SourceMap>) {
    let mut w = PhpWriter::new(file_name, opts.source_map);

    emit_ctx::cf_usage_reset();
    emit_ctx::set_app_root(opts.app_root.clone());
    emit_ctx::set_current_output(opts.current_output.clone());

    // Emit PHP opening tag (synthetic line — no CFML source location)
    w.writeln("<?php", None);
    w.blank_line();

    match doc {
        Document::Template { nodes, .. } => {
            let wrap_global = matches!(opts.runtime_mode, crate::runtime::RuntimeMode::Inline);
            if !opts.omit_runtime {
                emit_cf_runtime(&mut w, opts, file_name);
                w.blank_line();
            }
            // Braced inline `namespace Cf { }` requires every later top-level block
            // in this file to also be braced (global page body → `namespace { }`).
            // Module bodies use omit_runtime and stay in the caller's scope (no wrap).
            if wrap_global && !opts.omit_runtime {
                w.writeln("namespace {", None);
            }
            if !opts.omit_runtime {
                let source_name = std::path::Path::new(file_name).file_name()
                    .map(|name| name.to_string_lossy())
                    .unwrap_or_default()
                    .replace('\\', "\\\\")
                    .replace('\'', "\\'");
                w.writeln(&format!(
                    "if (!\\Cf\\Kernel::enterTemplate(__FILE__, '{source_name}')) {{ return; }}"
                ), None);
                // Only bind scope locals the page actually reads.
                if udf_emit::template_uses_named_scope(nodes, "application") {
                    w.writeln("$application = \\Cf\\ApplicationScope::bag();", None);
                }
                if udf_emit::template_uses_named_scope(nodes, "request") {
                    w.writeln("$request = \\Cf\\Request::bag();", None);
                }
                w.blank_line();
            }
            page_functions::with_page_functions(nodes, || {
                for node in nodes {
                    emit_template_node(node, &mut w, file_name, diag);
                }
            });
            if wrap_global && !opts.omit_runtime {
                w.writeln("}", None);
            }
        }
        Document::Component { decl, .. } => {
            let source_path = std::path::Path::new(file_name);
            if source_path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("cfc")) {
                let source_name = source_path.file_name().unwrap().to_string_lossy();
                w.writeln(
                    &format!("// Phusion component: {}", serde_json::to_string(&source_name).unwrap()),
                    None,
                );
            }
            let ns = emit_ctx::app_namespace_for_file(file_name);
            let stem = source_path.file_stem()
                .and_then(|s| s.to_str()).unwrap_or_default();
            let class = format!("\\{}\\{}", ns, emit_ctx::php_component_ident(stem));
            let use_shared = matches!(opts.runtime_mode, crate::runtime::RuntimeMode::Shared)
                || opts.app_root.is_some();
            if use_shared {
                // Shared: require_once the one app-root Cf/bootstrap.php.
                w.writeln(&format!("namespace {};", ns), None);
                w.blank_line();
                if !opts.omit_runtime {
                    emit_cf_runtime_shared(&mut w, opts);
                    w.blank_line();
                }
                emit_ctx::with_component_methods(class, doc, || {
                    tag_gen::emit_statement(decl, &mut w, file_name, diag);
                });
            } else {
                // Inline: paste Cf into this file as its own braced namespace, then the
                // component namespace. CF_RUNTIME_LOADED makes a second paste (e.g. page
                // + required CFC both Inline) a no-op — same idea as include_once.
                if !opts.omit_runtime {
                    emit_cf_runtime(&mut w, opts, file_name);
                    w.blank_line();
                }
                w.writeln(&format!("namespace {} {{", ns), None);
                emit_ctx::with_component_methods(class, doc, || {
                    tag_gen::emit_statement(decl, &mut w, file_name, diag);
                });
                w.writeln("}", None);
            }
        }
    }

    w.finish()
}

/// Deliver embedded `runtime/Cf` shims: inline prepend or shared require.
fn emit_cf_runtime(w: &mut PhpWriter, opts: &Options, file_name: &str) {
    use crate::runtime::{self, RuntimeMode};
    let group_refs: Vec<&str> = if opts.runtime_groups.is_empty() {
        vec!["all"]
    } else {
        opts.runtime_groups.iter().map(String::as_str).collect()
    };

    match opts.runtime_mode {
        RuntimeMode::Inline => {
            // Paste into `namespace Cf { if (!CF_RUNTIME_LOADED) { … } }`. Safe to paste
            // into every generated file; the flag dedupes like include_once.
            let block = runtime::inline_groups(&group_refs);
            let body = block
                .strip_prefix("<?php")
                .unwrap_or(block.as_str())
                .trim_start();
            for line in body.lines() {
                w.writeln(line, None);
            }
        }
        RuntimeMode::Shared => emit_cf_runtime_shared(w, opts),
    }
    let _ = file_name;
}

/// `require_once` the single app-root `Cf/bootstrap.php` (deduped by PHP).
fn emit_cf_runtime_shared(w: &mut PhpWriter, opts: &Options) {
    use crate::runtime;
    if let (Some(root), Some(out)) = (opts.app_root.as_ref(), opts.current_output.as_ref()) {
        w.writeln(&runtime::bootstrap_require_expr(root, out), None);
    } else {
        w.writeln("require_once __DIR__ . '/Cf/bootstrap.php';", None);
    }
}


fn emit_template_node(node: &TemplateNode, w: &mut PhpWriter, file: &str, diag: &mut DiagnosticCollector) {
    match node {
        TemplateNode::HtmlLiteral { text, loc } => {
            if emit_ctx::suppress_literal_output() {
                return;
            }
            let text = expr_gen::rewrite_cf_paths_in_text(text);
            let escaped = text.replace('\\', "\\\\").replace('"', "\\\"").replace('$', "\\$");
            w.writeln(&format!("echo \"{}\";", escaped), Some(loc));
        }
        TemplateNode::CfTag { stmt, .. } => {
            tag_gen::emit_statement(stmt, w, file, diag);
        }
        TemplateNode::ScriptBlock { stmts, .. } => {
            for s in stmts {
                script_gen::emit_statement(s, w, file, diag);
            }
        }
    }
}

#[cfg(test)]
mod pdo_codegen_tests {
    use super::*;
    use crate::diagnostics::DiagnosticCollector;
    use std::process::Command;

    fn gen(src: &str) -> String {
        let mut diag = DiagnosticCollector::new();
        let doc = crate::parser::parse(src, "t.cfm", &mut diag).expect("parse");
        let (php, _) = generate(&doc, "t.cfm", &crate::cli::Options::default(), &mut diag);
        php
    }

    #[test]
    fn cfquery_uses_cf_pdo_with_datasource() {
        let php = gen(
            r#"<cfquery name="q" datasource="mydb">SELECT 1</cfquery>"#,
        );
        assert!(
            php.contains("\\Cf\\Datasources::get(") && php.contains("mydb"),
            "expected Datasources::get with datasource, got:\n{php}"
        );
        assert!(
            php.contains("\\Cf\\sql_run("),
            "expected \\Cf\\sql_run helper"
        );
    }

    #[test]
    fn cfquery_without_datasource_passes_null() {
        let php = gen(r#"<cfquery name="q">SELECT 1</cfquery>"#);
        assert!(php.contains("\\Cf\\Datasources::get(null)"));
    }

    #[test]
    fn cfquery_emits_timeout_and_cache_opts() {
        let php = gen(
            r#"<cfquery name="q" datasource="demo" timeout="30" cachedwithin="60">SELECT 1 AS n</cfquery>"#,
        );
        assert!(
            php.contains("'timeout'=>") && php.contains("'cachedWithin'=>"),
            "expected cfquery opts for timeout/cache:\n{php}"
        );
        assert!(
            php.contains("function query_cache_get") || php.contains("\\Cf\\"),
            "expected Cf runtime in prelude:\n{php}"
        );
    }

    #[test]
    fn transaction_uses_cf_pdo() {
        let php = gen(r#"<cftransaction action="begin"></cftransaction>"#);
        assert!(php.contains("\\Cf\\Datasources::get(null)"));
        assert!(php.contains("beginTransaction()"));
    }

    #[test]
    fn cfstoredproc_emits_structured_descriptors() {
        let php = gen(
            r#"<cfstoredproc procedure="sp_demo" datasource="ds" returncode="yes" result="procMeta">
              <cfprocparam type="in" cfsqltype="cf_sql_integer" value="1">
              <cfprocparam type="out" cfsqltype="cf_sql_varchar" variable="outName" maxlength="50">
              <cfprocresult name="rs" resultset="1" maxrows="10">
            </cfstoredproc>"#,
        );
        assert!(php.contains("\\Cf\\storedproc("), "missing helper call:\n{php}");
        assert!(
            php.contains("'resultset'=>1") && php.contains("'maxrows'=>"),
            "expected structured result descriptor:\n{php}"
        );
        assert!(
            php.contains("'maxlength'=>") && php.contains("'dir'=>'out'"),
            "expected param maxlength/dir:\n{php}"
        );
        assert!(
            php.contains("$procmeta = $proc['result']") || php.contains("$procMeta"),
            "expected result meta assignment:\n{php}"
        );
    }

    #[test]
    fn php_dsn_runtime_matches_rust() {
        let php = gen("<cfset x = 1>");
        // Inline emit uses braced namespaces; appended checks must stay inside `namespace { }`.
        let script = format!(
            r#"{php}
namespace {{
$checks = [
  ['mysql', ['driver'=>'mysql','host'=>'db.local','port'=>'3307','database'=>'app'], 'mysql:host=db.local;port=3307;dbname=app;charset=utf8mb4'],
  ['pgsql', ['type'=>'postgresql','host'=>'127.0.0.1','database'=>'cf'], 'pgsql:host=127.0.0.1;port=5432;dbname=cf'],
  ['sqlsrv', ['driver'=>'mssql','server'=>'sql','database'=>'erp'], 'sqlsrv:Server=sql,1433;Database=erp'],
  ['sqlite', ['driver'=>'sqlite','path'=>'/tmp/a.db'], 'sqlite:/tmp/a.db'],
  ['memory', ['driver'=>'sqlite3','path'=>':memory:'], 'sqlite::memory:'],
  ['override', ['driver'=>'mysql','dsn'=>'pgsql:host=x;dbname=y'], 'pgsql:host=x;dbname=y'],
];
foreach ($checks as [$label, $cfg, $want]) {{
  $got = \Cf\dsn($cfg);
  if ($got !== $want) {{ fwrite(STDERR, "$label: got [$got] want [$want]\n"); exit(1); }}
}}
echo "ok\n";
}}
"#
        );
        let dir = std::env::temp_dir().join("phusion_pdo_dsn_smoke");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("dsn_smoke.php");
        std::fs::write(&path, script).expect("write smoke");
        let out = Command::new("php")
            .arg(&path)
            .output()
            .expect("php available for DSN smoke");
        assert!(
            out.status.success(),
            "php smoke failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn script_storedproc_lowers_params() {
        let php = gen(
            r#"<cfscript>
              storedproc procedure="sp_echo_out" datasource="demo" {
                procparam type="in" cfsqltype="cf_sql_varchar" value="SKU-MUG";
                procparam type="out" cfsqltype="cf_sql_varchar" variable="scriptName";
              }
            </cfscript>"#,
        );
        assert!(
            php.contains("'dir'=>'in'") && php.contains("'dir'=>'out'") && php.contains("scriptname"),
            "expected script proc params in emit:\n{php}"
        );
    }

    #[test]
    fn application_cfc_emits_class_and_boot_helpers() {
        let mut diag = DiagnosticCollector::new();
        let src = r#"
        component {
          this.name = "DemoApp";
          this.datasources = { demo = { driver = "MySQL5", host = "127.0.0.1", database = "test", username = "root", password = "" } };
          this.datasource = "demo";
        }
        "#;
        let doc = crate::parser::parse(src, "Application.cfc", &mut diag).expect("parse");
        let (php, _) = generate(&doc, "Application.cfc", &crate::cli::Options::default(), &mut diag);
        assert!(php.contains("namespace App") && php.contains("class Application"), "expected App\\Application:\n{php}");
        assert!(php.contains("$this->datasources"), "expected this.datasources:\n{php}");
        assert!(php.contains("class Kernel") || php.contains("function app_boot"), "expected Cf\\Kernel:\n{php}");
        assert!(php.contains("function run") || php.contains("function app_run"), "expected Kernel::run:\n{php}");
    }

    #[test]
    fn template_calls_app_boot() {
        let php = gen("<cfset x = 1>");
        assert!(
            php.contains("\\Cf\\Kernel::enterTemplate("),
            "templates should enter the request lifecycle:\n{php}"
        );
    }

    #[test]
    fn get_application_settings_maps() {
        let php = gen("<cfset s = getApplicationSettings()>");
        assert!(
            php.contains("\\Cf\\get_application_settings()"),
            "expected getApplicationSettings mapping:\n{php}"
        );
    }

    #[test]
    fn cfapplication_uses_shared_configure() {
        let php = gen(r#"<cfapplication name="TagApp" sessionmanagement="true">"#);
        assert!(
            php.contains("\\Cf\\Config::apply(") && php.contains("'name'=>'TagApp'"),
            "expected cfapplication → Config::apply:\n{php}"
        );
    }

    #[test]
    fn application_cfc_emits_lifecycle_methods() {
        let mut diag = DiagnosticCollector::new();
        let src = r#"
        component {
          this.name = "Life";
          function onApplicationStart() { return true; }
          function onRequestStart(target) { return true; }
          function onRequest(target) { include template=target; }
          function onRequestEnd(target) { }
          function onError(exception, eventName) { }
          function onMissingTemplate(target) { }
        }
        "#;
        let doc = crate::parser::parse(src, "Application.cfc", &mut diag).expect("parse");
        let (php, _) = generate(&doc, "Application.cfc", &crate::cli::Options::default(), &mut diag);
        for m in [
            "onApplicationStart",
            "onRequestStart",
            "onRequest",
            "onRequestEnd",
            "onError",
            "onMissingTemplate",
        ] {
            assert!(
                php.contains(&format!("function {m}")),
                "expected lifecycle method {m}:\n{php}"
            );
        }
        assert!(
            (php.contains("class Kernel") || php.contains("function app_run"))
                && php.contains("onMissingTemplate"),
            "expected lifecycle runtime + hooks:\n{php}"
        );
    }

    #[test]
    fn application_lifecycle_php_smoke() {
        if std::process::Command::new("php")
            .arg("-v")
            .output()
            .map(|o| !o.status.success())
            .unwrap_or(true)
        {
            eprintln!("skip: php not available");
            return;
        }
        let app_root = std::env::temp_dir().join(format!(
            "phusion_lifecycle_smoke_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&app_root);
        std::fs::create_dir_all(&app_root).expect("tmpdir");
        let app_php = app_root.join("Application.php");
        // Minimal hand-written Application + runtime from a transpiled stub.
        let mut diag = DiagnosticCollector::new();
        let src = r#"
        component {
          this.name = "SmokeLife";
          function onApplicationStart() { application.booted = true; return true; }
          function onRequestStart(target) {
            if (findNoCase("abort.", target)) { writeOutput("aborted"); return false; }
            return true;
          }
          function onRequestEnd(target) { writeOutput("|end"); }
          function onError(exception, eventName) { writeOutput("err:" & exception.message); }
          function onMissingTemplate(target) { writeOutput("missing:" & target); }
        }
        "#;
        let doc = crate::parser::parse(src, "Application.cfc", &mut diag).expect("parse");
        let (php, _) = generate(&doc, "Application.cfc", &crate::cli::Options::default(), &mut diag);
        std::fs::write(&app_php, &php).expect("write Application.php");
        std::fs::write(
            app_root.join("ok.php"),
            "<?php echo 'ok';\n",
        )
        .unwrap();
        std::fs::write(
            app_root.join("boom.php"),
            "<?php throw new RuntimeException('boom');\n",
        )
        .unwrap();
        let launcher = app_root.join("run.php");
        let root = app_root.display().to_string().replace('\\', "\\\\").replace('\'', "\\'");
        std::fs::write(
            &launcher,
            format!(
                r#"<?php
$GLOBALS['app_root'] = '{root}';
$GLOBALS['web_root'] = '{root}';
require '{root}/Application.php';
ob_start();
\Cf\Kernel::run('{root}', 'ok.php');
$a = ob_get_clean();
ob_start();
\Cf\Kernel::run('{root}', 'abort.php');
$b = ob_get_clean();
ob_start();
\Cf\Kernel::run('{root}', 'boom.php');
$c = ob_get_clean();
ob_start();
\Cf\Kernel::run('{root}', 'nope.php');
$d = ob_get_clean();
echo "A=$a\nB=$b\nC=$c\nD=$d\n";
if (strpos($a, 'ok') === false || strpos($a, '|end') === false) {{ fwrite(STDERR, "ok path failed: $a\n"); exit(1); }}
if (strpos($b, 'aborted') === false || strpos($b, '|end') !== false) {{ fwrite(STDERR, "abort path failed: $b\n"); exit(1); }}
if (strpos($c, 'err:boom') === false) {{ fwrite(STDERR, "error path failed: $c\n"); exit(1); }}
if (strpos($d, 'missing:nope.php') === false) {{ fwrite(STDERR, "missing path failed: $d\n"); exit(1); }}
echo "lifecycle smoke ok\n";
"#
            ),
        )
        .unwrap();
        let out = std::process::Command::new("php")
            .arg(&launcher)
            .output()
            .expect("run php");
        assert!(
            out.status.success(),
            "lifecycle php smoke failed: {}\n{}",
            String::from_utf8_lossy(&out.stderr),
            String::from_utf8_lossy(&out.stdout)
        );
    }
}
