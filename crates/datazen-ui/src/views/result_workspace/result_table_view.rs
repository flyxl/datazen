//! The selected query result table, backed by the native virtualized grid.

pub(crate) mod cells;
use rune::{col, icon, row, text, tok, El};

use crate::views::result_workspace::{live_write, native_result_find};
use crate::{
    data_grid::{self, DataGrid, GridSlot},
    i18n::t,
    AppState,
};

pub(crate) fn mount(
    state: &AppState,
    grid: &DataGrid,
    theme: tok::Theme,
    dark: bool,
    elapsed_ms: Option<u64>,
    truncated_to: Option<u32>,
    adaptive: bool,
    layer: &mut Vec<El>,
) -> El {
    let kit = crate::ui::kit::kit(dark);
    let body = if adaptive {
        data_grid::flexible_query_result_panel(
            state,
            grid,
            theme.text,
            theme.text_secondary,
            kit.c.surface_base,
            dark,
        )
    } else {
        data_grid::result_panel(
            state,
            grid,
            GridSlot::Result,
            theme.text,
            theme.text_secondary,
            kit.c.surface_base,
            dark,
        )
    };
    // At full width retain the real read-only message in the status strip.
    // Narrow views keep the wrapping message and the existing Find button.
    let reason = live_write::reason(state);
    let inline_reason = adaptive
        && state.desktop_connection.is_some()
        && state.selected_query_result.is_some()
        && rune::memo::layout_size("result-table-view")
            .or_else(|| rune::memo::layout_size("query-main"))
            .is_some_and(|[width, _]| width >= 880.0);
    let readonly_reason = reason.filter(|_| !inline_reason).map(|reason| {
        text(t(reason))
            .key("result-grid-readonly-reason")
            .w_full()
            .px(8.0)
            .py(8.0)
            .font(kit.ty.text_xsmall)
            .color(kit.c.text_faint)
            .wrap()
    });
    let notice = live_write::notice(state, dark);
    let status = result_status_bar(
        state,
        grid,
        dark,
        elapsed_ms,
        truncated_to,
        reason.filter(|_| inline_reason),
    );
    let find_height = if state.native_result_find_open() {
        super::result_find_bar::RESULT_FIND_BAR_HEIGHT
    } else {
        0.0
    };
    let prioritize_grid = adaptive
        && rune::memo::layout_size("result-table-view").is_some_and(|[_, height]| {
            height - find_height < data_grid::query_result_viewport_floor(state, dark) + 32.0
        });
    let mut content = col()
        .key("result-grid-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec {
            stick_bottom: false,
        });
    if prioritize_grid {
        content = content
            .child(body)
            .children(readonly_reason)
            .children(notice)
            .child(status);
    } else {
        content = content
            .children(readonly_reason)
            .children(notice)
            .child(status)
            .child(body);
    }
    let mut root = col()
        .key("result-table-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .children(live_write::pending_bar(state, dark))
        .children(native_result_find::panel(state, grid, dark, layer));
    root = root.child(content);
    root
}

fn result_status_bar(
    state: &AppState,
    grid: &DataGrid,
    dark: bool,
    elapsed_ms: Option<u64>,
    truncated_to: Option<u32>,
    inline_reason: Option<&str>,
) -> El {
    let kit = crate::ui::kit::kit(dark);
    let sql = state
        .query_result_tabs
        .iter()
        .find(|tab| Some(tab.id) == state.selected_query_result)
        .map(|tab| tab.executed_sql.as_str())
        .filter(|sql| !sql.is_empty());
    let compact = sql.is_some_and(|sql| sql.len() > 42)
        && rune::memo::layout_size("result-table-view").is_some_and(|[width, _]| width < 680.0);
    let fact = |value: String, unit: &str| {
        let separator = if compact { "\n" } else { " " };
        text(format!("{value}{separator}{unit}"))
            .font(kit.ty.text_xsmall.lh(16.0))
            .color(kit.c.text_muted)
            .shrink()
    };
    let separator = || {
        text("|")
            .font(kit.ty.text_xsmall)
            .color(kit.c.border_strong)
    };
    row()
        .key("result-status-bar")
        .w_full()
        .h(if compact { 44.0 } else { 32.0 })
        .px(12.0)
        .gap(12.0)
        .center_y()
        .fill(kit.c.layer_02)
        .border_sides([0.0, 0.0, 1.0, 0.0], kit.c.border_base)
        .child(fact(grid.total_rows().to_string(), t("common.rows")).key("result-status-text"))
        .child(separator())
        .child(fact(grid.cols.to_string(), t("common.columns")).key("result-status-columns"))
        .children(elapsed_ms.map(|ms| {
            row()
                .gap(12.0)
                .center_y()
                .child(separator())
                .child(fact(ms.to_string(), "ms").key("query-result-duration"))
        }))
        .children(sql.map(|sql| {
            row()
                .min_w(0.0)
                .max_w(418.0)
                .shrink()
                .gap(12.0)
                .center_y()
                .child(separator())
                .child(
                    text(sql)
                        .key("query-result-statement")
                        .min_w(0.0)
                        .font(kit.ty.mono)
                        .color(kit.c.text_faint)
                        .truncate()
                        .help(sql),
                )
        }))
        .children(truncated_to.map(|limit| {
            row()
                .gap(6.0)
                .min_w(0.0)
                .shrink()
                .center_y()
                .child(separator())
                .child(icon(&crate::icons::ICON_ALERT_TRIANGLE, 12.0).color(kit.c.warning.fg))
                .child(
                    text(t("query.resultTruncated").replace("{limit}", &limit.to_string()))
                        .key("result-truncated")
                        .role("status")
                        .truncate()
                        .font(kit.ty.text_xsmall)
                        .color(kit.c.warning.fg),
                )
        }))
        .children(inline_reason.map(|reason| {
            text(t(reason))
                .key("result-grid-readonly-reason")
                .font(kit.ty.text_xsmall)
                .color(kit.c.text_faint)
                .min_w(0.0)
                .shrink()
                .truncate()
                .help(t(reason))
        }))
        .child(row().grow(1.0).min_w(0.0))
        .children(native_result_find::toggle(state, dark))
}
