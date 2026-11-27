/// One-shot binary to generate golden .php fixture files from .cfm fixtures.
/// Run with: cargo run --bin gen_fixtures
use std::fs;
use std::path::Path;

use phusion_core::{cli::Options, diagnostics::DiagnosticCollector, transpile_str};

fn main() {
    let fixtures_dir = Path::new("phusion-core/tests/fixtures");
    let opts = Options::default();

    let entries: Vec<_> = fs::read_dir(fixtures_dir)
        .expect("fixtures dir missing")
        .flatten()
        .filter(|e| {
            e.path().extension().and_then(|x| x.to_str()) == Some("cfm")
                || e.path().extension().and_then(|x| x.to_str()) == Some("cfc")
        })
        .collect();

    if entries.is_empty() {
        println!("No .cfm/.cfc files found in {:?}", fixtures_dir);
        return;
    }

    for entry in entries {
        let cfm_path = entry.path();
        let php_path = cfm_path.with_extension("php");

        if php_path.exists() {
            println!("SKIP (already exists): {:?}", php_path);
            continue;
        }

        let source = fs::read_to_string(&cfm_path).expect("cannot read cfm");
        let file_name = cfm_path.to_string_lossy();
        let mut diag = DiagnosticCollector::new();

        match transpile_str(&source, &file_name, &opts, &mut diag) {
            Ok((php, _)) => {
                fs::write(&php_path, &php).expect("cannot write php");
                println!("GENERATED: {:?}", php_path);
                if !diag.render_text().trim().is_empty() {
                    print!("  diagnostics:\n{}", diag.render_text());
                }
            }
            Err(e) => {
                eprintln!("ERROR {:?}: {}", cfm_path, e);
                eprintln!("{}", diag.render_text());
            }
        }
    }
}
