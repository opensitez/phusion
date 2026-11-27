//! Optional Composer libraries for the Cf runtime.
//!
//! Source of truth: `runtime/composer.libs.json` (list of feature → packagist package).
//! One generated `composer.json` is produced from the **enabled** entries — for converted
//! apps and for the shared `Cf/` tree. Do not hand-maintain parallel composer.json require
//! blocks; add a row to the catalog instead (and set `"enabled": true` when wired).

use serde::Deserialize;

const CATALOG_JSON: &str = include_str!("../runtime/composer.libs.json");

#[derive(Debug, Clone, Deserialize)]
pub struct ComposerCatalog {
    pub php: String,
    pub libraries: Vec<ComposerLibrary>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ComposerLibrary {
    pub id: String,
    pub package: String,
    pub version: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub enabled: bool,
}

/// Parsed catalog (panics only if the embedded JSON is invalid — a build bug).
pub fn catalog() -> ComposerCatalog {
    serde_json::from_str(CATALOG_JSON).expect("runtime/composer.libs.json must be valid JSON")
}

/// Enabled Packagist requirements (`package` → `version`).
pub fn enabled_requires() -> Vec<(String, String)> {
    catalog()
        .libraries
        .into_iter()
        .filter(|l| l.enabled)
        .map(|l| (l.package, l.version))
        .collect()
}

/// True when at least one catalog library is enabled (a Composer file is warranted).
pub fn has_enabled_libraries() -> bool {
    catalog().libraries.iter().any(|l| l.enabled)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComposerJsonKind {
    /// Converted application root (`App\` PSR-4 + requires).
    App,
    /// Shared `Cf/composer.json` with `vendor-dir: ../vendor` (keeps vendor out of Cf/).
    RuntimeCf,
    /// Dev install at `phusion-core/runtime/` (`composer install -d runtime`).
    RuntimeDev,
}

/// Generate a single composer.json body from the enabled catalog entries.
///
/// Returns `None` when nothing is enabled — callers must **not** write a file.
pub fn generate_composer_json(kind: ComposerJsonKind) -> Option<String> {
    let cat = catalog();
    let requires: Vec<(String, String)> = cat
        .libraries
        .iter()
        .filter(|l| l.enabled)
        .map(|l| (l.package.clone(), l.version.clone()))
        .collect();
    if requires.is_empty() {
        return None;
    }

    let (name, description, vendor_dir, autoload_app) = match kind {
        ComposerJsonKind::App => (
            "app/converted",
            "phusion converted application",
            None,
            true,
        ),
        ComposerJsonKind::RuntimeCf => (
            "phusion/runtime-cf",
            "Cf runtime optional Composer deps (generated from composer.libs.json)",
            Some("../vendor"),
            false,
        ),
        ComposerJsonKind::RuntimeDev => (
            "phusion/runtime",
            "Cf runtime optional Composer deps (generated from composer.libs.json)",
            None,
            false,
        ),
    };

    let mut out = String::new();
    out.push_str("{\n");
    out.push_str(&format!("  \"name\": \"{}\",\n", name));
    out.push_str(&format!(
        "  \"description\": \"{}\",\n",
        escape_json(description)
    ));
    out.push_str("  \"require\": {\n");
    out.push_str(&format!("    \"php\": \"{}\"", escape_json(&cat.php)));
    for (pkg, ver) in &requires {
        out.push_str(",\n");
        out.push_str(&format!(
            "    \"{}\": \"{}\"",
            escape_json(pkg),
            escape_json(ver)
        ));
    }
    out.push_str("\n  }");
    if autoload_app {
        out.push_str(",\n  \"autoload\": {\n");
        out.push_str("    \"psr-4\": {\n");
        out.push_str("      \"App\\\\\": \"\"\n");
        out.push_str("    }\n");
        out.push_str("  }");
    }
    out.push_str(",\n  \"config\": {\n");
    if let Some(vd) = vendor_dir {
        out.push_str(&format!("    \"vendor-dir\": \"{}\",\n", escape_json(vd)));
    }
    out.push_str("    \"sort-packages\": true\n");
    out.push_str("  }\n");
    out.push_str("}\n");
    Some(out)
}

fn escape_json(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_pdf_enabled() {
        let c = catalog();
        let pdf = c.libraries.iter().find(|l| l.id == "pdf").expect("pdf");
        assert!(pdf.enabled);
        assert_eq!(pdf.package, "dompdf/dompdf");
    }

    #[test]
    fn spreadsheet_listed_and_enabled() {
        let c = catalog();
        let s = c
            .libraries
            .iter()
            .find(|l| l.id == "spreadsheet")
            .expect("spreadsheet");
        assert!(s.enabled);
        assert_eq!(s.package, "phpoffice/phpspreadsheet");
    }

    #[test]
    fn generated_app_json_includes_enabled_only() {
        let body = generate_composer_json(ComposerJsonKind::App).expect("libs enabled");
        assert!(body.contains("dompdf/dompdf"));
        assert!(body.contains("phpoffice/phpspreadsheet"));
        assert!(body.contains("App\\\\"));
    }

    #[test]
    fn runtime_cf_json_sets_vendor_dir() {
        let body = generate_composer_json(ComposerJsonKind::RuntimeCf).expect("pdf enabled");
        assert!(body.contains("\"vendor-dir\": \"../vendor\""));
        assert!(body.contains("dompdf/dompdf"));
    }

    #[test]
    fn has_enabled_when_pdf_on() {
        assert!(has_enabled_libraries());
    }
}
