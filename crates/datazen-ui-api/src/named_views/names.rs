use super::types::{NamedView, NamedViewScope};
use std::collections::HashSet;

pub use datazen_domain_contracts::named_views::{
    normalize_view_name, normalized_name_key, scope_key as named_view_scope_key, view_names_equal,
};

pub struct ImportNames(HashSet<String>);

impl ImportNames {
    pub fn new<'a>(names: impl Iterator<Item = &'a str>) -> Self {
        Self(names.map(normalized_name_key).collect())
    }

    pub fn reserve(&mut self, name: &str) -> String {
        let base = normalize_view_name(name);
        if base.is_empty() || self.0.insert(base.to_lowercase()) {
            return base;
        }
        for suffix in 2..100_000u32 {
            let candidate = format!("{base} ({suffix})");
            if self.0.insert(candidate.to_lowercase()) {
                return candidate;
            }
        }
        let fallback = format!("{base} (imported)");
        self.0.insert(fallback.to_lowercase());
        fallback
    }
}

pub fn resolve_import_name(name: &str, taken: &HashSet<String>) -> String {
    ImportNames::new(taken.iter().map(String::as_str)).reserve(name)
}

pub fn views_for_scope(views: &[NamedView], scope: &NamedViewScope) -> Vec<NamedView> {
    views
        .iter()
        .filter(|view| &view.scope == scope)
        .cloned()
        .collect()
}

impl<F, L> NamedView<F, L> {
    pub fn compare(&self, other: &Self) -> std::cmp::Ordering {
        let (a, b) = (self, other);
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| normalized_name_key(&a.name).cmp(&normalized_name_key(&b.name)))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    }
}

pub fn sort_named_views(views: &[NamedView]) -> Vec<NamedView> {
    let mut sorted = views.to_vec();
    sorted.sort_by(NamedView::compare);
    sorted
}
