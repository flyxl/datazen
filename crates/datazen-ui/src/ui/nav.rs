//! Icon buttons for the workspace sidebar.

use rune::{row, tok, El, Icon};

pub fn nav_toolbar_button<S: 'static>(
    key: &str,
    icon: &'static Icon,
    label: &str,
    theme: tok::Theme,
    on_press: impl Fn(&mut S) + 'static,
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
