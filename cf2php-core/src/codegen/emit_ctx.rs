//! Scoped codegen flags (e.g. emitting inside a CFC class body).

use std::cell::Cell;

thread_local! {
    static IN_CLASS: Cell<bool> = const { Cell::new(false) };
    static LOOP_TMP: Cell<u32> = const { Cell::new(0) };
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

/// Unique temp name for nested cfloop/for bindings (avoids shared `$__cf_loop_item`).
pub fn next_loop_tmp(prefix: &str) -> String {
    LOOP_TMP.with(|c| {
        let id = c.get();
        c.set(id.wrapping_add(1));
        format!("{}_{}", prefix, id)
    })
}
