//! The rules that do not depend on where the views are stored.
//!
//! Every one of them is a pure function of its arguments, so the desktop host
//! and a browser build reach the same answer for the same input — and both
//! answers can be tested without a store.

use std::collections::HashSet;

pub use datazen_domain_contracts::named_views::{
    normalize_view_name, normalized_name_key, scope_key, view_names_equal,
};

/// The name an imported view gets.
///
/// The name the file carries, unless the scope already has it — then
/// `"Users"`, `"Users (2)"`, `"Users (3)"`, … The comparison is the same
/// case-insensitive one the scope uses, so an import cannot smuggle in a
/// second `users` next to a `Users`.
pub fn resolve_import_name(name: &str, taken: &HashSet<String>) -> String {
    let base = normalize_view_name(name);
    if base.is_empty() {
        return base;
    }
    if !contains_name(taken, &base) {
        return base;
    }
    // The suffix grows until it finds a free name. The bound is a safety net:
    // a file cannot realistically hold a million views of one name, and an
    // unbounded loop would hang the import.
    for suffix in 2..100_000 {
        let candidate = format!("{base} ({suffix})");
        if !contains_name(taken, &candidate) {
            return candidate;
        }
    }
    format!("{base} (imported)")
}

/// Whether the set already holds this name, compared case-insensitively.
fn contains_name(taken: &HashSet<String>, name: &str) -> bool {
    let key = normalized_name_key(name);
    taken
        .iter()
        .any(|existing| normalized_name_key(existing) == key)
}
