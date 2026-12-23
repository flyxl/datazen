use super::*;

fn legacy_widget<'a>(
    widgets: &'a [DashboardWidget],
    identity: &datazen_ui_api::NativeDashboardWidgetIdentity,
) -> Option<&'a DashboardWidget> {
    let datazen_ui_api::NativeDashboardWidgetSource::LegacyDefaultChart { native_id } =
        identity.source
    else {
        return None;
    };
    widgets
        .iter()
        .find(|widget| widget.id == native_id && widget.title == identity.title)
}

fn tile_for_widget(
    state: &AppState,
    board: &datazen_ui_api::NativeDashboardBoard,
    widget: &DashboardWidget,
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
                    state, &board.id, identity, widget.id, k,
                );
                (Some(action), body)
            }
            None => (
                None,
                text(t("dashboard.legacyReportUnavailable"))
                    .role("status")
                    .key(format!("dashboard-legacy-run-{}-unavailable", widget.id))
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
                scheduled_report_chart(state, &board.id, identity, widget.id, theme, k)
            })
            .unwrap_or_else(|| bar_chart(state, widget.id, theme));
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
    report_tile(state, widget, theme, k, true, delete, report)
}

fn layout_grid(
    state: &AppState,
    board: &datazen_ui_api::NativeDashboardBoard,
    widgets: &[DashboardWidget],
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
    let mut grid = col()
        .key("dashboard-report-grid")
        .w_full()
        .min_w(0.0)
        .gap(GAP);
    for indices in super::super::dashboard::dashboard_layout_grid_rows(identities, columns) {
        let mut grid_row = row().w_full().min_w(0.0).gap(GAP);
        for index in indices {
            let identity = &identities[index];
            let Some(widget) = legacy_widget(widgets, identity) else {
                continue;
            };
            let tile = tile_for_widget(state, board, widget, Some(identity), theme, k)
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
    if !state.dashboard_report_open {
        grid = grid.child(add_report_tile(k, width));
    }
    grid
}

pub(super) fn report_tile(
    state: &AppState,
    widget: &DashboardWidget,
    theme: tok::Theme,
    k: &rune_kit::Kit,
    native: bool,
    delete: Option<El>,
    report: Option<(Option<El>, El)>,
) -> El {
    let (action, body) = report.unwrap_or_else(|| (None, bar_chart(state, widget.id, theme)));
    let tile = col()
        .key(format!("widget-{}", widget.id))
        .gap(4.0)
        .px(8.0)
        .py(6.0)
        .radius(8.0)
        .shrink()
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base)
        .child(
            super::super::dashboard::chart_widget_tile::card_header_shell(
                format!("widget-head-{}", widget.id),
                text(if native {
                    widget.title.clone()
                } else {
                    format!("#{} · {} · {}", widget.id, widget.title, widget.kind)
                })
                .font(type_::LABEL)
                .color(theme.text),
            )
            .h(24.0)
            .children(action)
            .children(delete),
        )
        .child(body);
    if native {
        tile.w_full().min_w(0.0).h(320.0)
    } else {
        tile.w_full()
    }
}

pub(super) fn native_report_grid(
    state: &AppState,
    board: &datazen_ui_api::NativeDashboardBoard,
    widgets: &[DashboardWidget],
    theme: tok::Theme,
    k: &rune_kit::Kit,
) -> El {
    let readback = state
        .desktop
        .read_native_dashboard(&board.id)
        .ok()
        .flatten();
    let measured_width = rune::memo::layout_with("dashboard-report-grid", |rect| rect[2]);
    let (responsive_columns, fallback_track_width) = dashboard_column_geometry(measured_width);
    let width = measured_width
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(420.0);
    let layout_identities = readback
        .as_ref()
        .filter(|data| data.board.id == board.id)
        .map(|data| data.widgets.as_slice())
        .filter(|identities| {
            !widgets.is_empty()
                && identities.len() == widgets.len()
                && identities
                    .iter()
                    .all(|identity| legacy_widget(widgets, identity).is_some())
        });
    let grid = if let Some(identities) = layout_identities {
        layout_grid(
            state,
            board,
            widgets,
            identities,
            responsive_columns,
            width,
            theme,
            k,
        )
    } else {
        let count = widgets.len() + usize::from(!state.dashboard_report_open);
        col()
            .key("dashboard-report-grid")
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .equal_columns(responsive_columns)
            .children((0..count).map(|index| match widgets.get(index) {
                Some(widget) => {
                    let exact = readback
                        .as_ref()
                        .filter(|data| data.board.id == board.id)
                        .and_then(|data| {
                            let mut matches = data.widgets.iter().filter(|identity| {
                                legacy_widget(std::slice::from_ref(widget), identity).is_some()
                            });
                            let exact = matches.next()?;
                            matches.next().is_none().then_some(exact)
                        });
                    tile_for_widget(state, board, widget, exact, theme, k)
                }
                None => add_report_tile(k, fallback_track_width),
            }))
    };
    col()
        .key(if widgets.is_empty() {
            "dashboard-empty"
        } else {
            "dashboard-widget-list"
        })
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(16.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(grid)
}
