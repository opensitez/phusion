//! Build script: pest rerun + sync `runtime/composer.json` from the libs catalog.
fn main() {
    println!("cargo:rerun-if-changed=cfml.pest");
    println!("cargo:rerun-if-changed=runtime/Cf");
    println!("cargo:rerun-if-changed=runtime/composer.libs.json");

    // Keep runtime/composer.json in sync with enabled catalog libs (or remove it).
    if let Err(e) = sync_runtime_composer_json() {
        println!("cargo:warning=could not sync runtime/composer.json: {e}");
    }
}

fn sync_runtime_composer_json() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = std::path::PathBuf::from(std::env::var("CARGO_MANIFEST_DIR")?);
    let catalog_path = manifest.join("runtime/composer.libs.json");
    let out_path = manifest.join("runtime/composer.json");
    let raw = std::fs::read_to_string(&catalog_path)?;
    let cat: Catalog = serde_json::from_str(&raw)?;

    let enabled: Vec<&Lib> = cat.libraries.iter().filter(|l| l.enabled).collect();
    if enabled.is_empty() {
        // No Packagist deps → do not keep a composer.json around.
        if out_path.is_file() {
            let _ = std::fs::remove_file(&out_path);
        }
        return Ok(());
    }

    let mut require = String::from(format!("    \"php\": \"{}\"", escape(&cat.php)));
    for lib in &enabled {
        require.push_str(",\n");
        require.push_str(&format!(
            "    \"{}\": \"{}\"",
            escape(&lib.package),
            escape(&lib.version)
        ));
    }

    let body = format!(
        r#"{{
  "name": "phusion/runtime",
  "description": "Generated from composer.libs.json — do not edit require by hand",
  "require": {{
{require}
  }},
  "config": {{
    "sort-packages": true
  }}
}}
"#
    );
    let prev = std::fs::read_to_string(&out_path).unwrap_or_default();
    if prev != body {
        std::fs::write(&out_path, body)?;
    }
    Ok(())
}

#[derive(serde::Deserialize)]
struct Catalog {
    php: String,
    libraries: Vec<Lib>,
}

#[derive(serde::Deserialize)]
struct Lib {
    package: String,
    version: String,
    #[serde(default)]
    enabled: bool,
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}
