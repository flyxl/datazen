//! Shared layout for the native query and workflow history views.
//! Callers own the data, actions, and focus restoration for each session.
use super::run_history_drawer::{DRAWER_MAX_W, LIST_W, SCRIM_ALPHA};
use crate::ui::button::KeyedButton;
use crate::{
    i18n::t,
    ui::{
        dialog::focused_enter,
        layout::Flexible,
        typography::{self, KitText},
    },
    AppState,
};
use rune::{col, el, row, Color, El, ScrollSpec, Tx};
use rune_kit::{ButtonVariant, Kit};

pub(super) fn header(k: &Kit) -> El {
    row()
        .w_full()
        .shrink()
        .gap(8.0)
        .px(16.0)
        .py(8.0)
        .center_y()
        .border(1.0, k.c.border_base)
}

pub(super) fn run_list(key: impl Into<String>, k: &Kit) -> El {
    col()
        .key(key)
        .w(LIST_W)
        .min_h(0.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
}

pub(super) fn history(
    k: &Kit,
    (overlay_key, panel_key): (String, String),
    title: &str,
    close_button: El,
    close: impl Fn(&mut AppState, &mut Tx) + 'static,
    list: El,
    detail: El,
) -> El {
    let header = header(k)
        .child(
            col()
                .flex_width()
                .child(k.base_text(t("dashboard.runHistory"), k.ty.body))
                .child(typography::caption(k, title.to_owned()).truncate()),
        )
        .child(close_button);
    let aside = col()
        .key(panel_key)
        .role("dialog")
        .label(t("dashboard.runHistory"))
        .w_full()
        .h_full()
        .max_w(DRAWER_MAX_W)
        .min_h(0.0)
        .fill(k.c.bg_base)
        .modal_tx(false, close)
        .child(header)
        .child(row().w_full().flex_height().child(list).child(detail));
    row()
        .key(overlay_key)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .justify_end()
        .child(
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .a11y_hidden()
                .fill(Color::BLACK.alpha(SCRIM_ALPHA)),
        )
        .child(k.elevate(aside, &k.elevation.overlay))
}

pub(super) fn expansion(
    k: &Kit,
    key: String,
    title: &str,
    close: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    col()
        .key(key)
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(k.c.page)
        .role("dialog")
        .label(title.to_owned())
        .modal_tx(false, close)
}

pub(super) fn collapse_header(
    k: &Kit,
    title: &str,
    key: &'static str,
    close: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
) -> El {
    let button = crate::ui::button::regular(t("dashboard.collapse"), ButtonVariant::Ghost)
        .on_press_tx(close)
        .build_keyed(k, key);
    header(k)
        .child(
            k.base_text(title.to_owned(), k.ty.body)
                .flex_width()
                .truncate(),
        )
        .child(focused_enter(button, key.to_owned(), close))
}
