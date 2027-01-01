//! The one saved Dashboard tab strip, shared across read capabilities.
use super::*;

pub(super) fn board_tabs<'a>(
    boards: impl Iterator<Item = (&'a str, &'a str)>,
    selected_id: Option<&str>,
    new_action: Option<El>,
    activate: fn(&mut AppState, &str),
    k: &Kit,
) -> El {
    let scroll = std::rc::Rc::new(std::cell::Cell::new(ScrollPos::default()));
    let watch = scroll.clone();
    let mut tabs = row()
        .key(TAB_STRIP)
        .flex_width()
        .shrink()
        .scroll_x()
        .on_scroll_offset(move |position| watch.set(position))
        .on_wheel(move |_: &mut AppState, wheel, tx| {
            // The board tabs are the only target of the React-style vertical
            // wheel redirect. Leave native horizontal gestures and Shift+wheel
            // to Rune's normal scroll path.
            if wheel.mods != Mods::default()
                || !wheel.dy.is_finite()
                || wheel.dy == 0.0
                || wheel.dy.abs() <= wheel.dx.abs()
            {
                return false;
            }
            let position = scroll.get();
            let delta = if position.direction.is_rtl() {
                wheel.dy
            } else {
                -wheel.dy
            };
            let next = (position.offset[0] + delta).clamp(0.0, position.max[0]);
            if next == position.offset[0] {
                return false;
            }
            tx.live_only();
            tx.scroll_to_x(TAB_STRIP, next);
            true
        })
        .shrink();
    for (id, name) in boards {
        let id = id.to_owned();
        let selected = selected_id == Some(id.as_str());
        let key = format!("dashboard-exact-board-{id}");
        let activate_button = {
            let id = id.clone();
            move |state: &mut AppState| activate(state, &id)
        };
        let mut button = crate::ui::button::action(key.clone(), name.to_owned())
            .h(32.0)
            .max_w(160.0)
            .shrink()
            .px(12.0)
            .center_y()
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .focus_ring(2.0, 2.0, k.c.border_focus)
            .on_press(activate_button)
            .child(typography::strong_caption(k, name.to_owned()).truncate());
        if selected {
            button = button.fill(k.c.page).child(
                row()
                    .h(2.0)
                    .fill(k.c.bg_accent)
                    .pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .a11y_hidden(),
            );
        }
        tabs = tabs.child(crate::ui::dialog::focused_enter(
            button,
            key,
            move |state: &mut AppState, _| activate(state, &id),
        ));
    }
    crate::ui::layout::full_row("dashboard-exact-tab-row")
        .h(33.0)
        .shrink()
        .center_y()
        .fill(k.c.layer_02)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(tabs)
        .children(new_action)
}
