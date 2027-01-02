use super::*;
use crate::ui::kit::KitBorder;
use crate::ui::layout;
use crate::ui::layout::Flexible;

fn tile_for_widget(
    state: &AppState,
    board: &datazen_ui_api::NativeDashboardBoard,
    (id, title): (u64, &str),
    exact: Option<&datazen_ui_api::NativeDashboardWidgetIdentity>,
    theme: tok::Theme,
    k: &rune_kit::Kit,
) -> El {
    let delete = exact.and_then(|identity| native_delete::action(state, k, board, Some(identity)));
    let report = state
        .desktop
        .supports_native_legacy_dashboard_report()
        .then(|| match exact {
            Some(identity) => {
                let (action, body) = super::super::dashboard::native_legacy_report::view(
                    state, &board.id, identity, id, k,
                );
                (Some(action), body)
            }
            None => (
                None,
                text(t("dashboard.legacyReportUnavailable"))
                    .role("status")
                    .key(format!("dashboard-legacy-run-{}-unavailable", id))
                    .wrap()
                    .color(k.c.text_muted),
            ),
        });
    let report = if state.desktop.supports_native_dashboard_sql_add()
        && !state.desktop.supports_native_legacy_dashboard_report()
    {
        let edit = exact.and_then(|identity| {
            super::super::dashboard::native_widget_edit::button(
                state,
                &board.id,
                identity,
                datazen_ui_api::native_dashboard_widget_edit::Source::SavedSqlReport,
                k,
            )
        });
        let body = exact
            .and_then(|identity| {
                scheduled_report_chart(state, &board.id, identity, id, theme, k)
            })
            .unwrap_or_else(|| bar_chart(state, id, theme));
        let history = exact
            .filter(|identity| {
                state
                    .desktop
                    .native_dashboard_query_run_scope(
                        &board.id,
                        &identity.id,
                        &identity.workflow_id,
                    )
                    .is_some()
            })
            .map(|identity| {
                super::super::dashboard::native_query_history::button(&board.id, identity, k)
            });
        Some((Some(row().gap(4.0).children(history).children(edit)), body))
    } else {
        report
    };
    report_tile(state, (id, title.to_owned()), theme, k, true, delete, report)
}

fn layout_grid(
    state: &AppState,
    board: &datazen_ui_api::NativeDashboardBoard,
    identities: &[datazen_ui_api::NativeDashboardWidgetIdentity],
    responsive_columns: usize,
    width: f32,
    theme: tok::Theme,
    k: &rune_kit::Kit,
) -> El {
    const GAP: f32 = 12.0;
    let columns = if responsive_columns <= 1 {
        1
    } else {
        super::super::dashboard::DASHBOARD_GRID_COLUMNS as usize
    };
    let mut grid = layout::flexible_column("dashboard-report-grid").gap(GAP);
    for indices in super::super::dashboard::dashboard_layout_grid_rows(identities, columns) {
        let mut grid_row = row().fit_width().gap(GAP);
        for index in indices {
            let identity = &identities[index];
            let datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart { native_id } =
                identity.source
            else {
                continue;
            };
            let tile = tile_for_widget(state, board, (native_id, &identity.title), Some(identity), theme, k)
                .min_h(identity.layout.h.clamp(2, 12) as f32 * 80.0)
                .child(super::super::dashboard::dashboard_layout_controls(
                    &board.id, identities, identity, index, k,
                ));
            let tile_width = super::super::dashboard::dashboard_layout_width_points(
                width, identity, columns, GAP,
            );
            grid_row = grid_row.child(tile.w(tile_width).min_w(0.0));
        }
        grid = grid.child(grid_row);
    }
    if !state.dashboard.dashboard_report_open {
        grid = grid.child(add_report_tile(k, width));
    }
    grid
}

pub(super) fn report_tile(
    state: &AppState,
    (id, caption): (u64, String),
    theme: tok::Theme,
    k: &rune_kit::Kit,
    native: bool,
    delete: Option<El>,
    report: Option<(Option<El>, El)>,
) -> El {
    let (action, body) = report.unwrap_or_else(|| (None, bar_chart(state, id, theme)));
    let tile = col()
        .key(format!("widget-{}", id))
        .gap(4.0)
        .px(8.0)
        .py(6.0)
        .framed(k, 8.0, k.c.bg_base)
        .shrink()
        .child(
            super::super::dashboard::chart_widget_tile::card_header_shell(
                format!("widget-head-{}", id),
                crate::ui::typography::label(theme, caption),
            )
            .h(24.0)
            .children(action)
            .children(delete),
        )
        .child(body);
    if native {
        tile.fit_width().h(320.0)
    } else {
        tile.w_full()
    }
}

pub(super) fn native_report_grid(
    state: &AppState,
    board: &datazen_ui_api::NativeDashboardBoard,
    older_widgets: &[DashboardWidget],
    identities: Option<&[datazen_ui_api::NativeDashboardWidgetIdentity]>,
    theme: tok::Theme,
    k: &rune_kit::Kit,
) -> El {
    let measured_width = rune::memo::layout_with("dashboard-report-grid", |rect| rect[2]);
    let (responsive_columns, fallback_track_width) = dashboard_column_geometry(measured_width);
    let width = measured_width
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(420.0);
    let grid = if let Some(identities) = identities.filter(|widgets| !widgets.is_empty()) {
        layout_grid(state, board, identities, responsive_columns, width, theme, k)
    } else {
        let count = older_widgets.len() + usize::from(!state.dashboard.dashboard_report_open);
        layout::flexible_stack("dashboard-report-grid", 12.0)
            .equal_columns(responsive_columns)
            .children((0..count).map(|index| match older_widgets.get(index) {
                Some(widget) => tile_for_widget(state, board, (widget.id, &widget.title), None, theme, k),
                None => add_report_tile(k, fallback_track_width),
            }))
    };
    let empty = identities.map_or(older_widgets.is_empty(), |widgets| widgets.is_empty());
    layout::pane(if empty {
        "dashboard-empty"
    } else {
        "dashboard-widget-list"
    })
    .padding(16.0)
    .scroll(ScrollSpec::default())
    .child(grid)
}
