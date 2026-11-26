pub mod ast;
pub mod cli;
pub mod codegen;
pub mod composer_deps;
pub mod diagnostics;
pub mod error;
pub mod parser;
pub mod runtime;
pub mod sourcemap;

use std::path::Path;

use cli::Options;
use diagnostics::DiagnosticCollector;
use error::TranspileError;
use sourcemap::SourceMap;

/// Transpile a CFML source string to PHP.
/// Returns `(php_source, optional_source_map)`.
/// Diagnostics (errors, warnings, info) are appended to `diag`.
pub fn transpile_str(
    source: &str,
    file_name: &str,
    opts: &Options,
    diag: &mut DiagnosticCollector,
) -> Result<(String, Option<SourceMap>), TranspileError> {
    let doc = parser::parse(source, file_name, diag)?;
    Ok(codegen::generate(&doc, file_name, opts, diag))
}

/// Transpile a single `.cfm` or `.cfc` file, writing PHP to `output_path`.
pub fn transpile_file(
    input_path: &Path,
    output_path: &Path,
    opts: &Options,
    diag: &mut DiagnosticCollector,
) -> Result<(), TranspileError> {
    let source = std::fs::read_to_string(input_path)?;
    let file_name = input_path.to_string_lossy();

    let mut opts = opts.clone();
    opts.current_output = Some(output_path.to_path_buf());

    // Shared mode: ensure the one app-root Cf/ tree exists before emit/require.
    if !opts.dry_run
        && !opts.omit_runtime
        && matches!(opts.runtime_mode, runtime::RuntimeMode::Shared)
    {
        let root = opts
            .app_root
            .clone()
            .or_else(|| output_path.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| Path::new(".").to_path_buf());
        if opts.app_root.is_none() {
            opts.app_root = Some(root.clone());
        }
        runtime::materialize(opts.app_root.as_ref().unwrap())?;
    }

    let (php, source_map) = transpile_str(&source, &file_name, &opts, diag)?;

    if !opts.dry_run {
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(output_path, &php)?;

        if let (true, Some(sm)) = (opts.source_map, source_map) {
            let map_path = output_path.with_extension("php.map");
            std::fs::write(map_path, sm.to_json())?;
        }
    }

    Ok(())
}

/// Transpile all `.cfm`/`.cfc` files under `input_dir` into `output_dir`.
pub fn transpile_dir(
    input_dir: &Path,
    output_dir: &Path,
    opts: &Options,
    diag: &mut DiagnosticCollector,
) -> Result<(), TranspileError> {
    let mut opts = opts.clone();
    // Folder convert: one shared Cf/ tree at app_root (not per package subfolder).
    if opts.app_root.is_none() {
        opts.app_root = Some(output_dir.to_path_buf());
    }
    if matches!(opts.runtime_mode, runtime::RuntimeMode::Inline) {
        opts.runtime_mode = runtime::RuntimeMode::Shared;
    }
    // Materialize exactly once at the app root. Never nest Cf/ under components/.
    if !opts.dry_run && !opts.omit_runtime {
        let root = opts.app_root.as_ref().unwrap();
        runtime::materialize(root)?;
    }

    codegen::emit_ctx::clear_wiring();

    let walker = build_walker(input_dir, opts.recursive);
    let mut found = false;

    for entry in walker {
        found = true;
        let rel = entry.strip_prefix(input_dir).unwrap_or(&entry);
        let out = output_dir.join(rel).with_extension("php");
        transpile_file(&entry, &out, &opts, diag)?;
    }

    if !found {
        return Err(TranspileError::NoInputFiles {
            pattern: input_dir.to_string_lossy().into(),
        });
    }

    if !opts.dry_run {
        write_app_config(output_dir)?;
        write_composer_json(output_dir)?;
    }

    Ok(())
}

/// Emit `config/di.php` + `config/routes.php` from wiring collected during CFC emit.
fn write_app_config(output_dir: &Path) -> Result<(), TranspileError> {
    let di = codegen::emit_ctx::take_di_entries();
    let routes = codegen::emit_ctx::take_routes();
    let config_dir = output_dir.join("config");
    std::fs::create_dir_all(&config_dir)?;

    let mut di_body = String::from("<?php\n/** Generated DI overlay — edit freely. */\nreturn [\n");
    for (fqcn, keys) in &di {
        let class_ref = if fqcn.starts_with('\\') {
            fqcn.clone()
        } else {
            format!("\\{}", fqcn)
        };
        di_body.push_str(&format!("    {}::class => [\n", class_ref));
        for (k, v) in keys {
            let php_v = if v.eq_ignore_ascii_case("true") {
                "true".into()
            } else if v.eq_ignore_ascii_case("false") {
                "false".into()
            } else {
                format!("'{}'", v.replace('\\', "\\\\").replace('\'', "\\'"))
            };
            di_body.push_str(&format!("        '{}' => {},\n", k, php_v));
        }
        di_body.push_str("    ],\n");
    }
    di_body.push_str("];\n");
    std::fs::write(config_dir.join("di.php"), di_body)?;

    let mut routes_body =
        String::from("<?php\n/** Generated REST routes — edit freely. */\nreturn [\n");
    for (method, path, handler, roles) in &routes {
        if roles.is_empty() {
            routes_body.push_str(&format!(
                "    ['{}', '{}', {}],\n",
                method,
                path.replace('\'', "\\'"),
                handler
            ));
        } else {
            let roles_php: Vec<String> = roles
                .split(',')
                .map(|r| r.trim())
                .filter(|r| !r.is_empty())
                .map(|r| format!("'{}'", r.replace('\'', "\\'")))
                .collect();
            routes_body.push_str(&format!(
                "    ['{}', '{}', {}, ['roles' => [{}]]],\n",
                method,
                path.replace('\'', "\\'"),
                handler,
                roles_php.join(", ")
            ));
        }
    }
    routes_body.push_str("];\n");
    std::fs::write(config_dir.join("routes.php"), routes_body)?;
    Ok(())
}

fn write_composer_json(output_dir: &Path) -> Result<(), TranspileError> {
    let path = output_dir.join("composer.json");
    if path.is_file() {
        return Ok(());
    }
    // Only when the catalog has enabled Packagist libs — no empty composer.json.
    let Some(body) =
        composer_deps::generate_composer_json(composer_deps::ComposerJsonKind::App)
    else {
        return Ok(());
    };
    std::fs::write(path, body)?;
    Ok(())
}

fn build_walker(dir: &Path, recursive: bool) -> Vec<std::path::PathBuf> {
    let mut result = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() && recursive {
                result.extend(build_walker(&path, recursive));
            } else if path.is_file() {
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    if ext.eq_ignore_ascii_case("cfm") || ext.eq_ignore_ascii_case("cfc") {
                        result.push(path);
                    }
                }
            }
        }
    }
    result
}
