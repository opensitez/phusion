//! Embedded `runtime/Cf` PHP shims.
//!
//! Source of truth: `phusion-core/runtime/Cf/**` (normal PHP files in git).
//! At `cargo build`, [`include_dir`] embeds that tree into the binary so the
//! transpiler never searches the filesystem for shim paths. Convert writes
//! them out to `phpapp/Cf/`; inline mode prepends selected groups from memory.

use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use include_dir::{include_dir, Dir, File};

/// Full Cf runtime tree baked into the binary.
pub static CF_RUNTIME: Dir<'_> = include_dir!("$CARGO_MANIFEST_DIR/runtime/Cf");

pub(crate) const PHP_RESERVED_CLASS_NAMES: &str =
    include_str!("../runtime/Cf/php-reserved-class-names.txt");

/// Load order for groups (dependencies first). Keep in sync with `bootstrap.php` `$all`.
pub const GROUP_ORDER: &[&str] = &[
    "core",
    "struct",
    "array",
    "date",
    "query",
    "sql",
    "xml",
    "io",
    "media",
    "cache",
    "async",
    "net",
    "auth",
    "crypto",
    "pdf",
    "spreadsheet",
    "report",
    "schedule",
    "search",
    "orm",
    "ui",
    "app",
    "meta",
    "rest",
];

/// How generated PHP obtains the Cf runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RuntimeMode {
    /// Prepend selected groups into the PHP file (tests / single-file).
    #[default]
    Inline,
    /// `require_once` a shared `Cf/bootstrap.php` written next to the app.
    Shared,
}

/// Expand requested groups with their transitive prerequisites (by load order).
pub fn resolve_groups(requested: &[&str]) -> Vec<&'static str> {
    if requested.is_empty() || requested.iter().any(|g| *g == "all" || *g == "*") {
        return GROUP_ORDER.to_vec();
    }
    let want: BTreeSet<&str> = requested.iter().copied().collect();
    GROUP_ORDER
        .iter()
        .copied()
        .filter(|g| want.contains(g))
        .collect()
}

fn group_file(name: &str) -> Option<&'static File<'static>> {
    CF_RUNTIME.get_file(format!("groups/{name}.php"))
}

/// PHP source for `bootstrap.php` from the embedded tree.
pub fn bootstrap_source() -> &'static str {
    CF_RUNTIME
        .get_file("bootstrap.php")
        .and_then(|f| f.contents_utf8())
        .unwrap_or("<?php\n")
}

/// Concatenate group PHP sources for inline prepend (strips each file's `<?php`).
///
/// Wrapped in braced `namespace Cf { ... }` so following page/CFC code can use a
/// separate unbracketed namespace (or stay global) without PHP mix errors.
///
/// Guarded by `CF_RUNTIME_LOADED` so a second generated file that also inlines
/// Cf is a no-op (same flag Shared `bootstrap.php` sets).
pub fn inline_groups(groups: &[&str]) -> String {
    let resolved = resolve_groups(groups);
    // Guard must live *inside* `namespace Cf { }` — PHP rejects `namespace` inside `if`.
    // Same `CF_RUNTIME_LOADED` flag as Shared bootstrap.php.
    let mut out = String::from(
        "<?php\n// Cf runtime (embedded groups, inline mode) — load at most once per request\nnamespace Cf {\nif (!\\defined('CF_RUNTIME_LOADED')) {\n\\define('CF_RUNTIME_LOADED', 1);\n// Optional Composer libs (dompdf, phpspreadsheet, …)\nforeach ([\\dirname(__DIR__) . '/vendor/autoload.php', __DIR__ . '/vendor/autoload.php', __DIR__ . '/Cf/vendor/autoload.php'] as $__cfAutoload) {\n    if (\\is_file($__cfAutoload)) { require_once $__cfAutoload; break; }\n}\nunset($__cfAutoload);\n",
    );
    if resolved.contains(&"app") {
        let names = PHP_RESERVED_CLASS_NAMES.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
        out.push_str(&format!("\\define('PHUSION_PHP_RESERVED_CLASS_NAMES', '{names}');\n"));
    }
    for g in resolved {
        // ORM HQL translator companion (tokenizer/rewrite) before orm façade
        if g == "orm" {
            if let Some(file) = CF_RUNTIME.get_file("groups/orm_hql.php") {
                if let Some(src) = file.contents_utf8() {
                    out.push_str("\n// ---- Cf group: orm_hql ----\n");
                    out.push_str(&strip_group_header(src));
                    out.push('\n');
                }
            }
        }
        let Some(file) = group_file(g) else { continue };
        let Some(src) = file.contents_utf8() else { continue };
        out.push_str("\n// ---- Cf group: ");
        out.push_str(g);
        out.push_str(" ----\n");
        out.push_str(&strip_group_header(src));
        out.push('\n');
    }
    out.push_str("}\n}\n");
    out
}

fn strip_php_open(src: &str) -> &str {
    let t = src.trim_start();
    if let Some(rest) = t.strip_prefix("<?php") {
        rest.trim_start_matches(['\r', '\n', ' '])
    } else {
        src
    }
}

/// Strip `<?php` and the group's `namespace Cf;` (inline wraps one braced `namespace Cf`).
fn strip_group_header(src: &str) -> String {
    let body = strip_php_open(src);
    // Groups may start with a docblock before `namespace Cf;`.
    if let Some(idx) = body.find("namespace Cf;") {
        let after = &body[idx + "namespace Cf;".len()..];
        let mut out = String::new();
        out.push_str(body[..idx].trim_end());
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(after.trim_start_matches(['\r', '\n', ' ']));
        out
    } else {
        body.to_string()
    }
}

/// Write the embedded Cf tree into `output_dir/Cf/` (shared mode).
///
/// `composer.json` is **generated** from `composer.libs.json` (not copied from the
/// embed), so optional Packagist deps stay a single catalog.
pub fn materialize(output_dir: &Path) -> io::Result<()> {
    let dest = output_dir.join("Cf");
    std::fs::create_dir_all(dest.join("groups"))?;
    write_tree(&CF_RUNTIME, &dest)?;
    // No composer.json when the catalog has zero enabled libraries.
    if let Some(composer) = crate::composer_deps::generate_composer_json(
        crate::composer_deps::ComposerJsonKind::RuntimeCf,
    ) {
        std::fs::write(dest.join("composer.json"), composer)?;
    }
    Ok(())
}

fn write_tree(dir: &Dir<'_>, dest: &Path) -> io::Result<()> {
    for file in dir.files() {
        let rel = file.path();
        // Skip hand-checked-in / stale composer.json and never ship vendor.
        if rel.file_name().and_then(|n| n.to_str()) == Some("composer.json") {
            continue;
        }
        if rel.components().any(|c| c.as_os_str() == "vendor") {
            continue;
        }
        let path = dest.join(rel);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, file.contents())?;
    }
    for sub in dir.dirs() {
        if sub.path().file_name().and_then(|n| n.to_str()) == Some("vendor") {
            continue;
        }
        write_tree(sub, dest)?;
    }
    Ok(())
}

fn mac_path_key(p: &Path) -> std::path::PathBuf {
    // macOS: `/var` and `/tmp` are often `/private/var` / `/private/tmp` after canonicalize.
    let s = p.to_string_lossy();
    let s = s
        .replacen("/private/var/", "/var/", 1)
        .replacen("/private/tmp/", "/tmp/", 1);
    std::path::PathBuf::from(s)
}

fn path_depth_under(root: &Path, from_dir: &Path) -> usize {
    let try_depth = |r: &Path, f: &Path| -> Option<usize> {
        f.strip_prefix(r).ok().map(|rel| {
            rel.components()
                .filter(|c| matches!(c, std::path::Component::Normal(_)))
                .count()
        })
    };
    try_depth(root, from_dir)
        .or_else(|| try_depth(&mac_path_key(root), &mac_path_key(from_dir)))
        .unwrap_or(0)
}

/// `require_once` app-root `Cf/bootstrap.php`.
///
/// Prefer `PHUSION_APP` (set by the first bootstrap load / front controller) so nested
/// CFC files don't climb with `dirname(__DIR__, N)`. Fallback keeps cold direct-require working.
pub fn bootstrap_require_expr(app_root: &Path, from_file: &Path) -> String {
    // `from_file` may not exist yet (codegen runs before write) — only require dirs on disk.
    let root = std::fs::canonicalize(app_root).unwrap_or_else(|_| app_root.to_path_buf());
    let from_dir_raw = from_file.parent().unwrap_or(Path::new(""));
    let from_dir = std::fs::canonicalize(from_dir_raw).unwrap_or_else(|_| {
        if from_dir_raw.is_absolute() {
            from_dir_raw.to_path_buf()
        } else {
            root.join(from_dir_raw)
        }
    });
    let depth = path_depth_under(&root, &from_dir);
    if depth == 0 {
        "require_once __DIR__ . '/Cf/bootstrap.php';".to_string()
    } else {
        format!(
            "require_once (\\defined('PHUSION_APP') ? PHUSION_APP : dirname(__DIR__, {})) . '/Cf/bootstrap.php';",
            depth
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embed_contains_groups() {
        for g in GROUP_ORDER {
            assert!(
                group_file(g).is_some(),
                "missing embedded group {g}"
            );
        }
        assert!(CF_RUNTIME.get_file("bootstrap.php").is_some());
    }

    #[test]
    fn inline_includes_core() {
        let s = inline_groups(&["core"]);
        assert!(
            s.contains("class Value") || s.contains("final class Value"),
            "expected Cf\\Value in core group"
        );
    }

    #[test]
    fn inline_is_guarded_like_include_once() {
        let s = inline_groups(&["core"]);
        assert!(
            s.contains("CF_RUNTIME_LOADED")
                && s.contains("namespace Cf {")
                && s.contains("if (!\\defined('CF_RUNTIME_LOADED'))"),
            "inline paste must guard with CF_RUNTIME_LOADED inside namespace Cf:\n{s}"
        );
        // Braced Cf namespace first → caller can add another braced namespace in the same file.
        let ns = s.find("namespace Cf {").expect("Cf namespace");
        let guard = s.find("CF_RUNTIME_LOADED").expect("guard");
        assert!(ns < guard, "namespace Cf must wrap the load guard");
    }

    #[test]
    fn bootstrap_require_uses_dirname_not_globals_or_dotdot() {
        let root = std::env::temp_dir().join(format!("phusion_boot_req_{}", std::process::id()));
        let nested = root.join("includes");
        std::fs::create_dir_all(&nested).unwrap();
        let expr = bootstrap_require_expr(&root, &nested.join("header.php"));
        assert!(
            expr.contains("PHUSION_APP")
                && expr.contains("dirname(__DIR__, 1)")
                && expr.contains("/Cf/bootstrap.php")
                && !expr.contains("../")
                && !expr.contains("GLOBALS"),
            "nested file should prefer PHUSION_APP, fallback dirname: {expr}"
        );
        let top = bootstrap_require_expr(&root, &root.join("index.php"));
        assert!(
            top.contains("__DIR__ . '/Cf/bootstrap.php'")
                && !top.contains("..")
                && !top.contains("GLOBALS"),
            "top-level should use __DIR__: {top}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
