//! Shared Redis overview shortcut styling for navigation and New key.
use rune::{
    tok::{self},
    El,
};

pub(super) fn button(
    key: &str,
    label: &str,
    icon: &'static rune::Icon,
    theme: tok::Theme,
    dark: bool,
) -> El {
    let kit = crate::ui::kit::kit(dark);
    crate::ui::button::action(key, label)
        .h(28.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(crate::ui::BUTTON_RADIUS)
        .border(1.0, kit.c.border_base)
        .fill(kit.c.surface_weak)
        .hover(kit.c.surface_raised)
        .focus_ring(2.0, 0.0, kit.c.border_focus)
        .child(rune::icon(icon, 14.0).color(kit.c.text_muted).a11y_hidden())
        .child(crate::ui::typography::secondary_label(
            theme,
            label.to_owned(),
        ))
}
