use crate::runtime::RuntimeMode;

/// Runtime options passed to the transpiler core.
#[derive(Debug, Clone)]
pub struct Options {
    pub recursive: bool,
    pub dry_run: bool,
    pub strict: bool,
    pub format: DiagnosticFormat,
    pub source_map: bool,
    pub php_target: PhpVersion,
    /// How Cf shims are delivered into generated PHP.
    pub runtime_mode: RuntimeMode,
    /// Cf groups to include (`["all"]` or e.g. `["core","struct"]`). Empty = all.
    pub runtime_groups: Vec<String>,
    /// App root used to compute shared `require_once` paths (folder convert).
    pub app_root: Option<std::path::PathBuf>,
    /// Output path of the file being generated (for relative Cf bootstrap requires).
    pub current_output: Option<std::path::PathBuf>,
    /// Skip embedding/requiring the Cf runtime (CFC requires, on-the-fly modules).
    pub omit_runtime: bool,
    /// Copy common web assets (css/js/images/fonts/…) alongside converted PHP.
    pub copy_assets: bool,
    /// Copy every non-`.cfm`/`.cfc` file (skips `.git`, `node_modules`, etc.).
    pub copy_all: bool,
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
            runtime_mode: RuntimeMode::Inline,
            runtime_groups: Vec::new(),
            app_root: None,
            current_output: None,
            omit_runtime: false,
            copy_assets: false,
            copy_all: false,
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
