//! Completion refresh renders the live busy/error state. The selected
//! connection and authority stay in the workspace; the button neither reads
//! the database-picker catalog nor owns a copy of the request's target.

use rune::El;

use crate::i18n::t;
use crate::icons::ICON_REFRESH;
use crate::ui::toolbar::{ToolbarButton, ToolbarButtonVariant};

pub const BUTTON_KEY: &str = "editor-refresh-completion-button";

#[derive(Default)]
pub struct RefreshCompletionState {
    pub busy: bool,
    pub error: String,
}

impl RefreshCompletionState {
    pub fn can_begin(&self, connection: Option<&str>) -> bool {
        !self.busy && connection.is_some_and(|id| !id.trim().is_empty())
    }

    pub fn title(&self) -> &str {
        if self.error.is_empty() {
            t("query.refreshCompletionTitle")
        } else {
            &self.error
        }
    }

    pub fn begin_refresh(&mut self, connection: &str) -> bool {
        if !self.can_begin(Some(connection)) {
            return false;
        }
        self.busy = true;
        self.error.clear();
        true
    }

    /// Success transfers the notice to its existing result owner; failure
    /// keeps the error for the button's tooltip and never reports success.
    pub fn apply_refresh(&mut self, result: Result<(), String>) -> Option<String> {
        self.busy = false;
        match result {
            Ok(()) => {
                self.error.clear();
                Some(t("query.refreshCompletionDone").to_owned())
            }
            Err(message) => {
                self.error = message;
                None
            }
        }
    }
}

/// The real caller supplies an already checked connection, or no connection
/// when the workspace is ineligible. A disabled button has no press handler.
pub fn build<S: 'static>(
    state: &RefreshCompletionState,
    connection: Option<&str>,
    icon_only: bool,
    on_refresh: impl Fn(&mut S) + 'static,
    dark: bool,
) -> El {
    let label = t("query.refreshCompletion");
    let enabled = state.can_begin(connection);
    let mut button = ToolbarButton::new(BUTTON_KEY, label)
        .icon(&ICON_REFRESH)
        .icon_only(icon_only)
        .variant(ToolbarButtonVariant::Ghost)
        .disabled(!enabled);
    if enabled {
        button = button.on_press(on_refresh);
    }
    button
        .build(dark)
        .key(BUTTON_KEY)
        .label(label)
        .help(state.title())
}
