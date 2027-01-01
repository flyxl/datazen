//! Shared presentation for native Dashboard overlays.
//! Callers own the data, actions, and focus restoration for each session.
use super::run_history_drawer::{DRAWER_MAX_W, LIST_W, SCRIM_ALPHA};
use crate::ui::button::{self, KeyedButton};
use crate::{
    i18n::t,
    ui::{
        layout::Flexible,
        typography::{self, KitText},
    },
    AppState,
};
use rune::{col, el, row, text, Color, El, ScrollSpec, Tx};
use rune_kit::{ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

pub(super) fn close_icon(
    k: &Kit,
    key: &'static str,
    close: impl Fn(&mut AppState, &mut Tx) + Copy + 'static,
) -> El {
    let icon = IconButton::new(&crate::icons::ICON_X)
        .variant(IconButtonVariant::Ghost)
        .control_size(ControlSize::Large)
        .label(t("common.close"))
        .on_press(close)
        .build_keyed(k, key);
    crate::ui::dialog::focused_enter(icon, key.into(), close)
}

/// The same keys identify the selected control when the caller restores focus.
pub(super) fn view_buttons(
    k: &Kit,
    show_chart: bool,
    prefix: &str,
    select: impl Fn(&mut AppState, &mut Tx, bool, &str) + Clone + 'static,
) -> [El; 2] {
    [true, false].map(|chart| {
        let (suffix, label) = if chart {
            ("chart", "dashboard.viewChart")
        } else {
            ("table", "dashboard.viewTable")
        };
        let key = format!("{prefix}-{suffix}");
        let variant = if chart == show_chart {
            ButtonVariant::Contrast
        } else {
            ButtonVariant::Ghost
        };
        let select = select.clone();
        button::activated(
            button::regular(t(label), variant),
            k,
            key.clone(),
            move |state, tx| select(state, tx, chart, &key),
        )
    })
}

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
        .key(key.into())
        .w(LIST_W)
        .min_h(0.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
        .scroll(ScrollSpec::default())
}

pub(super) fn status(k: &Kit, label: &str, error: bool) -> El {
    text(t(label))
        .role("status")
        .wrap()
        .color(if error { k.c.danger.fg } else { k.c.text_muted })
}

pub(super) fn notice(k: &Kit, key: &str, label: &str, error: bool) -> El {
    status(k, label, error).key(key).font(k.ty.body)
}

pub(super) fn edit_feedback(k: &Kit, key: &str, label: &str) -> El {
    status(k, label, true)
        .key(key)
        .w_full()
        .shrink()
        .px(12.0)
        .py(6.0)
}

pub(super) fn side_panel(k: &Kit, panel: El) -> El {
    row()
        .cover_parent()
        .justify_end()
        .child(
            el().cover_parent()
                .a11y_hidden()
                .fill(Color::BLACK.alpha(SCRIM_ALPHA)),
        )
        .child(k.elevate(panel, &k.elevation.overlay))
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
    side_panel(k, aside).key(overlay_key)
}

pub(super) fn expansion(
    k: &Kit,
    key: String,
    title: &str,
    close: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    col()
        .key(key)
        .cover_parent()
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
    let button = button::regular(t("dashboard.collapse"), ButtonVariant::Ghost);
    header(k)
        .child(
            k.base_text(title.to_owned(), k.ty.body)
                .flex_width()
                .truncate(),
        )
        .child(button::activated(button, k, key, close))
}
