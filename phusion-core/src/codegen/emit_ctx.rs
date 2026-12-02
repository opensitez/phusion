//! Scoped codegen flags (e.g. emitting inside a CFC class body) and Cf group usage.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use crate::ast::nodes::{AccessModifier, PropertyDecl};
use super::call_signature::CallSignature;

thread_local! {
    static MAIL_PARTS: RefCell<Option<String>> = const { RefCell::new(None) };
    static OUTPUT_GROUP: RefCell<Option<(String, String, String)>> = const { RefCell::new(None) };
    static PRESERVE_TEMPLATE_PATHS: Cell<bool> = const { Cell::new(false) };
    static IN_CLASS: Cell<bool> = const { Cell::new(false) };
    /// Class currently being emitted has a `static { }` body → `__cfEnsureStatic`.
    static HAS_STATIC_INIT: Cell<bool> = const { Cell::new(false) };
    static IN_STATIC_METHOD: Cell<bool> = const { Cell::new(false) };
    static IN_FUNCTION: Cell<u32> = const { Cell::new(0) };
    static BREAK_TARGETS: RefCell<Vec<BreakTarget>> = const { RefCell::new(Vec::new()) };
    static RETRY_TARGET: RefCell<Option<String>> = const { RefCell::new(None) };
    static USES_LOCAL_BAG: Cell<bool> = const { Cell::new(false) };
    static STATIC_INIT_FIELDS: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
    static LOOP_TMP: Cell<u32> = const { Cell::new(0) };
    /// Nesting depth of `<cfsetting enablecfoutputonly="true">` (lexical, compile-time).
    static OUTPUT_ONLY: Cell<u32> = const { Cell::new(0) };
    /// Nesting depth of `<cfoutput>` bodies currently being emitted.
    static IN_CFOUTPUT: Cell<u32> = const { Cell::new(0) };
    static QUERY_ROWS: RefCell<Vec<(u32, String, String)>> = const { RefCell::new(Vec::new()) };
    /// Stack of PHP throwable variable names for nested catch/rethrow (e.g. `$__cf_ex`).
    static CATCH_THROWABLES: RefCell<Vec<String>> = RefCell::new(Vec::new());
    static CF_GROUPS: RefCell<BTreeSet<&'static str>> = RefCell::new(BTreeSet::new());
    static APP_ROOT: RefCell<Option<PathBuf>> = RefCell::new(None);
    /// CFML input root (folder convert) — used for getCurrentTemplatePath after include expand.
    static SOURCE_ROOT: RefCell<Option<PathBuf>> = RefCell::new(None);
    static CURRENT_OUTPUT: RefCell<Option<PathBuf>> = RefCell::new(None);
    /// App-relative prefix when a folder conversion writes into an app subtree.
    static OUTPUT_PACKAGE: RefCell<String> = const { RefCell::new(String::new()) };
    /// CF UDF name (lowercase) → PHP function name (may be renamed to avoid PHP builtins).
    static UDFS: RefCell<BTreeMap<String, String>> = RefCell::new(BTreeMap::new());
    /// Active function's CF returntype for coerce_return (empty = none).
    static RETURN_COERCE: RefCell<Vec<Option<String>>> = RefCell::new(Vec::new());
    /// DI entries for config/di.php: FQCN → map of keys (singleton, …).
    static DI_ENTRIES: RefCell<BTreeMap<String, BTreeMap<String, String>>> =
        RefCell::new(BTreeMap::new());
    /// REST routes for config/routes.php: (method, path, handler_php, roles_csv).
    static ROUTES: RefCell<Vec<(String, String, String, String)>> = RefCell::new(Vec::new());
    /// Folder-convert include map: lowercase CF/rel key → app-relative `.php` path.
    static INCLUDE_MAP: RefCell<BTreeMap<String, String>> = RefCell::new(BTreeMap::new());
    static COMPONENTS: RefCell<BTreeMap<String, ComponentSymbols>> = const { RefCell::new(BTreeMap::new()) };
    static CURRENT_COMPONENT: RefCell<Option<(String, ComponentSymbols)>> = const { RefCell::new(None) };
    /// Simple numeric consts seen in the current emit scope (`depth = 3`) for include folding.
    static FOLD_NUMS: RefCell<BTreeMap<String, f64>> = RefCell::new(BTreeMap::new());
    /// Formals in the method being emitted: lowercase key → source spelling (`configBean`).
    static FORMALS: RefCell<BTreeMap<String, String>> = RefCell::new(BTreeMap::new());
    /// Declaration order of formals (PHP idents) for `argumentCollection=Arguments` expand.
    static FORMALS_ORDER: RefCell<Vec<String>> = RefCell::new(Vec::new());
    /// `var` / `local.` names in the current function: lowercase → source spelling.
    static LOCALS: RefCell<BTreeMap<String, String>> = RefCell::new(BTreeMap::new());
    static HAS_COMPUTED_CAPTURE: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn with_mail_parts<R>(target: &str, emit: impl FnOnce() -> R) -> R {
    let previous = MAIL_PARTS.with(|state| state.replace(Some(target.to_owned())));
    let result = emit();
    MAIL_PARTS.with(|state| state.replace(previous));
    result
}

pub(super) fn mail_parts_target() -> Option<String> {
    MAIL_PARTS.with(|state| state.borrow().clone())
}

pub(super) fn with_query_group<R>(group: Option<(&str, &str, &str)>, emit: impl FnOnce() -> R) -> R {
    let group = group.map(|(query, first, last)| (query.to_owned(), first.to_owned(), last.to_owned()));
    let previous = OUTPUT_GROUP.with(|state| state.replace(group));
    let result = emit();
    OUTPUT_GROUP.with(|state| state.replace(previous));
    result
}

pub(super) fn query_group() -> Option<(String, String, String)> {
    OUTPUT_GROUP.with(|state| state.borrow().clone())
}

pub(super) fn with_preserved_template_paths<R>(emit: impl FnOnce() -> R) -> R {
    PRESERVE_TEMPLATE_PATHS.with(|state| {
        let previous = state.replace(true);
        let result = emit();
        state.set(previous);
        result
    })
}

pub(super) fn preserves_template_paths() -> bool {
    PRESERVE_TEMPLATE_PATHS.with(Cell::get)
}

/// CF identifier → canonical lowercase PHP identifier.
/// CF is case-insensitive; recasing at transpile time means no runtime case-fold soup.
/// `$` is a legal CF argument name (common for scope facades) but not a PHP variable
/// name, so it becomes `__dollar`.
pub fn php_ident(cf_name: &str) -> String {
    if cf_name == "$" || cf_name.is_empty() {
        return "__dollar".to_string();
    }
    let n = cf_name.to_lowercase();
    // A template can define `variables.this`; PHP reserves `$this` for the receiver.
    if n == "this" {
        return "__cf_this".to_string();
    }
    if n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return n;
    }
    n.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Struct/array key from a CF string literal: identifier-like → lowercase
/// (`Foo`/`FOO`/`foo` → `foo`). Paths / punctuation (`/plugins`) keep spelling.
pub fn php_struct_key(key: &str) -> String {
    if key.is_empty() {
        return key.to_string();
    }
    if key
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_')
    {
        return key.to_lowercase();
    }
    key.to_string()
}

/// Case-insensitive formal lookup key (same as php_ident now).
pub fn php_ident_key(cf_name: &str) -> String {
    php_ident(cf_name)
}

/// PHP function names that cannot be redeclared — UDFs with these names are renamed.
const PHP_FN_CONFLICTS: &[&str] = &[
    "count", "next", "each", "key", "current", "reset", "end", "prev", "pos", "sizeof",
    "list", "sort", "compact", "extract", "array", "unset", "isset", "empty", "eval",
    "print", "printf", "sprintf", "die", "exit", "include", "require", "echo",
    "length", "range", "mail", "header", "time", "date", "round", "ceil", "floor",
    "abs", "min", "max", "sqrt", "log", "exp", "sin", "cos", "tan", "pow", "rand",
    "trim", "ltrim", "rtrim", "strlen", "substr", "strpos", "strstr", "str_replace",
    "explode", "implode", "join", "chr", "ord", "number_format", "is_array", "is_string",
    "is_numeric", "is_bool", "is_object", "is_null", "intval", "floatval", "strval",
    "define", "defined", "constant", "func_num_args", "func_get_args", "call_user_func",
    "pack", "unpack", "link", "symlink", "readlink", "tmpdir", "tempnam", "tmpfile",
    "fclose", "fopen", "fread", "fwrite", "fgets", "file", "copy", "rename", "unlink",
    "mkdir", "rmdir", "chdir", "getcwd", "sleep", "usleep", "microtime", "gettimeofday",
];

/// Run `f` with `in_class` set for the duration of the call.
pub fn with_in_class<R>(in_class: bool, f: impl FnOnce() -> R) -> R {
    IN_CLASS.with(|c| {
        let prev = c.replace(in_class);
        let out = f();
        c.set(prev);
        out
    })
}

pub fn in_class() -> bool {
    IN_CLASS.with(|c| c.get())
}

/// Run `f` while marking whether the current class has a static initializer.
pub fn with_static_init<R>(has: bool, f: impl FnOnce() -> R) -> R {
    HAS_STATIC_INIT.with(|c| {
        let prev = c.replace(has);
        let out = f();
        c.set(prev);
        out
    })
}

pub fn has_static_init() -> bool {
    HAS_STATIC_INIT.with(|c| c.get())
}

pub(super) fn with_static_init_fields<R>(fields: BTreeSet<String>, emit: impl FnOnce() -> R) -> R {
    let previous = STATIC_INIT_FIELDS.with(|active| active.replace(fields));
    let result = emit();
    STATIC_INIT_FIELDS.with(|active| active.replace(previous));
    result
}

pub(super) fn static_initializer_slot(name: &str) -> bool {
    !is_local(name) && !is_formal(name)
        && STATIC_INIT_FIELDS.with(|fields| fields.borrow().contains(&php_ident(name)))
}

pub fn with_static_method<R>(is_static: bool, f: impl FnOnce() -> R) -> R {
    IN_STATIC_METHOD.with(|c| {
        let previous = c.replace(is_static);
        let result = f();
        c.set(previous);
        result
    })
}

pub fn in_static_method() -> bool {
    IN_STATIC_METHOD.with(Cell::get)
}

/// Nesting depth of FunctionDecl emit (page UDFs and nested script functions).
pub fn with_in_function<R>(f: impl FnOnce() -> R) -> R {
    with_in_function_ret(None, f)
}

/// Like `with_in_function`, plus optional CF returntype for clean `coerce_return` emit.
pub fn with_in_function_ret<R>(return_coerce: Option<String>, f: impl FnOnce() -> R) -> R {
    IN_FUNCTION.with(|c| {
        let prev = c.get();
        c.set(prev + 1);
        RETURN_COERCE.with(|s| s.borrow_mut().push(return_coerce));
        let out = with_break_target(false, f);
        RETURN_COERCE.with(|s| {
            s.borrow_mut().pop();
        });
        c.set(prev);
        out
    })
}

pub(super) fn with_break_target<R>(enabled: bool, emit: impl FnOnce() -> R) -> R {
    if enabled {
        return with_loop_break_target(None, emit);
    }
    let previous = BREAK_TARGETS.with(|targets| targets.take());
    let result = with_retry_target(None, emit);
    BREAK_TARGETS.with(|targets| targets.replace(previous));
    result
}

struct BreakTarget {
    is_loop: bool,
    label: Option<String>,
}

fn with_jump_target<R>(target: BreakTarget, emit: impl FnOnce() -> R) -> R {
    BREAK_TARGETS.with(|targets| targets.borrow_mut().push(target));
    let result = emit();
    BREAK_TARGETS.with(|targets| targets.borrow_mut().pop());
    result
}

pub(super) fn with_loop_break_target<R>(label: Option<&str>, emit: impl FnOnce() -> R) -> R {
    with_jump_target(BreakTarget { is_loop: true, label: label.map(str::to_owned) }, emit)
}

pub(super) fn with_switch_break_target<R>(emit: impl FnOnce() -> R) -> R {
    with_jump_target(BreakTarget { is_loop: false, label: None }, emit)
}

pub(super) fn jump_level(label: Option<&str>, is_continue: bool) -> Option<usize> {
    BREAK_TARGETS.with(|targets| {
        targets.borrow().iter().rev().position(|target| match label {
            Some(label) => target.label.as_deref().is_some_and(|name| name.eq_ignore_ascii_case(label)),
            None => !is_continue || target.is_loop,
        }).map(|index| index + 1)
    })
}

pub(super) fn with_retry_target<R>(label: Option<&str>, emit: impl FnOnce() -> R) -> R {
    let previous = RETRY_TARGET.with(|target| target.replace(label.map(str::to_owned)));
    let result = emit();
    RETRY_TARGET.with(|target| target.replace(previous));
    result
}

pub(super) fn retry_target() -> Option<String> {
    RETRY_TARGET.with(|target| target.borrow().clone())
}

pub fn in_function() -> bool {
    IN_FUNCTION.with(|c| c.get() > 0)
}

pub(super) fn with_udf_scopes<R>(computed_capture: bool, local_bag: bool, emit: impl FnOnce() -> R) -> R {
    HAS_COMPUTED_CAPTURE.with(|flag| {
        let previous = flag.replace(computed_capture);
        let result = USES_LOCAL_BAG.with(|bag| {
            let previous = bag.replace(local_bag);
            let result = emit();
            bag.set(previous);
            result
        });
        flag.set(previous);
        result
    })
}

pub(super) fn uses_local_bag() -> bool {
    USES_LOCAL_BAG.with(Cell::get)
}

pub(super) fn has_computed_capture() -> bool {
    HAS_COMPUTED_CAPTURE.with(Cell::get)
}

/// CF returntype string for the function body being emitted, if coercion is needed.
pub fn current_return_coerce() -> Option<String> {
    RETURN_COERCE.with(|s| s.borrow().last().cloned().flatten())
}

/// Unique temp name for nested cfloop/for bindings (avoids shared shared loop binders).
pub fn next_loop_tmp(prefix: &str) -> String {
    LOOP_TMP.with(|c| {
        let id = c.get();
        c.set(id.wrapping_add(1));
        format!("{}_{}", prefix, id)
    })
}

/// cfsetting enablecfoutputonly=true/false → increment / decrement the nesting counter.
pub fn output_only_set(enabled: bool) {
    OUTPUT_ONLY.with(|c| {
        if enabled {
            c.set(c.get() + 1);
        } else {
            c.set(c.get().saturating_sub(1));
        }
    });
}

/// Run `f` while emitting a `<cfoutput>` body (literals always visible).
pub fn with_cfoutput<R>(f: impl FnOnce() -> R) -> R {
    IN_CFOUTPUT.with(|c| c.set(c.get() + 1));
    let r = f();
    IN_CFOUTPUT.with(|c| c.set(c.get().saturating_sub(1)));
    r
}

/// True when template literals outside `<cfoutput>` must be suppressed.
pub fn suppress_literal_output() -> bool {
    OUTPUT_ONLY.with(|c| c.get() > 0) && IN_CFOUTPUT.with(|c| c.get() == 0)
}

/// Expose the current query row to unscoped reads in this PHP function.
pub(super) fn with_query_row<R>(query: &str, row: &str, emit: impl FnOnce() -> R) -> R {
    let depth = IN_FUNCTION.with(Cell::get);
    QUERY_ROWS.with(|rows| rows.borrow_mut().push((depth, query.to_owned(), row.to_owned())));
    let result = emit();
    QUERY_ROWS.with(|rows| rows.borrow_mut().pop());
    result
}

pub(super) fn query_variable(name: &str, fallback: String) -> String {
    let depth = IN_FUNCTION.with(Cell::get);
    QUERY_ROWS.with(|rows| {
        rows.borrow().iter().filter(|(scope, _, _)| *scope == depth)
            .fold(fallback, |fallback, (_, query, row)| {
                let fallback = match name {
                    "currentrow" => format!("{query}['currentrow']"),
                    "recordcount" => format!("\\Cf\\query_record_count({query})"),
                    "columnlist" => format!("\\Cf\\query_column_list({query})"),
                    _ => fallback,
                };
                format!("(array_key_exists('{name}', {row}) ? {row}['{name}'] : {fallback})")
            })
    })
}

/// Push a catch throwable PHP var for the duration of `f` (rethrow reads the top).
pub fn with_catch_throwable<R>(php_var: &str, f: impl FnOnce() -> R) -> R {
    CATCH_THROWABLES.with(|s| s.borrow_mut().push(php_var.to_string()));
    let out = f();
    CATCH_THROWABLES.with(|s| {
        s.borrow_mut().pop();
    });
    out
}

/// Innermost catch throwable PHP variable (`$__cf_ex`), if any.
pub fn current_catch_throwable() -> Option<String> {
    CATCH_THROWABLES.with(|s| s.borrow().last().cloned())
}

/// Clear Cf group usage for the current generate() pass.
pub fn cf_usage_reset() {
    OUTPUT_ONLY.with(|c| c.set(0));
    IN_CFOUTPUT.with(|c| c.set(0));
    CATCH_THROWABLES.with(|s| s.borrow_mut().clear());
    CF_GROUPS.with(|g| g.borrow_mut().clear());
    UDFS.with(|u| u.borrow_mut().clear());
}

/// Register a page/component UDF; returns the PHP function name to emit.
pub fn register_udf(cf_name: &str) -> String {
    let key = cf_name.to_lowercase();
    let php = if PHP_FN_CONFLICTS.contains(&key.as_str()) {
        format!("cf_udf_{}", key)
    } else {
        // Keep original spelling for readability when safe; PHP function names are case-insensitive.
        cf_name.to_string()
    };
    UDFS.with(|u| {
        u.borrow_mut().insert(key, php.clone());
    });
    php
}

/// PHP name for a declared UDF, if any.
pub fn lookup_udf(cf_name: &str) -> Option<String> {
    let key = cf_name.to_lowercase();
    UDFS.with(|u| u.borrow().get(&key).cloned())
}

pub fn is_udf(cf_name: &str) -> bool {
    lookup_udf(cf_name).is_some()
}

/// Set app root for the current generate() pass (used for `App\` namespaces).
pub fn set_app_root(root: Option<PathBuf>) {
    APP_ROOT.with(|r| *r.borrow_mut() = root);
}

pub fn set_source_root(root: Option<PathBuf>) {
    SOURCE_ROOT.with(|r| *r.borrow_mut() = root);
}

pub fn source_root() -> Option<PathBuf> {
    SOURCE_ROOT.with(|r| r.borrow().clone())
}

pub fn set_current_output(path: Option<PathBuf>) {
    CURRENT_OUTPUT.with(|p| *p.borrow_mut() = path);
}

pub fn current_output() -> Option<PathBuf> {
    CURRENT_OUTPUT.with(|p| p.borrow().clone())
}

pub fn app_root() -> Option<PathBuf> {
    APP_ROOT.with(|r| r.borrow().clone())
}

pub fn set_output_package(root: &Path, output: &Path) {
    let relative = strip_prefix_flexible(output, root).unwrap_or_default();
    OUTPUT_PACKAGE.with(|prefix| {
        *prefix.borrow_mut() = relative.to_string_lossy().replace('\\', "/");
    });
}

fn app_relative_output(path: &str) -> String {
    OUTPUT_PACKAGE.with(|prefix| {
        let prefix = prefix.borrow();
        if prefix.is_empty() { path.to_owned() } else { format!("{prefix}/{path}") }
    })
}

fn lookup_app_path(path: &str) -> Option<String> {
    OUTPUT_PACKAGE.with(|prefix| {
        let prefix = prefix.borrow().to_ascii_lowercase();
        let path = normalize_include_key(path);
        let path = if prefix.is_empty() { &path } else { path.strip_prefix(&prefix)?.strip_prefix('/')? };
        INCLUDE_MAP.with(|map| map.borrow().get(path).cloned())
    })
}

/// Map a CFML source path to a `PHUSION_APP`-relative `.php` path for template-path builtins.
pub fn app_rel_template_path(cf_file: &str) -> Option<String> {
    let path = PathBuf::from(cf_file);
    let rel = if let Some(root) = source_root() {
        strip_prefix_flexible(&path, &root)?
    } else {
        // Single-file convert: keep only a trailing app-ish suffix if present.
        let norm = cf_file.replace('\\', "/");
        let markers = [
            "/core/",
            "/admin/",
            "/config/",
            "/modules/",
            "/themes/",
            "/sites/",
            "/plugins/",
        ];
        let mut found = None;
        for m in markers {
            if let Some(i) = norm.rfind(m) {
                found = Some(norm[i + 1..].to_string());
                break;
            }
        }
        PathBuf::from(found?)
    };
    let mut s = app_relative_output(&rel.to_string_lossy().replace('\\', "/"));
    if let Some(stripped) = s.strip_suffix(".cfm") {
        s = format!("{stripped}.php");
    } else if let Some(stripped) = s.strip_suffix(".CFM") {
        s = format!("{stripped}.php");
    } else if let Some(stripped) = s.strip_suffix(".cfc") {
        s = format!("{stripped}.php");
    } else if let Some(stripped) = s.strip_suffix(".CFC") {
        s = format!("{stripped}.php");
    }
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

/// PHP namespace for a CFC under `App\` from path relative to app output root.
/// `Application.php` at app root → `App`; `components/Cart.php` → `App\components`.
pub fn app_namespace_for_file(file: &str) -> String {
    let out = CURRENT_OUTPUT.with(|p| p.borrow().clone());
    let path = out.unwrap_or_else(|| PathBuf::from(file));
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let parent = path.parent().unwrap_or_else(|| Path::new(""));

    let rel_parent = if let Some(root) = app_root() {
        strip_prefix_flexible(parent, &root).unwrap_or_else(|| package_dirs_only(parent))
    } else {
        package_dirs_only(parent)
    };

    // Root Application.cfc → App\ (Kernel hooks). Nested Application.cfc
    // (config/, core/mura/, sites/, …) keep their package namespace.
    if stem.eq_ignore_ascii_case("Application") && rel_parent.as_os_str().is_empty() {
        return "App".to_string();
    }

    let mut parts: Vec<String> = Vec::new();
    for c in rel_parent.components() {
        if let std::path::Component::Normal(s) = c {
            let seg = s.to_string_lossy();
            if !seg.is_empty() && seg != "." {
                parts.push(seg.into_owned());
            }
        }
    }
    if parts.is_empty() {
        "App".to_string()
    } else {
        format!("App\\{}", parts.join("\\"))
    }
}

pub(crate) fn strip_prefix_flexible(path: &Path, root: &Path) -> Option<PathBuf> {
    path.strip_prefix(root)
        .ok()
        .map(|p| p.to_path_buf())
        .or_else(|| {
            let a = std::fs::canonicalize(path).ok()?;
            let b = std::fs::canonicalize(root).ok()?;
            a.strip_prefix(b).ok().map(|p| p.to_path_buf())
        })
}

/// When output isn't under app_root yet, keep only likely package folders (e.g. `components`).
fn package_dirs_only(parent: &Path) -> PathBuf {
    let comps: Vec<String> = parent
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if comps.is_empty() {
        return PathBuf::new();
    }
    // Prefer trailing `components` / `lib` / `includes` style segment.
    if let Some(last) = comps.last() {
        return PathBuf::from(last.clone());
    }
    PathBuf::new()
}

/// Absolute FQCN under `App\` from a CF dotted path (for `new`, `::class`, autoload).
pub fn app_fqcn_from_cf_path(cf_path: &str) -> String {
    let mut parts: Vec<&str> = cf_path
        .split(['.', '/', '\\'])
        .filter(|p| !p.is_empty())
        .collect();
    let Some(leaf) = parts.pop() else {
        return "\\App\\Application".to_string();
    };
    let leaf = php_component_ident(leaf);
    if parts.is_empty() {
        format!("\\App\\{leaf}")
    } else {
        format!("\\App\\{}\\{leaf}", parts.join("\\"))
    }
}

/// Absolute FQCN for `new` / `::class`. Bare CF names resolve in the current file's package.
pub fn app_type_fqcn(cf_path: &str, current_file: &str) -> String {
    app_type_in_namespace(cf_path, &app_namespace_for_file(current_file))
}

fn app_type_in_namespace(cf_path: &str, namespace: &str) -> String {
    let parts: Vec<&str> = cf_path
        .split(['.', '/', '\\'])
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return "\\App\\Application".to_string();
    }
    let component = format!("{}.cfc", parts.join("/"));
    let relative_component = if parts.len() == 1 {
        let package = namespace.strip_prefix("App\\").unwrap_or("").replace('\\', "/");
        if package.is_empty() { component } else { format!("{}/{}", package, component) }
    } else {
        component
    };
    let mapped = lookup_app_path(&relative_component).or_else(|| {
        if parts.len() == 1 {
            return None;
        }
        // Dotted references inside a converted subtree may start at its source root.
        INCLUDE_MAP.with(|map| map.borrow().get(&normalize_include_key(&relative_component)).cloned())
    });
    if let Some(mapped) = mapped {
        return linked_component_class(&mapped);
    }
    if parts.len() == 1 {
        return format!("\\{}\\{}", namespace, php_component_ident(&php_ident(parts[0])));
    }
    let package = parts[..parts.len() - 1].iter().map(|part| php_ident(part)).collect::<Vec<_>>();
    let leaf = php_component_ident(&php_ident(parts[parts.len() - 1]));
    format!("\\App\\{}\\{leaf}", package.join("\\"))
}

pub fn php_component_ident(stem: &str) -> String {
    let mut logical = stem;
    while logical.len() >= ".template".len() {
        let split = logical.len() - ".template".len();
        let Some(suffix) = logical.get(split..) else { break };
        if !suffix.eq_ignore_ascii_case(".template") { break; }
        logical = &logical[..split];
    }
    let name = php_declared_ident(logical);
    let lower = name.to_ascii_lowercase();
    if lower.starts_with("cf_")
        || crate::runtime::PHP_RESERVED_CLASS_NAMES.split_ascii_whitespace().any(|word| word == lower)
    {
        format!("Cf_{name}")
    } else {
        name
    }
}

/// Preserve the spelling of a statically known declaration while keeping it a legal PHP identifier.
pub fn php_declared_ident(name: &str) -> String {
    if name == "$" || name.is_empty() {
        return php_ident(name);
    }
    name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect()
}

pub fn linked_component_class(path: &str) -> String {
    let path = app_relative_output(path);
    let (package, filename) = path.rsplit_once('/').unwrap_or(("", &path));
    let stem = filename.strip_suffix(".class.php")
        .or_else(|| filename.strip_suffix(".php")).unwrap_or(filename);
    let class = php_component_ident(stem);
    if package.is_empty() {
        format!("\\App\\{}", class)
    } else {
        format!("\\App\\{}\\{}", package.replace('/', "\\"), class)
    }
}

#[derive(Default)]
struct ComponentSymbols {
    class: String,
    parent: Option<String>,
    methods: BTreeMap<String, MethodSymbol>,
    method_values: BTreeSet<String>,
    properties: BTreeMap<String, String>,
    is_final: bool,
    implements_interfaces: bool,
    isolated_final: bool,
    orm_properties: Vec<PropertyDecl>,
}

#[derive(Clone)]
struct MethodSymbol {
    name: String,
    access: AccessModifier,
    instance_call: Option<CallSignature>,
    return_type: Option<String>,
}

#[derive(Clone)]
pub(super) struct LinkedMethod {
    pub name: String,
    pub signature: CallSignature,
    pub return_type: Option<String>,
}

fn component_symbols(class: &str, doc: &crate::ast::nodes::Document) -> ComponentSymbols {
    use crate::ast::nodes::{AccessModifier, Document, Expression, Statement};
    use crate::ast::visitor::{walk_expression, Visitor};

    #[derive(Default)]
    struct ScopedMethodReads(BTreeSet<String>);
    impl Visitor for ScopedMethodReads {
        fn visit_expression(&mut self, expr: &Expression) {
            if let Expression::Variable { scope, name, path, .. } = expr {
                if path.is_empty() && scope.as_deref().is_none_or(|scope|
                    matches!(scope.to_ascii_lowercase().as_str(), "variables" | "this")
                ) {
                    self.0.insert(php_ident(name));
                }
            }
            if !matches!(expr, Expression::InlineComponent { .. }) {
                walk_expression(self, expr);
            }
        }
    }

    if let Document::Component { decl, .. } = doc {
        if let Statement::ComponentDecl { extends, implements, functions, properties, accessors, extra, .. } = decl.as_ref() {
            let namespace = class.trim_start_matches('\\').rsplit_once('\\').map_or("App", |(ns, _)| ns);
            let is_final = component_modifier(extra, "final");
            let mut reads = ScopedMethodReads::default();
            reads.visit_statement(decl);
            let method_values = functions.iter().filter_map(|function| match function {
                Statement::FunctionDecl { name, is_static: false, is_abstract: false, .. }
                    if reads.0.contains(&php_ident(name)) => Some(php_ident(name)),
                _ => None,
            }).collect();
            let mut symbols = ComponentSymbols {
                class: class.to_owned(),
                parent: extends.as_deref().map(|path| app_type_in_namespace(path, namespace)),
                methods: functions.iter().filter_map(|statement| match statement {
                    Statement::FunctionDecl { name, access, args, return_type, is_static, .. } => {
                        let instance_call = !is_static && matches!(access, AccessModifier::Public | AccessModifier::Remote);
                        Some((php_ident(name), MethodSymbol {
                            name: php_declared_ident(name),
                            access: access.clone(),
                            instance_call: instance_call.then(|| CallSignature::from_formals(args)),
                            return_type: return_type.as_deref().map(|ty| app_type_in_namespace(ty, namespace)),
                        }))
                    }
                    _ => None,
                }).collect(),
                method_values,
                properties: BTreeMap::new(),
                is_final,
                implements_interfaces: !implements.is_empty(),
                isolated_final: extends.is_none() && implements.is_empty() && is_final,
                orm_properties: if component_modifier(extra, "persistent") || extra.contains_key("entityname") {
                    properties.clone()
                } else {
                    Vec::new()
                },
            };
            for property in properties {
                let field = php_declared_ident(&property.name);
                symbols.properties.insert(php_ident(&property.name), field);
                let mut chars = property.name.chars();
                let Some(first) = chars.next() else { continue };
                let tail = format!("{}{}", first.to_uppercase(), chars.as_str());
                for (prefix, flag) in [("get", property.getter), ("set", property.setter)] {
                    if flag.unwrap_or(*accessors) {
                        let name = format!("{prefix}{tail}");
                        symbols.methods.entry(php_ident(&name))
                            .or_insert_with(|| MethodSymbol {
                                name: php_declared_ident(&name),
                                access: AccessModifier::Public,
                                instance_call: None,
                                return_type: None,
                            });
                    }
                }
            }
            return symbols;
        }
    }
    ComponentSymbols::default()
}

pub(super) fn orm_property(class: &str, predicate: impl Fn(&PropertyDecl) -> bool) -> Option<PropertyDecl> {
    component_symbol(class, "", |symbols, _| symbols.orm_properties.iter().find(|field| predicate(field)).cloned())
}

pub(super) fn orm_identifier_properties(class: &str) -> Vec<PropertyDecl> {
    component_symbol(class, "", |symbols, _| {
        let identifiers: Vec<_> = symbols.orm_properties.iter().filter(|field| {
            field.extra.get("fieldtype").is_some_and(|kind| matches!(kind.to_ascii_lowercase().as_str(), "id" | "rowid"))
        }).cloned().collect();
        (!identifiers.is_empty()).then_some(identifiers)
    }).unwrap_or_default()
}

pub(super) fn orm_incoming_collections(target: &str) -> Vec<(String, PropertyDecl)> {
    COMPONENTS.with(|index| {
        let index = index.borrow();
        index.values().flat_map(|symbols| {
            let namespace = symbols.class.trim_start_matches('\\').rsplit_once('\\').map_or("App", |(ns, _)| ns);
            symbols.orm_properties.iter().filter_map(move |field| {
                let kind = field.extra.get("fieldtype")?.to_ascii_lowercase();
                NON_OWNING_ORM_COLLECTIONS.contains(&kind.as_str()).then_some(())?;
                let related = field.extra.get("cfc").or_else(|| field.extra.get("targetentity"))?;
                app_type_in_namespace(related, namespace).eq_ignore_ascii_case(target)
                    .then(|| (symbols.class.clone(), field.clone()))
            })
        }).collect()
    })
}

const NON_OWNING_ORM_COLLECTIONS: [&str; 2] = ["one-to-many", "onetomany"];

pub fn index_component_methods(class: &str, doc: &crate::ast::nodes::Document) {
    COMPONENTS.with(|index| index.borrow_mut().insert(class.to_ascii_lowercase(), component_symbols(class, doc)));
}

pub fn with_component_methods<R>(class: String, doc: &crate::ast::nodes::Document, f: impl FnOnce() -> R) -> R {
    CURRENT_COMPONENT.with(|current| {
        let symbols = component_symbols(&class, doc);
        let saved = current.replace(Some((class.to_ascii_lowercase(), symbols)));
        let result = f();
        current.replace(saved);
        result
    })
}

pub fn current_component_method(method: &str) -> Option<String> {
    current_component_class().and_then(|class| component_method(&class, method))
}

pub(super) fn current_component_exports_method(method: &str) -> bool {
    CURRENT_COMPONENT.with(|current| current.borrow().as_ref()
        .is_some_and(|(_, symbols)| symbols.method_values.contains(&php_ident(method))))
}

pub fn component_modifier(extra: &BTreeMap<String, String>, key: &str) -> bool {
    extra.iter().any(|(name, value)| name.eq_ignore_ascii_case(key)
        && matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "yes" | "1"))
}

pub fn current_component_is_isolated_final() -> bool {
    CURRENT_COMPONENT.with(|current| current.borrow().as_ref()
        .is_some_and(|(_, symbols)| symbols.isolated_final))
}

pub(super) fn current_component_class() -> Option<String> {
    CURRENT_COMPONENT.with(|current| current.borrow().as_ref().map(|(class, _)| class.clone()))
}

/// Match a logical mapping against a linked component only when the physical
/// tree has a single match for the full dotted path.
fn indexed_component<'a>(index: &'a BTreeMap<String, ComponentSymbols>, class: &str) -> Option<&'a ComponentSymbols> {
    if let Some(symbols) = index.get(class) {
        return Some(symbols);
    }
    let relative = class.strip_prefix(r"\app")?;
    let mut matches = index.iter().filter(|(physical, _)| physical.ends_with(relative));
    let (_, symbols) = matches.next()?;
    matches.next().is_none().then_some(symbols)
}

fn component_symbol<T>(
    class: &str,
    member: &str,
    select: impl Fn(&ComponentSymbols, &str) -> Option<T>,
) -> Option<T> {
    let mut class = class.to_ascii_lowercase();
    let key = php_ident(member);
    CURRENT_COMPONENT.with(|current| COMPONENTS.with(|index| {
        let current = current.borrow();
        let index = index.borrow();
        let mut visited = BTreeSet::new();
        while visited.insert(class.clone()) {
            let info = current.as_ref().filter(|(local, _)| *local == class)
                .map(|(_, info)| info).or_else(|| indexed_component(&index, &class))?;
            if let Some(symbol) = select(info, &key) {
                return Some(symbol);
            }
            class = info.parent.as_deref()?.to_ascii_lowercase();
        }
        None
    }))
}

pub fn component_method(class: &str, method: &str) -> Option<String> {
    component_symbol(class, method, |symbols, key| symbols.methods.get(key).map(|method| method.name.clone()))
}

pub(super) fn linked_instance_method(class: &str, method: &str) -> Option<LinkedMethod> {
    let method = component_symbol(class, method, |symbols, key| symbols.methods.get(key).cloned())?;
    Some(LinkedMethod { name: method.name, signature: method.instance_call?, return_type: method.return_type })
}

pub(super) fn component_is_final(class: &str) -> bool {
    let name = class.to_ascii_lowercase();
    CURRENT_COMPONENT.with(|current| {
        if let Some((_, symbols)) = current.borrow().as_ref().filter(|(key, _)| key == &name) {
            return symbols.is_final;
        }
        COMPONENTS.with(|index| index.borrow().get(&name).is_some_and(|symbols| symbols.is_final))
    })
}

pub(super) fn method_can_use_native_signature(name: &str, is_final: bool) -> bool {
    let closed = CURRENT_COMPONENT.with(|current| current.borrow().as_ref()
        .is_some_and(|(_, symbols)| !symbols.implements_interfaces && (is_final || symbols.is_final)));
    closed && !component_has_unlinked_ancestor() && parent_component_method(name).is_none()
}

pub fn parent_component_method(method: &str) -> Option<String> {
    current_component_parent().and_then(|class| component_method(&class, method))
}

fn current_component_parent() -> Option<String> {
    CURRENT_COMPONENT.with(|current| {
        current.borrow().as_ref().and_then(|(_, symbols)| symbols.parent.clone())
    })
}

pub(super) fn overrides_inherited_nonprivate_method(method: &str) -> bool {
    current_component_parent().is_some_and(|class| {
        component_symbol(&class, method, |symbols, key| {
            symbols.methods.get(key).filter(|symbol| symbol.access != AccessModifier::Private).map(|_| ())
        }).is_some()
    })
}

pub(super) fn component_has_unlinked_ancestor() -> bool {
    let parent = CURRENT_COMPONENT.with(|current| {
        current.borrow().as_ref().and_then(|(_, symbols)| symbols.parent.clone())
    });
    COMPONENTS.with(|index| {
        let index = index.borrow();
        let mut visited = BTreeSet::new();
        let mut parent = parent.as_deref();
        while let Some(class) = parent {
            let key = class.to_ascii_lowercase();
            if !visited.insert(key.clone()) {
                return true;
            }
            let Some(symbols) = indexed_component(&index, &key) else { return true };
            parent = symbols.parent.as_deref();
        }
        false
    })
}

pub fn current_component_property(name: &str) -> String {
    declared_component_property(name).unwrap_or_else(|| php_ident(name))
}

pub fn declared_component_property(name: &str) -> Option<String> {
    current_component_class().and_then(|class| component_property(&class, name))
}

pub fn component_property(class: &str, name: &str) -> Option<String> {
    component_symbol(class, name, |symbols, key| symbols.properties.get(key).cloned())
}

pub fn without_current_component<R>(f: impl FnOnce() -> R) -> R {
    CURRENT_COMPONENT.with(|current| {
        let previous = current.take();
        let output = f();
        current.replace(previous);
        output
    })
}

pub fn is_indexed_component(class: &str) -> bool {
    COMPONENTS.with(|index| index.borrow().contains_key(&class.to_ascii_lowercase()))
}

pub fn can_construct_without_init(class: &str) -> bool {
    COMPONENTS.with(|index| index.borrow().get(&class.to_ascii_lowercase())
        .is_some_and(|symbols| symbols.parent.is_none() && !symbols.methods.contains_key("init")))
}

pub fn clear_component_methods() {
    COMPONENTS.with(|index| index.borrow_mut().clear());
    OUTPUT_PACKAGE.with(|prefix| prefix.borrow_mut().clear());
}

/// Type token for `extends` / `implements` / hints inside a CFC.
/// Bare CF names stay unqualified so PHP resolves them in the current namespace
/// (`extends controller`), matching same-folder CF. Dotted paths stay absolute.
pub fn app_type_in_file(cf_path: &str, current_file: &str) -> String {
    let parts: Vec<String> = cf_path
        .split(['.', '/', '\\'])
        .filter(|p| !p.is_empty())
        .map(|p| php_ident(p))
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return "\\App\\Application".to_string();
    }
    if parts.len() == 1 {
        return app_type_fqcn(cf_path, current_file).rsplit('\\').next().unwrap_or(&parts[0]).to_owned();
    }
    app_type_fqcn(cf_path, current_file)
}

/// Record that a Cf runtime group is needed.
pub fn cf_use(group: &'static str) {
    CF_GROUPS.with(|g| {
        g.borrow_mut().insert(group);
    });
}

/// Groups requested during the current generate() pass (insertion-ordered via BTreeSet).
pub fn cf_usage_groups() -> Vec<&'static str> {
    CF_GROUPS.with(|g| g.borrow().iter().copied().collect())
}

/// Emit a `\Cf\fn(...)` call and mark its group as used.
pub fn cf_fn(group: &'static str, name: &str) -> String {
    cf_use(group);
    format!("\\Cf\\{}", name)
}

/// Emit a `\Cf\Class` type reference and mark its group.
pub fn cf_class(group: &'static str, name: &str) -> String {
    cf_use(group);
    format!("\\Cf\\{}", name)
}

/// Record a DI overlay entry (e.g. singleton) for later `config/di.php` emit.
pub fn record_di(fqcn: &str, key: &str, value: &str) {
    DI_ENTRIES.with(|m| {
        m.borrow_mut()
            .entry(fqcn.to_string())
            .or_default()
            .insert(key.to_string(), value.to_string());
    });
}

/// Record a REST route row for later `config/routes.php` emit.
pub fn record_route(method: &str, path: &str, handler_php: &str, roles: &str) {
    ROUTES.with(|r| {
        r.borrow_mut().push((
            method.to_string(),
            path.to_string(),
            handler_php.to_string(),
            roles.to_string(),
        ));
    });
}

pub fn take_di_entries() -> BTreeMap<String, BTreeMap<String, String>> {
    DI_ENTRIES.with(|m| std::mem::take(&mut *m.borrow_mut()))
}

pub fn take_routes() -> Vec<(String, String, String, String)> {
    ROUTES.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

pub fn clear_wiring() {
    DI_ENTRIES.with(|m| m.borrow_mut().clear());
    ROUTES.with(|r| r.borrow_mut().clear());
}

/// Install the folder-convert include map (CF rel path → PHP rel path).
pub fn set_include_map(map: BTreeMap<String, String>) {
    INCLUDE_MAP.with(|m| *m.borrow_mut() = map);
}

pub fn clear_include_map() {
    INCLUDE_MAP.with(|m| m.borrow_mut().clear());
}

/// Look up a converted PHP relative path for a CF template key.
pub fn lookup_include(cf_path: &str) -> Option<String> {
    let key = normalize_include_key(cf_path);
    INCLUDE_MAP.with(|m| {
        let map = m.borrow();
        map.get(&key)
            .cloned()
            .or_else(|| {
                let php = cf_to_php_key(&key);
                map.get(&php).cloned()
            })
            .or_else(|| map.get(&cf_to_php_key(cf_path)).cloned())
    })
}

pub(super) fn lookup_app_include(cf_path: &str) -> Option<String> {
    lookup_app_path(cf_path).map(|output| app_relative_output(&output))
}

pub fn normalize_include_key(path: &str) -> String {
    path.replace('\\', "/")
        .trim_start_matches('/')
        .to_lowercase()
}

fn cf_to_php_key(path: &str) -> String {
    let p = normalize_include_key(path);
    if let Some(stem) = p.strip_suffix(".cfm").or_else(|| p.strip_suffix(".cfc")) {
        format!("{stem}.php")
    } else {
        p
    }
}

pub fn note_fold_num(name: &str, value: f64) {
    FOLD_NUMS.with(|m| {
        m.borrow_mut().insert(name.to_lowercase(), value);
    });
}

pub fn lookup_fold_num(name: &str) -> Option<f64> {
    FOLD_NUMS.with(|m| m.borrow().get(&name.to_lowercase()).copied())
}

pub fn clear_fold_nums() {
    FOLD_NUMS.with(|m| m.borrow_mut().clear());
}

/// Register declared formals (declaration order preserved for ArgumentCollection expand).
pub fn set_formals(names: impl IntoIterator<Item = String>) {
    let list: Vec<String> = names.into_iter().collect();
    FORMALS_ORDER.with(|o| {
        *o.borrow_mut() = list.clone();
    });
    FORMALS.with(|f| {
        let mut g = f.borrow_mut();
        g.clear();
        for n in &list {
            g.insert(n.to_lowercase(), n.clone());
        }
    });
    clear_locals();
}

pub fn clear_formals() {
    FORMALS.with(|f| f.borrow_mut().clear());
    FORMALS_ORDER.with(|o| o.borrow_mut().clear());
    clear_locals();
}

pub fn with_formals<R>(names: Vec<String>, f: impl FnOnce() -> R) -> R {
    let old_formals = FORMALS.with(|v| std::mem::take(&mut *v.borrow_mut()));
    let old_order = FORMALS_ORDER.with(|v| std::mem::take(&mut *v.borrow_mut()));
    let old_locals = LOCALS.with(|v| std::mem::take(&mut *v.borrow_mut()));
    set_formals(names);
    let result = f();
    FORMALS.with(|v| *v.borrow_mut() = old_formals);
    FORMALS_ORDER.with(|v| *v.borrow_mut() = old_order);
    LOCALS.with(|v| *v.borrow_mut() = old_locals);
    result
}

pub fn is_formal(name: &str) -> bool {
    // Match via php_ident so CF `$` finds the `__dollar` formal.
    let id = php_ident(name);
    FORMALS.with(|f| f.borrow().contains_key(&id.to_lowercase()))
}

/// Canonical PHP formal spelling (`configBean` / `__dollar`), if this name is a declared param.
/// Accepts CF source names (`$`, `SiteID`) as well as already-canonical PHP idents.
pub fn formal_spelling(name: &str) -> Option<String> {
    let id = php_ident(name);
    FORMALS.with(|f| f.borrow().get(&id.to_lowercase()).cloned())
}

/// Declared formals in order — for expanding `argumentCollection=Arguments`.
pub fn formals_ordered() -> Vec<String> {
    FORMALS_ORDER.with(|o| o.borrow().clone())
}

pub(super) fn arguments_scope_php() -> String {
    if !is_formal("arguments") {
        return "$arguments".into();
    }
    let mut alias = "__cf_arguments".to_string();
    while is_formal(&alias) {
        alias.push('_');
    }
    format!("${alias}")
}

pub fn formal_at(index: usize) -> Option<String> {
    FORMALS_ORDER.with(|order| order.borrow().get(index).cloned())
}

pub fn note_local(name: &str) {
    let sp = php_ident(name);
    LOCALS.with(|l| {
        l.borrow_mut().insert(sp.to_lowercase(), sp);
    });
}

pub fn clear_locals() {
    LOCALS.with(|l| l.borrow_mut().clear());
}

pub fn is_local(name: &str) -> bool {
    let id = php_ident(name);
    LOCALS.with(|l| l.borrow().contains_key(&id))
}

pub fn local_spelling(name: &str) -> Option<String> {
    let id = php_ident(name);
    LOCALS.with(|l| l.borrow().get(&id).cloned())
}
