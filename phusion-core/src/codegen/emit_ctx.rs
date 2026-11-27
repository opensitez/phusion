//! Scoped codegen flags (e.g. emitting inside a CFC class body) and Cf group usage.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

thread_local! {
    static IN_CLASS: Cell<bool> = const { Cell::new(false) };
    /// Class currently being emitted has a `static { }` body → `__cfEnsureStatic`.
    static HAS_STATIC_INIT: Cell<bool> = const { Cell::new(false) };
    static IN_FUNCTION: Cell<u32> = const { Cell::new(0) };
    static LOOP_TMP: Cell<u32> = const { Cell::new(0) };
    /// Nesting depth of `<cfsetting enablecfoutputonly="true">` (lexical, compile-time).
    static OUTPUT_ONLY: Cell<u32> = const { Cell::new(0) };
    /// Nesting depth of `<cfoutput>` bodies currently being emitted.
    static IN_CFOUTPUT: Cell<u32> = const { Cell::new(0) };
    /// Stack of PHP throwable variable names for nested catch/rethrow (e.g. `$__cf_ex`).
    static CATCH_THROWABLES: RefCell<Vec<String>> = RefCell::new(Vec::new());
    static CF_GROUPS: RefCell<BTreeSet<&'static str>> = RefCell::new(BTreeSet::new());
    static APP_ROOT: RefCell<Option<PathBuf>> = RefCell::new(None);
    /// CFML input root (folder convert) — used for getCurrentTemplatePath after include expand.
    static SOURCE_ROOT: RefCell<Option<PathBuf>> = RefCell::new(None);
    static CURRENT_OUTPUT: RefCell<Option<PathBuf>> = RefCell::new(None);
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
    /// Simple numeric consts seen in the current emit scope (`depth = 3`) for include folding.
    static FOLD_NUMS: RefCell<BTreeMap<String, f64>> = RefCell::new(BTreeMap::new());
    /// Formals in the method being emitted: lowercase key → source spelling (`configBean`).
    static FORMALS: RefCell<BTreeMap<String, String>> = RefCell::new(BTreeMap::new());
    /// `var` / `local.` names in the current function: lowercase → source spelling.
    static LOCALS: RefCell<BTreeMap<String, String>> = RefCell::new(BTreeMap::new());
}

/// CF identifier → canonical lowercase PHP identifier.
/// CF is case-insensitive; recasing at transpile time means no runtime case-fold soup.
/// `$` → `__dollar` for Masa/Mura scope.
pub fn php_ident(cf_name: &str) -> String {
    if cf_name == "$" || cf_name.is_empty() {
        return "__dollar".to_string();
    }
    let n = cf_name.to_lowercase();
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
        let out = f();
        RETURN_COERCE.with(|s| {
            s.borrow_mut().pop();
        });
        c.set(prev);
        out
    })
}

pub fn in_function() -> bool {
    IN_FUNCTION.with(|c| c.get() > 0)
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
    let mut s = rel.to_string_lossy().replace('\\', "/");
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

fn strip_prefix_flexible(path: &Path, root: &Path) -> Option<PathBuf> {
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
    let parts: Vec<&str> = cf_path
        .split(['.', '/', '\\'])
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return "\\App\\Application".to_string();
    }
    format!("\\App\\{}", parts.join("\\"))
}

/// Absolute FQCN for `new` / `::class`. Bare CF names resolve in the current file's package.
pub fn app_type_fqcn(cf_path: &str, current_file: &str) -> String {
    let parts: Vec<&str> = cf_path
        .split(['.', '/', '\\'])
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return "\\App\\Application".to_string();
    }
    if parts.len() == 1 {
        let ns = app_namespace_for_file(current_file);
        return format!("\\{}\\{}", ns, parts[0]);
    }
    format!("\\App\\{}", parts.join("\\"))
}

/// Type token for `extends` / `implements` / hints inside a CFC.
/// Bare CF names stay unqualified so PHP resolves them in the current namespace
/// (`extends controller`), matching same-folder CF. Dotted paths stay absolute.
pub fn app_type_in_file(cf_path: &str, current_file: &str) -> String {
    let parts: Vec<&str> = cf_path
        .split(['.', '/', '\\'])
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return "\\App\\Application".to_string();
    }
    if parts.len() == 1 {
        return parts[0].to_string();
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

pub fn set_formals(names: impl IntoIterator<Item = String>) {
    FORMALS.with(|f| {
        let mut g = f.borrow_mut();
        g.clear();
        for n in names {
            let key = n.to_lowercase();
            g.insert(key, n);
        }
    });
    clear_locals();
}

pub fn clear_formals() {
    FORMALS.with(|f| f.borrow_mut().clear());
    clear_locals();
}

pub fn is_formal(name: &str) -> bool {
    FORMALS.with(|f| f.borrow().contains_key(&name.to_lowercase()))
}

/// Canonical PHP formal spelling (`configBean`), if this name is a declared param.
pub fn formal_spelling(name: &str) -> Option<String> {
    FORMALS.with(|f| f.borrow().get(&name.to_lowercase()).cloned())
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
    LOCALS.with(|l| l.borrow().contains_key(&name.to_lowercase()))
}

pub fn local_spelling(name: &str) -> Option<String> {
    LOCALS.with(|l| l.borrow().get(&name.to_lowercase()).cloned())
}
