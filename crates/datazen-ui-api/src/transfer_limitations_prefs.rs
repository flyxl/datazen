use std::rc::Rc;

use crate::{create_dismiss_prefs, DismissPrefs, SessionLocalStorage};

pub const TRANSFER_LIMITATIONS_DISMISSED_KEY: &str = "datazen:transfer-limitations-dismissed";

pub fn create_transfer_limitations_dismiss_prefs(
    storage: Rc<dyn SessionLocalStorage>,
) -> DismissPrefs {
    create_dismiss_prefs(TRANSFER_LIMITATIONS_DISMISSED_KEY.to_owned(), storage)
}

pub fn is_transfer_limitations_dismissed(prefs: &DismissPrefs) -> bool {
    prefs.is_dismissed()
}

pub fn set_transfer_limitations_dismissed(prefs: &DismissPrefs) {
    prefs.set_dismissed()
}

pub fn clear_transfer_limitations_dismissed(prefs: &DismissPrefs) {
    prefs.clear_dismissed()
}

#[cfg(test)]
mod tests;
