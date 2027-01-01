//! A tile reads only the saved artifact owned by its source. Opening the
//! dashboard must not request a refresh or execute an attached workflow.
use super::super::retained_table::{captured_table, query_view_table};
use super::*;
use crate::ui::button::KeyedButton;
use crate::views::{dashboard, dashboards_workflows};
use datazen_ui_api::{
    NativeDashboardCaptureError as CaptureError, NativeDashboardQueryViewState as View,
    NativeDashboardWidgetSource as Widget,
};

fn load_capture(state: &AppState, board: &str, widget: &NativeDashboardWidgetIdentity) -> Capture {
    let desktop = &state.desktop;
    Some(match widget.source {
        Widget::SavedWorkflowTable => desktop
            .read_native_dashboard_capture(
                board,
                &widget.id,
                &widget.workflow_id,
                widget.captured_run_id.as_deref()?,
            )
            .map(|table| RetainedBody::Table(Arc::new(table))),
        Widget::RetainedQueryChart => desktop
            .read_native_dashboard_query_chart(board, &widget.id, &widget.workflow_id)
            .map(RetainedBody::QueryChart),
        _ => return None,
    })
}

type Capture = Option<Result<RetainedBody, CaptureError>>;

fn capture_output(
    widget: &NativeDashboardWidgetIdentity,
    capture: &Capture,
    view: View,
    dark: bool,
    k: &Kit,
) -> El {
    let problem = |key: &str, msg: &str| notice(k, key, msg, true);
    let empty = |key: &str, msg: &str| notice(k, key, msg, false);
    match capture {
        Some(Ok(RetainedBody::Table(data))) => captured_table(data, k),
        Some(Ok(RetainedBody::QueryChart(chart))) => match view {
            View::SqlError => problem(
                &format!("dashboard-query-latest-sql-error-{}", widget.id),
                "dashboard.runError",
            ),
            View::Timeout => problem(
                &format!("dashboard-query-latest-timeout-{}", widget.id),
                "dashboard.runTimeout",
            ),
            View::Unknown => problem(
                "dashboard-exact-query-table-stale",
                "dashboard.nativeAttachStaleQuery",
            ),
            View::Ready | View::Alert if chart.preferred_display == ProjectionDisplay::Table => {
                query_view_table(&chart.table, false, k)
            }
            View::Ready | View::Alert => dashboard::query_result_chart::mount_inline(chart, dark),
        },
        _ if widget.source == Widget::SavedWorkflowTable => match capture {
            None => empty(
                "dashboard-exact-output-not-run",
                "dashboard.nativeWorkflowNotRun",
            ),
            Some(Err(CaptureError::NoLongerRetained)) => empty(
                "dashboard-exact-output-no-longer-retained",
                "dashboard.nativeWorkflowCaptureRemoved",
            ),
            Some(Err(CaptureError::NotTabular)) => problem(
                "dashboard-exact-output-error",
                "dashboard.nativeWorkflowOutputError",
            ),
            _ => problem(
                "dashboard-exact-capture-read-error",
                "dashboard.nativeWorkflowCaptureError",
            ),
        },
        Some(Err(CaptureError::NoLongerRetained)) => empty(
            "dashboard-exact-query-result-expired",
            "dashboard.nativeQueryCaptureRemoved",
        ),
        Some(Err(CaptureError::PermissionDenied)) => problem(
            "dashboard-exact-query-result-denied",
            "dashboard.nativeQueryRefreshDenied",
        ),
        _ => problem(
            "dashboard-exact-query-result-error",
            "dashboard.nativeAttachStaleQuery",
        ),
    }
}

pub(super) fn tile(
    state: &AppState,
    selected: &NativeDashboardBoard,
    widget: &NativeDashboardWidgetIdentity,
    theme: tok::Theme,
    dark: bool,
    k: &Kit,
) -> (El, Option<RetainedBody>, bool) {
    use dashboard::native_workflow_widget as workflow;
    let board = selected.id.as_str();
    let mut tile = crate::ui::layout::stack(format!("dashboard-exact-widget-{}", widget.id), 6.0)
        .padding(8.0)
        .framed(k, k.radius.md, k.c.bg_base);
    let pending_title_min = if widget.source == Widget::PendingQueryReport {
        56.0
    } else {
        0.0
    };
    let retained_card = widget.source == Widget::RetainedQueryChart;
    let mut header =
        crate::ui::layout::aligned_row(format!("dashboard-exact-widget-header-{}", widget.id), 4.0)
            .min_h(24.0)
            .child(
                typography::strong_caption(k, widget.title.clone())
                    .key(format!("dashboard-exact-widget-title-{}", widget.id))
                    .grow(1.0)
                    .min_w(pending_title_min)
                    .truncate(),
            );
    if retained_card {
        tile = tile.padding(0.0);
        header = header
            .px(8.0)
            .py(6.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
    }
    let capture = load_capture(state, board, widget);
    let retained = capture.as_ref().and_then(|read| read.as_ref().ok());
    let query = match retained {
        Some(RetainedBody::QueryChart(chart)) => Some(chart),
        _ => None,
    };
    let query_view = query.and_then(|chart| {
        Some((
            QueryViewOwner::for_widget(state, board, widget)?,
            chart.config_revision.as_ref()?,
        ))
    });
    let view_notice = state
        .native_dashboard_selection
        .retained_view_notice
        .as_ref()
        .filter(|(saved, _)| query_view.as_ref().is_some_and(|(owner, _)| owner == saved))
        .map(|(_, status)| *status);
    // Replace the former per-card validity read. The same verified snapshot
    // supplies the latest terminal; no history index scan or SQL on render.
    let presentation = query_view
        .as_ref()
        .map_or(View::Unknown, |(owner, revision)| {
            owner.view_state(state, revision)
        });
    let query_view_valid = matches!(presentation, View::Ready | View::Alert);
    if presentation == View::Alert {
        header = header.child(dashboards_workflows::report_alert_badge(k.c.text_base));
    }
    let visible_capture = query.is_none() || query_view_valid;
    let selected_table = query_view_valid
        && query.is_some_and(|chart| chart.preferred_display == ProjectionDisplay::Table);
    header = header.children(
        query_view
            .as_ref()
            .filter(|_| query_view_valid)
            .map(|(owner, revision)| query_view_switch(owner, revision, selected_table, k)),
    );
    if retained_card {
        header = header
            .child(dashboard::query_refresh::button(
                state, board, widget, dark, k,
            ))
            .child(dashboard::native_query_history::button(board, widget, k));
    }
    let target = datazen_ui_api::native_dashboard_workflow_widget::Target {
        board: board.to_owned(),
        widget: widget.id.clone(),
        workflow: widget.workflow_id.clone(),
    };
    let has_active_projection =
        widget.source == Widget::SavedWorkflowTable && workflow::has_current_output(state, &target);
    if let Some(body) = retained.filter(|_| {
        visible_capture
            && !has_active_projection
            && !state.native_dashboard_selection.query_refresh.has_pending()
    }) {
        let request = RetainedExpansion {
            board: board.to_owned(),
            widget: widget.clone(),
            body: body.clone(),
            serial: state.native_dashboard_selection.expand_serial,
            opener_ring: false,
            config: RetainedChartControls::default(),
            query_owner: query_view.map(|(owner, _)| owner),
        };
        let key = request.opener();
        let invoke = move |state: &mut AppState, tx: &mut Tx| {
            state.expand_retained_dashboard_widget(request.clone(), tx);
        };
        let button = dashboard::chart_widget_tile::header_icon(
            k,
            &key,
            t("dashboard.expand"),
            &crate::icons::ICON_MAXIMIZE_2,
        );
        header = header.child(crate::ui::dialog::on_activate(button, key, invoke));
    }
    use datazen_ui_api::native_dashboard_widget_edit::Source;
    let title_source = match retained {
        Some(RetainedBody::QueryChart(chart)) => chart
            .config_revision
            .clone()
            .map(|expected| Source::QueryChart { expected }),
        Some(RetainedBody::Table(_)) => widget
            .captured_run_id
            .clone()
            .map(|run_id| Source::WorkflowTable { run_id }),
        None if widget.source == Widget::SavedWorkflowTable && widget.captured_run_id.is_none() => {
            state
                .desktop
                .native_dashboard_workflow_widget_scope(&target)
                .map(|ticket| Source::Projection { ticket })
        }
        None if matches!(widget.source, Widget::LegacyDefaultChart { .. })
            && !state.desktop.supports_native_legacy_dashboard_report()
            && state.desktop.supports_native_dashboard_sql_add() =>
        {
            Some(Source::SavedSqlReport)
        }
        None => None,
    };
    header =
        header.children(title_source.and_then(|source| {
            dashboard::native_widget_edit::button(state, board, widget, source, k)
        }));
    if let Some(status) = view_notice {
        tile = tile.child(notice(
            k,
            "dashboard-retained-display-notice",
            status.message(),
            true,
        ));
    }
    let mut pending_body = None;
    if widget.source == Widget::PendingQueryReport {
        // Other source layouts are unaffected. The pending report title
        // shares one wrapping header with the exact qualified controls.
        header = header.flex_wrap();
        if let Some((actions, body)) = workflow::pending_chrome(state, &target, dark, k) {
            header = header.children(actions);
            pending_body = Some(body);
        }
        if state.desktop.supports_native_dashboard_pending_query() {
            header = header.child(dashboard::native_widget_edit::pending_button(
                board,
                Some(&widget.id),
                k,
            ));
        }
    }
    tile = tile.child(header.children(dashboard::native_delete::action(
        state,
        k,
        selected,
        Some(widget),
    )));
    match widget.source {
        Widget::SavedWorkflowTable => {
            tile = tile.children(workflow::visible(state, &target, false, dark, k));
            // A verified current run supersedes the creation capture.
            if !has_active_projection {
                tile = tile.child(capture_output(widget, &capture, presentation, dark, k));
            }
        }
        Widget::RetainedQueryChart => {
            // Connection failures have no run ID. Keep them alongside the last SQL terminal.
            tile = tile
                .children(dashboard::query_refresh::failure(state, &widget.id, k))
                .child(capture_output(widget, &capture, presentation, dark, k));
        }
        Widget::LegacyDefaultChart { native_id } => {
            if state.desktop.supports_native_legacy_dashboard_report() {
                let (action, body) =
                    dashboard::native_legacy_report::view(state, board, widget, native_id, k);
                return (tile.child(action).child(body), None, false);
            }
            // Preserve the old bars if already cached. An explicit request
            // only touches this exact legacy hidden-SQL widget; route entry
            // and Workflow attachment never issue any such request.
            let refresh_board = board.to_owned();
            let widget_id = widget.id.clone();
            let mut actions = row()
                .key(format!("dashboard-exact-chart-actions-{native_id}"))
                .gap(8.0)
                .child(
                    crate::ui::button::regular(t("dashboard.refreshWidget"), ButtonVariant::Ghost)
                        .on_press(move |state: &mut AppState| {
                            state.refresh_exact_legacy_chart(&refresh_board, &widget_id, native_id)
                        })
                        .build_keyed(k, format!("dashboard-exact-chart-refresh-{native_id}")),
                );
            if let Some(generation) = ready_generation(state, native_id) {
                let request = ExpandedChart {
                    board: board.to_owned(),
                    widget: widget.id.clone(),
                    workflow: widget.workflow_id.clone(),
                    native_id,
                    generation,
                    serial: state.native_dashboard_selection.expand_serial,
                    opener_ring: false,
                };
                actions = actions.child(
                    crate::ui::button::regular(t("dashboard.expand"), ButtonVariant::Ghost)
                        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
                            s.expand_exact_dashboard_chart(request.clone(), tx)
                        })
                        .build_keyed(k, format!("dashboard-exact-chart-expand-{native_id}")),
                );
            }
            if state
                .desktop
                .native_dashboard_query_run_scope(board, &widget.id, &widget.workflow_id)
                .is_some()
            {
                actions = actions.child(dashboard::native_query_history::button(board, widget, k));
            }
            let chart = dashboards_workflows::scheduled_report_chart(
                state, board, widget, native_id, theme, k,
            )
            .unwrap_or_else(|| dashboards_workflows::bar_chart(state, native_id, theme));
            tile = tile.child(actions).child(chart);
        }
        Widget::PendingQueryReport => {
            // Keep this report's grid slot when its connection no longer
            // qualifies. The live body and its controls stay absent until
            // the original read-only source returns.
            if let Some(body) = pending_body {
                tile = tile.child(body);
            } else {
                tile = tile.child(
                    crate::ui::layout::pane("dashboard-pending-query-source-status")
                        .px(8.0)
                        .center()
                        .child(
                            notice(
                                k,
                                "dashboard-pending-query-source-required",
                                "dashboard.pendingQuerySourceRequired",
                                false,
                            )
                            .align(rune::Align::Center),
                        ),
                );
            }
        }
        Widget::IdleSqlTable | Widget::IdleSqlChart => {
            // The stock Save path supplies only a recipe, never a run or
            // artifact lease. Do not offer execution or an empty result grid.
            tile = tile.child(dashboard::native_integer_tile::body(
                state, board, widget, dark, k,
            ));
        }
        Widget::MissingWorkflow => {
            tile = tile.child(notice(
                k,
                "dashboard-exact-workflow-missing",
                "dashboard.nativeWorkflowMissing",
                true,
            ));
        }
        Widget::UnsupportedWidget => {
            tile = tile.child(notice(
                k,
                "dashboard-exact-widget-unsupported",
                "dashboard.nativeWorkflowUnsupported",
                true,
            ));
        }
    }
    (
        tile,
        capture.and_then(Result::ok).filter(|_| visible_capture),
        matches!(presentation, View::SqlError | View::Timeout),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(state: &(View, Capture), _: &mut rune::Cx<(View, Capture)>) -> El {
        let widget = NativeDashboardWidgetIdentity {
            id: "orders".into(),
            title: "Orders".into(),
            workflow_id: "wf".into(),
            source: Widget::RetainedQueryChart,
            captured_run_id: None,
            layout: Default::default(),
        };
        capture_output(&widget, &state.1, state.0, false, kit(false))
    }

    #[test]
    fn retained_table_visibility_follows_the_verified_snapshot() {
        let chart = Arc::new(NativeDashboardQueryChart {
            preferred_display: ProjectionDisplay::Table,
            config: Default::default(),
            table: NativeWorkflowDashboardTable {
                columns: vec![],
                rows: vec![],
                truncated: false,
            },
            config_revision: Some(NativeDashboardQueryChartConfigRevision::from_host_revision(
                "r1".into(),
            )),
        });
        let saved = || Ok(RetainedBody::QueryChart(chart.clone()));
        let table = "dashboard-query-retained-table";
        for (status, read, key) in [
            (View::Ready, saved(), table),
            (View::Alert, saved(), table),
            (View::Unknown, saved(), "dashboard-exact-query-table-stale"),
            (
                View::SqlError,
                saved(),
                "dashboard-query-latest-sql-error-orders",
            ),
            (
                View::Timeout,
                saved(),
                "dashboard-query-latest-timeout-orders",
            ),
            (
                View::Unknown,
                Err(CaptureError::NoLongerRetained),
                "dashboard-exact-query-result-expired",
            ),
            (
                View::Unknown,
                Err(CaptureError::PermissionDenied),
                "dashboard-exact-query-result-denied",
            ),
            (
                View::Unknown,
                Err(CaptureError::IdentityMismatch),
                "dashboard-exact-query-result-error",
            ),
        ] {
            let mut rt = rune::Runtime::new(
                (status, Some(read)),
                view,
                (560.0, 320.0),
                rune::Env::new(false, 1.0),
            );
            for _ in 0..3 {
                rt.frame(1.0 / 60.0);
            }
            let elements = rt.elements();
            let visible = |id: &str| {
                elements
                    .iter()
                    .any(|e| !e.exiting && e.key.as_deref() == Some(id))
            };
            assert!(visible(key), "{key}");
            assert_eq!(visible(table), key == table, "{key}");
        }
    }
}
