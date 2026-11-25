//! Scoped codegen flags (e.g. emitting inside a CFC class body) and Cf group usage.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

thread_local! {
    static IN_CLASS: Cell<bool> = const { Cell::new(false) };
    static LOOP_TMP: Cell<u32> = const { Cell::new(0) };
    static CF_GROUPS: RefCell<BTreeSet<&'static str>> = RefCell::new(BTreeSet::new());
    static APP_ROOT: RefCell<Option<PathBuf>> = RefCell::new(None);
    static CURRENT_OUTPUT: RefCell<Option<PathBuf>> = RefCell::new(None);
}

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

/// Unique temp name for nested cfloop/for bindings (avoids shared shared loop binders).
pub fn next_loop_tmp(prefix: &str) -> String {
    LOOP_TMP.with(|c| {
        let id = c.get();
        c.set(id.wrapping_add(1));
        format!("{}_{}", prefix, id)
    })
}

/// Clear Cf group usage for the current generate() pass.
pub fn cf_usage_reset() {
    CF_GROUPS.with(|g| g.borrow_mut().clear());
}

/// Set app root for the current generate() pass (used for `App\` namespaces).
pub fn set_app_root(root: Option<PathBuf>) {
    APP_ROOT.with(|r| *r.borrow_mut() = root);
}

pub fn set_current_output(path: Option<PathBuf>) {
    CURRENT_OUTPUT.with(|p| *p.borrow_mut() = path);
}

pub fn app_root() -> Option<PathBuf> {
    APP_ROOT.with(|r| r.borrow().clone())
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

    // Application.cfc always lands in App\ (hooks class), regardless of source path.
    if stem.eq_ignore_ascii_case("Application") {
        return "App".to_string();
    }

    let rel_parent = if let Some(root) = app_root() {
        strip_prefix_flexible(parent, &root).unwrap_or_else(|| package_dirs_only(parent))
    } else {
        package_dirs_only(parent)
    };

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

/// FQCN under `App\` from a CF dotted extends/implements path.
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
