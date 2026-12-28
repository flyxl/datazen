//! Icon buttons for the workspace sidebar.

use crate::state_def::AppState;
use rune::{row, tok, El, Icon};

pub fn nav_toolbar_button(
    key: &str,
    icon: &'static Icon,
    label: &str,
    theme: tok::Theme,
    on_press: impl Fn(&mut AppState) + 'static,
) -> El {
    row()
        .key(key.to_owned())
        .w(24.0)
        .h(24.0)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(theme.hover)
        .label(label.to_owned())
        .child(rune::icon(icon, 14.0).color(theme.text_secondary))
        .on_press(on_press)
}
