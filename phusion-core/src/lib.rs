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

/// Transpile a single `.cfm`, `.cfc`, or `.cfs` file, writing PHP to `output_path`.
pub fn transpile_file(
    input_path: &Path,
    output_path: &Path,
    opts: &Options,
    diag: &mut DiagnosticCollector,
) -> Result<(), TranspileError> {
    transpile_file_impl(input_path, output_path, opts, diag, true)
}

fn transpile_file_impl(
    input_path: &Path,
    output_path: &Path,
    opts: &Options,
    diag: &mut DiagnosticCollector,
    materialize_runtime: bool,
) -> Result<(), TranspileError> {
    let doc = prepare_source(input_path, diag)?;
    emit_source(&doc, input_path, output_path, opts, diag, materialize_runtime)
}

fn prepare_source(input_path: &Path, diag: &mut DiagnosticCollector) -> Result<ast::nodes::Document, TranspileError> {
    let source = std::fs::read_to_string(input_path)?;
    let mut doc = parser::parse(&source, &input_path.to_string_lossy(), diag)?;
    if is_component_file(input_path) {
        codegen::cfc_includes::expand_component_static_includes(&mut doc, input_path, diag);
    }
    Ok(doc)
}

fn is_component_file(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| ext.eq_ignore_ascii_case("cfc"))
}

fn emit_source(
    doc: &ast::nodes::Document,
    input_path: &Path,
    output_path: &Path,
    opts: &Options,
    diag: &mut DiagnosticCollector,
    materialize_runtime: bool,
) -> Result<(), TranspileError> {
    let mut opts = opts.clone();
    opts.current_output = Some(output_path.to_path_buf());

    // Shared mode: ensure the one app-root Cf/ tree exists before emit/require.
    if matches!(opts.runtime_mode, runtime::RuntimeMode::Shared) {
        let root = opts
            .app_root
            .clone()
            .or_else(|| output_path.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| Path::new(".").to_path_buf());
        if opts.app_root.is_none() {
            opts.app_root = Some(root.clone());
        }
        if materialize_runtime && !opts.dry_run && !opts.omit_runtime {
            runtime::materialize(opts.app_root.as_ref().unwrap())?;
        }
    }

    let (php, source_map) = codegen::generate(doc, &input_path.to_string_lossy(), &opts, diag);

    if !opts.dry_run {
        if let Some(parent) = output_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(output_path, &php)?;

        if input_path.file_name().is_some_and(|name| name.to_string_lossy().to_ascii_lowercase().ends_with(".xml.cfm")) {
            if let Some(root) = &opts.app_root {
                let relative = codegen::emit_ctx::strip_prefix_flexible(output_path, root)
                    .unwrap_or_else(|| output_path.file_name().unwrap_or_default().into());
                let source_copy = root.join(".phusion/raw").join(relative);
                std::fs::create_dir_all(source_copy.parent().unwrap())?;
                std::fs::copy(input_path, source_copy)?;
            }
        }

        if let (true, Some(sm)) = (opts.source_map, source_map) {
            let map_path = output_path.with_extension("php.map");
            std::fs::write(map_path, sm.to_json())?;
        }
    }

    Ok(())
}

/// Transpile all CFML sources under `input_dir` into `output_dir`.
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
    if walker.is_empty() {
        return Err(TranspileError::NoInputFiles {
            pattern: input_dir.to_string_lossy().into(),
        });
    }

    // Territory map: every converted file → its PHP output (disambiguate .cfm/.cfc clashes).
    let outputs = plan_output_paths(input_dir, &walker)?;
    codegen::emit_ctx::set_source_root(Some(input_dir.to_path_buf()));
    codegen::emit_ctx::set_output_package(opts.app_root.as_ref().unwrap(), output_dir);
    let include_map = build_include_map(input_dir, &outputs);
    codegen::emit_ctx::set_include_map(include_map);

    // Component declarations must be known before emitting a caller, regardless of file order.
    let mut components = std::collections::BTreeMap::new();
    for (entry, relative_output) in &outputs {
        if is_component_file(entry) {
            let doc = prepare_source(entry, diag);
            if let Ok(doc) = &doc {
                let class = codegen::emit_ctx::linked_component_class(relative_output);
                codegen::emit_ctx::index_component_methods(&class, doc);
            }
            components.insert(entry, doc);
        }
    }

    let mut file_failures = 0usize;
    for (entry, rel_php) in &outputs {
        let out = output_dir.join(rel_php);
        let result = match components.remove(entry) {
            Some(doc) => doc.and_then(|doc| emit_source(&doc, entry, &out, &opts, diag, false)),
            None => transpile_file_impl(entry, &out, &opts, diag, false),
        };
        match result {
            Ok(()) => {}
            Err(e) => {
                file_failures += 1;
                let msg = e.to_string();
                diag.error(
                    diagnostics::codes::E001,
                    &entry.to_string_lossy(),
                    1,
                    1,
                    &format!("transpile failed (continuing): {msg}"),
                );
                if !opts.dry_run {
                    if let Some(parent) = out.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let stub = format!(
                        "<?php\n// Phusion: failed to transpile {}\nthrow new \\RuntimeException({});\n",
                        entry.display(),
                        php_single_quote(&msg)
                    );
                    let _ = std::fs::write(&out, stub);
                }
            }
        }
    }

    codegen::emit_ctx::clear_component_methods();
    codegen::emit_ctx::clear_include_map();
    codegen::emit_ctx::set_source_root(None);
    if !opts.dry_run {
        // Include paths are resolved at transpile time into real PHP paths.
        // Never write config/include_map.php.
        write_app_config(output_dir)?;
        write_composer_json(output_dir)?;
        if opts.copy_assets || opts.copy_all {
            copy_sidecar_files(input_dir, output_dir, &opts)?;
        }
    }

    if file_failures > 0 {
        eprintln!(
            "phusion: {file_failures} file(s) failed transpile (stubs written); see diagnostics"
        );
    }
    Ok(())
}

fn php_single_quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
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
                if skip_dir_name(&path) {
                    continue;
                }
                result.extend(build_walker(&path, recursive));
            } else if path.is_file() && is_cf_source(&path) {
                result.push(path);
            }
        }
    }
    result
}

fn skip_dir_name(path: &Path) -> bool {
    matches!(
        path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase().as_str(),
        ".git" | ".svn" | ".hg" | "node_modules" | "vendor" | "target" | ".phusion"
    )
}

/// Extensions copied with `--assets` (and included under `--all`).
const ASSET_EXTENSIONS: &[&str] = &[
    "css", "scss", "sass", "less", "js", "mjs", "cjs", "map", "ts", "jsx", "tsx",
    "html", "htm", "shtml",
    "jpg", "jpeg", "png", "gif", "webp", "ico", "svg", "avif", "bmp", "tif", "tiff",
    "woff", "woff2", "ttf", "otf", "eot",
    "mp3", "mp4", "webm", "wav", "ogg", "m4a",
    "pdf", "txt", "md", "csv", "tsv",
    "xml", "xsl", "xsd", "json", "yaml", "yml", "toml", "ini", "conf", "cfg", "properties",
    "wasm", "swf",
];

const ASSET_BASENAMES: &[&str] = &[".htaccess", "robots.txt", "favicon.ico", "crossdomain.xml"];

fn is_asset_file(path: &Path) -> bool {
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if ASSET_BASENAMES
            .iter()
            .any(|b| name.eq_ignore_ascii_case(b))
        {
            return true;
        }
    }
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| {
            ASSET_EXTENSIONS
                .iter()
                .any(|a| ext.eq_ignore_ascii_case(a))
        })
        .unwrap_or(false)
}

fn is_cf_source(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "cfm" | "cfc" | "cfs"))
        .unwrap_or(false)
}

/// Walk non-CF files to copy (`--assets` / `--all`).
fn build_sidecar_walker(dir: &Path, recursive: bool, copy_all: bool) -> Vec<std::path::PathBuf> {
    let mut result = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if skip_dir_name(&path) {
                    continue;
                }
                // Never copy a nested generated Cf/ runtime into the output.
                if path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.eq_ignore_ascii_case("Cf"))
                {
                    continue;
                }
                if recursive {
                    result.extend(build_sidecar_walker(&path, recursive, copy_all));
                }
            } else if path.is_file() {
                if is_cf_source(&path) {
                    continue;
                }
                if copy_all || is_asset_file(&path) {
                    result.push(path);
                }
            }
        }
    }
    result
}

/// Collect directories to recreate (including empty ones), respecting skip rules.
fn collect_dirs(dir: &Path, recursive: bool) -> Vec<std::path::PathBuf> {
    let mut result = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if skip_dir_name(&path) {
                continue;
            }
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("Cf"))
            {
                continue;
            }
            result.push(path.clone());
            if recursive {
                result.extend(collect_dirs(&path, recursive));
            }
        }
    }
    result
}

fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

/// Copy non-CF sidecars into the output tree (`--assets` / `--all`), and recreate empty folders.
fn copy_sidecar_files(
    input_dir: &Path,
    output_dir: &Path,
    opts: &Options,
) -> Result<(), TranspileError> {
    // Preserve directory structure (including empty dirs) under --assets/--all.
    for dir in collect_dirs(input_dir, opts.recursive) {
        let rel = dir.strip_prefix(input_dir).unwrap_or(&dir);
        let out = output_dir.join(rel);
        if same_path(&dir, &out) {
            continue;
        }
        std::fs::create_dir_all(&out)?;
    }

    let files = build_sidecar_walker(input_dir, opts.recursive, opts.copy_all);
    for entry in files {
        let rel = entry.strip_prefix(input_dir).unwrap_or(&entry);
        let out = output_dir.join(rel);
        if same_path(&entry, &out) {
            continue; // in-place convert — already there
        }
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let name = entry
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("");
        if name.eq_ignore_ascii_case(".htaccess")
            || name.eq_ignore_ascii_case("web.config")
            || name.eq_ignore_ascii_case("nginx.conf")
        {
            let raw = std::fs::read_to_string(&entry).unwrap_or_default();
            let rewritten = rewrite_front_controller_rules(&raw);
            std::fs::write(&out, rewritten)?;
        } else {
            std::fs::copy(&entry, &out)?;
        }
    }
    copy_commandbox_default_rewrites(input_dir, output_dir)?;
    Ok(())
}

fn copy_commandbox_default_rewrites(input: &Path, output: &Path) -> std::io::Result<()> {
    if same_path(input, output)
        || !input.join("index.cfm").is_file()
        || !output.join("index.php").is_file()
        || input.join(".htaccess").exists()
        || output.join(".htaccess").exists() {
        return Ok(());
    }
    let config = match std::fs::read_to_string(input.join("server.json")) {
        Ok(config) => config,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let Ok(config) = serde_json::from_str::<serde_json::Value>(&config) else { return Ok(()) };
    let rewrites = &config["web"]["rewrites"];
    if rewrites["enable"].as_bool() != Some(true)
        || rewrites["config"].as_str().is_some_and(|path| !path.is_empty()) {
        return Ok(());
    }
    std::fs::write(output.join(".htaccess"), r#"# Phusion generated these rules from CommandBox web.rewrites.enable.
<IfModule mod_rewrite.c>
    RewriteEngine On
    RewriteCond %{REQUEST_FILENAME} !-f
    RewriteCond %{REQUEST_FILENAME} !-d
    RewriteRule ^(?!index\.php(?:/|$))(.+)$ index.php/$1 [END,B,BNP,BNE=/]
</IfModule>
"#)
}

/// Rewrite `index.cfm` front-controller references to `index.php` in web-server configs.
fn rewrite_front_controller_rules(content: &str) -> String {
    let mut out = content.to_string();
    for (from, to) in [
        ("index.cfm", "index.php"),
        ("Index.cfm", "index.php"),
        ("INDEX.CFM", "index.php"),
        (".cfm", ".php"),
    ] {
        // Only apply bare `.cfm` → `.php` for rewrite rule files carefully:
        // first three handle index; last is broad — skip broad if it would smash non-index.
        if from == ".cfm" {
            continue;
        }
        out = out.replace(from, to);
    }
    // Common RewriteRule extensions and DirectoryIndex.
    out = out.replace("\\.cfm", "\\.php");
    out = out.replace(".cfm$", ".php$");
    out
}

/// Decide output `.php` relative paths. Same-folder `Foo.cfm` + `Foo.cfc` →
/// `Foo.php` + `Foo.class.php` (page keeps the URL stem).
/// A same-stem script template uses `Foo.cfs.php`.
fn plan_output_paths(
    input_dir: &Path,
    files: &[std::path::PathBuf],
) -> Result<Vec<(std::path::PathBuf, String)>, TranspileError> {
    use std::collections::{BTreeMap, BTreeSet};
    // dir/stem (lowercase) → list of (entry, ext_lower, rel_cf)
    let mut by_stem: BTreeMap<String, Vec<(std::path::PathBuf, String, String)>> = BTreeMap::new();
    for entry in files {
        let rel = entry
            .strip_prefix(input_dir)
            .unwrap_or(entry)
            .to_string_lossy()
            .replace('\\', "/");
        let path = Path::new(&rel);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("file")
            .to_lowercase();
        let parent = path
            .parent()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let key = if parent.is_empty() {
            stem
        } else {
            format!("{parent}/{stem}")
        };
        by_stem
            .entry(key)
            .or_default()
            .push((entry.clone(), ext, rel));
    }

    let mut planned: Vec<(std::path::PathBuf, String)> = Vec::new();
    let mut used_out: BTreeSet<String> = BTreeSet::new();

    for (_stem_key, mut group) in by_stem {
        group.sort_by(|a, b| a.2.to_lowercase().cmp(&b.2.to_lowercase()));
        let has_cfm = group.iter().any(|(_, e, _)| e == "cfm");
        let has_cfc = group.iter().any(|(_, e, _)| e == "cfc");
        let clash = has_cfm && has_cfc;

        for (entry, ext, rel) in group {
            let path = Path::new(&rel);
            let parent = path.parent().map(|p| p.to_string_lossy().replace('\\', "/"));
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("file");
            // URLs stay stem.php for pages. On clash, CFC → stem.class.php.
            let file_name = if ext == "cfs" && (has_cfm || has_cfc) {
                format!("{stem}.cfs.php")
            } else if clash && ext == "cfc" {
                format!("{stem}.class.php")
            } else {
                format!("{stem}.php")
            };
            let php_rel = match parent {
                Some(p) if !p.is_empty() => format!("{p}/{file_name}"),
                _ => file_name,
            };
            let php_key = php_rel.to_lowercase();
            if !used_out.insert(php_key) {
                return Err(TranspileError::OutputCollision {
                    message: format!(
                        "'{}' and another file both map to '{}'. Rename one before converting.",
                        rel, php_rel
                    ),
                });
            }
            planned.push((entry, php_rel));
        }
    }

    planned.sort_by(|a, b| a.1.to_lowercase().cmp(&b.1.to_lowercase()));
    Ok(planned)
}

/// Build CF-rel → PHP-rel include map for every file in this convert pass.
fn build_include_map(
    input_dir: &Path,
    outputs: &[(std::path::PathBuf, String)],
) -> std::collections::BTreeMap<String, String> {
    use std::collections::BTreeMap;
    let mut map = BTreeMap::new();
    let mut basenames: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (entry, php_rel) in outputs {
        let rel = entry
            .strip_prefix(input_dir)
            .unwrap_or(entry)
            .to_string_lossy()
            .replace('\\', "/");
        let rel_l = rel.to_lowercase();
        let php_l = php_rel.to_lowercase();
        map.insert(rel_l.clone(), php_rel.clone());
        map.insert(php_l.clone(), php_rel.clone());
        // Full stem key (path without extension) → this php. On clash, last insert
        // wins for bare stem; prefer explicit .cfm/.cfc keys for includes.
        if let Some((stem, _)) = rel_l.rsplit_once('.') {
            // Only set bare stem when unambiguous later.
            let _ = stem;
        }
        if let Some(base) = Path::new(&rel_l).file_name() {
            basenames
                .entry(base.to_string_lossy().to_string())
                .or_default()
                .push(php_rel.clone());
        }
        if let Some(base) = Path::new(&php_l).file_name() {
            basenames
                .entry(base.to_string_lossy().to_string())
                .or_default()
                .push(php_rel.clone());
        }
        // Always keep exact CF path keys (foo.cfm vs foo.cfc).
        map.insert(rel_l, php_rel.clone());
    }
    for (base, paths) in basenames {
        let mut uniq = paths;
        uniq.sort();
        uniq.dedup();
        if uniq.len() == 1 {
            map.insert(base, uniq[0].clone());
        }
    }
    map
}

