//! Stateless controls shared by dashboard reports and history.
use crate::ui::layout::Flexible;
use rune::{icon, text, El, TextStyle};
use rune_kit::Kit;

const HEADER_GAP: f32 = 4.0;

const ICON_SIZE: f32 = 14.0;

const VIEW_PX: f32 = 6.0;
const VIEW_PY: f32 = 2.0;
/// React icon buttons `h-6 w-6 px-0`.
const BUTTON_SIDE: f32 = 24.0;
/// Visual shell only: callers supply all actions and keep their own capability
/// and ownership checks. In particular this helper never synthesizes controls.
pub(in crate::views) fn card_header_shell(key: impl Into<String>, title: El) -> El {
    crate::ui::layout::aligned_row(key, HEADER_GAP).child(title.flex_width().truncate())
}

pub(in crate::views) fn header_icon(
    k: &Kit,
    key: &str,
    label: &str,
    glyph: &'static rune::Icon,
) -> El {
    crate::ui::button::hinted_action(key, label)
        .size(BUTTON_SIDE, BUTTON_SIDE)
        .center()
        .radius(crate::ui::BUTTON_RADIUS)
        .hover(k.c.hover)
        .focus_ring(2.0, 2.0, k.c.border_focus)
        .child(icon(glyph, ICON_SIZE).color(k.c.text_muted))
}

/// A compact Chart/Table segment using the same geometry as the React tile.
pub(in crate::views) fn view_segment(k: &Kit, key: &str, label: &str, selected: bool) -> El {
    let ink = if selected {
        k.c.text_accent // React text-accent
    } else {
        k.c.text_muted // React text-fg-muted
    };
    let mut label_el = text(label)
        .key(format!("{key}-label"))
        .font(TextStyle::new(10.0, 400.0)) // React text-[10px]
        .color(ink);
    let mut button = crate::ui::button::hinted_action(key, label)
        .items_center()
        .px(VIEW_PX)
        .py(VIEW_PY)
        .focus_ring(2.0, 2.0, k.c.border_focus);
    if selected {
        button = button.fill(k.alpha(k.c.bg_accent, 0.2)); // bg-accent/20
    } else {
        // React `hover:text-fg`: the hover-group tint.
        button = button.hover_group();
        label_el = label_el.group_color(k.c.text_weak);
    }
    button.child(label_el)
}
