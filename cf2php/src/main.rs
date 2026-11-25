use clap::Parser;
use std::path::PathBuf;

use cf2php_core::cli::{DiagnosticFormat, Options};
use cf2php_core::diagnostics::DiagnosticCollector;

#[derive(Parser, Debug)]
#[command(name = "cf2php", version, about = "ColdFusion to PHP transpiler")]
struct Args {
    /// Input file, directory, or glob pattern
    #[arg(long, short)]
    input: PathBuf,

    /// Output file or directory
    #[arg(long, short)]
    output: Option<PathBuf>,

    /// Recurse into subdirectories
    #[arg(long, short)]
    recursive: bool,

    /// Parse and validate without writing output files
    #[arg(long)]
    dry_run: bool,

    /// Treat warnings as errors
    #[arg(long)]
    strict: bool,

    /// Diagnostic output format
    #[arg(long, default_value = "text")]
    format: String,

    /// Write .php.map source map files alongside output
    #[arg(long)]
    source_map: bool,

    /// Do not embed/require the Cf runtime (on-the-fly module bodies only)
    #[arg(long)]
    omit_runtime: bool,

    /// Use shared Cf/bootstrap.php (require_once) instead of inlining the runtime
    #[arg(long)]
    shared: bool,

    /// App root for shared Cf/ materialization and relative require_once paths
    #[arg(long)]
    app_root: Option<PathBuf>,
}

fn main() {
    let args = Args::parse();

    let format = match args.format.as_str() {
        "json" => DiagnosticFormat::Json,
        _ => DiagnosticFormat::Text,
    };

    let runtime_mode = if args.shared || args.app_root.is_some() {
        cf2php_core::runtime::RuntimeMode::Shared
    } else {
        cf2php_core::runtime::RuntimeMode::Inline
    };

    let opts = Options {
        recursive: args.recursive,
        dry_run: args.dry_run,
        strict: args.strict,
        format,
        source_map: args.source_map,
        omit_runtime: args.omit_runtime,
        runtime_mode,
        app_root: args.app_root,
        ..Options::default()
    };

    let mut diag = DiagnosticCollector::new();
    let mut io_error = false;

    let result = if args.input.is_dir() {
        let output_dir = args.output.unwrap_or_else(|| args.input.clone());
        cf2php_core::transpile_dir(&args.input, &output_dir, &opts, &mut diag)
    } else {
        let output = args.output.unwrap_or_else(|| args.input.with_extension("php"));
        cf2php_core::transpile_file(&args.input, &output, &opts, &mut diag)
    };

    if let Err(e) = result {
        match e {
            cf2php_core::error::TranspileError::Io(_) => {
                eprintln!("IO error: {}", e);
                io_error = true;
            }
            _ => {
                eprintln!("Error: {}", e);
            }
        }
    }

    // Print diagnostics
    let diag_output = match format {
        DiagnosticFormat::Json => diag.render_json(),
        DiagnosticFormat::Text => diag.render_text(),
    };
    if !diag_output.trim().is_empty() {
        eprint!("{}", diag_output);
    }

    // Exit code
    let code = if io_error {
        3
    } else {
        diag.exit_code(opts.strict)
    };
    std::process::exit(code);
}
