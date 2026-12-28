//! The query-result shell that switches between the live table and chart.

use rune::{col, icon, row, text, El};

use crate::i18n::t;
use crate::icons::{ICON_BAR_CHART_3, ICON_TABLE_2};
use crate::types::ResultView;
use crate::ui::kit::kit;
use crate::AppState;

const ROOT_KEY: &str = "result-workspace";
const TABLE_SLOT_KEY: &str = "result-workspace-table-slot";
const CHART_SLOT_KEY: &str = "result-workspace-chart-slot";

fn view_button(
    view: ResultView,
    selected: ResultView,
    unavailable_hint: Option<&str>,
    on_select: impl Fn(&mut AppState, ResultView) + Copy + 'static,
    dark: bool,
) -> El {
    let (key, label, glyph) = match view {
        ResultView::Table => (
            "result-workspace-view-table",
            t("chart.viewTable"),
            &ICON_TABLE_2,
        ),
        ResultView::Chart => (
            "result-workspace-view-chart",
            t("chart.viewChart"),
            &ICON_BAR_CHART_3,
        ),
    };
    let k = kit(dark);
    let active = view == selected;
    let ink = if active {
        k.c.text_accent
    } else {
        k.c.text_muted
    };
    let mut button = row()
        .key(key)
        .role("button")
        .label(label)
        .checked(active)
        .focus_selected(active)
        .disabled(unavailable_hint.is_some())
        .h(20.0)
        .px(8.0)
        .gap(4.0)
        .radius(crate::ui::BUTTON_RADIUS)
        .center_y()
        .child(icon(glyph, 12.0).color(ink).a11y_hidden())
        .child(
            text(label)
                .font(rune::TextStyle::new(
                    12.0,
                    if active { 500.0 } else { 400.0 },
                ))
                .color(ink)
                .a11y_hidden(),
        );
    if active {
        button = button.fill(k.alpha(k.c.bg_accent, 0.2));
    }
    if let Some(hint) = unavailable_hint {
        return button.opacity(0.4).help(hint);
    }
    if !active {
        button = button.hover(k.c.surface_raised);
    }
    crate::ui::dialog::focused_enter(
        button
            .focusable(true)
            .on_press(move |state: &mut AppState| on_select(state, view)),
        key.to_owned(),
        move |state, _| on_select(state, view),
    )
}

/// Mount the controlled shell around the real table or chart.
pub(crate) fn mount(
    view: ResultView,
    chart_available: bool,
    rows_empty: bool,
    on_select: impl Fn(&mut AppState, ResultView) + Copy + 'static,
    header_actions: Option<El>,
    body: El,
    dark: bool,
) -> El {
    let k = kit(dark);
    let chart_help = if !chart_available {
        Some(if rows_empty {
            t("chart.emptyResultTooltip")
        } else {
            t("chart.notChartableTooltip")
        })
    } else {
        None
    };
    let switcher = row()
        .center_y()
        .px(2.0)
        .gap(2.0)
        .radius(6.0)
        .fill(k.c.page)
        .child(view_button(ResultView::Table, view, None, on_select, dark))
        .child(view_button(
            ResultView::Chart,
            view,
            chart_help,
            on_select,
            dark,
        ));
    let toolbar = row()
        .key("result-workspace-toolbar")
        .w_full()
        .h(33.0)
        .min_w(0.0)
        .center_y()
        .px(8.0)
        .shrink()
        .fill(k.c.layer_01)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .child(switcher)
        .children(header_actions.map(|actions| {
            row()
                .grow(1.0)
                .min_w(0.0)
                .justify_end()
                .center_y()
                .child(actions)
        }));

    let content = if view == ResultView::Table {
        col()
            .key(TABLE_SLOT_KEY)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
    } else {
        col()
            .key(CHART_SLOT_KEY)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0)
    };
    col()
        .key(ROOT_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .min_w(0.0)
        .child(toolbar)
        .child(content.child(body))
}
