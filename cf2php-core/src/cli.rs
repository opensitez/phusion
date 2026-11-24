/// Runtime options passed to the transpiler core.
#[derive(Debug, Clone)]
pub struct Options {
    pub recursive: bool,
    pub dry_run: bool,
    pub strict: bool,
    pub format: DiagnosticFormat,
    pub source_map: bool,
    pub php_target: PhpVersion,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            recursive: false,
            dry_run: false,
            strict: false,
            format: DiagnosticFormat::Text,
            source_map: false,
            php_target: PhpVersion::Php81,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagnosticFormat {
    Text,
    Json,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhpVersion {
    Php81,
}
