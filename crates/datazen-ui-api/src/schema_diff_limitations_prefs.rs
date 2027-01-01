use std::rc::Rc;

use crate::{create_dismiss_prefs, DismissPrefs, SessionLocalStorage};

pub const SCHEMA_DIFF_LIMITATIONS_DISMISSED_KEY: &str = "datazen:schema-diff-limitations-dismissed";

pub fn create_schema_diff_limitations_dismiss_prefs(
    storage: Rc<dyn SessionLocalStorage>,
) -> DismissPrefs {
    create_dismiss_prefs(SCHEMA_DIFF_LIMITATIONS_DISMISSED_KEY.to_owned(), storage)
}

pub fn is_schema_diff_limitations_dismissed(prefs: &DismissPrefs) -> bool {
    prefs.is_dismissed()
}

pub fn set_schema_diff_limitations_dismissed(prefs: &DismissPrefs) {
    prefs.set_dismissed()
}

pub fn clear_schema_diff_limitations_dismissed(prefs: &DismissPrefs) {
    prefs.clear_dismissed()
}

#[cfg(test)]
mod tests;
