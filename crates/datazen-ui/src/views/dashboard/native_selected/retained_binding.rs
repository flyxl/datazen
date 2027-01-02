//! Saved Query table/chart preference and its exact binding controls.
use super::*;

impl AppState {
    fn select_retained_query_view(
        &mut self,
        owner: &QueryViewOwner,
        revision: &NativeDashboardQueryChartConfigRevision,
        table: bool,
        tx: &mut Tx,
    ) {
        let state = &self.native_dashboard_selection;
        if self.active != Section::Dashboards
            || self.dashboard_report_open
            || !state.admits_query_history()
            || state.query_refresh.has_pending()
        {
            return;
        }
        if !self.dashboard_selected(&owner.board) || !owner.current(self, revision) {
            return;
        }
        let result =
            self.desktop
                .update_native_dashboard_query_view(NativeDashboardQueryViewUpdate {
                    board_id: owner.board.clone(),
                    widget_id: owner.widget.clone(),
                    workflow_id: owner.workflow.clone(),
                    scope: owner.scope.clone(),
                    expected: revision.clone(),
                    display: if table {
                        ProjectionDisplay::Table
                    } else {
                        ProjectionDisplay::Chart
                    },
                });
        self.native_dashboard_selection.retained_view_notice = result.err().map(|error| {
            (
                owner.clone(),
                match error {
                    NativeDashboardQueryChartConfigUpdateError::InvalidConfig => {
                        ChartSaveNotice::Invalid
                    }
                    NativeDashboardQueryChartConfigUpdateError::Stale => ChartSaveNotice::Stale,
                    _ => ChartSaveNotice::Unverified,
                },
            )
        });
        tx.focus(
            query_view_key(&owner.widget, table),
            tx.by_keys() || tx.focus_visible(),
        );
    }
}

fn query_view_key(widget: &str, table: bool) -> String {
    format!(
        "dashboard-query-view-{}-{widget}",
        if table { "table" } else { "chart" }
    )
}

pub(super) fn query_view_switch(
    owner: &QueryViewOwner,
    revision: &NativeDashboardQueryChartConfigRevision,
    selected: bool,
    k: &Kit,
) -> El {
    row()
        .key(format!("dashboard-query-view-toggle-{}", owner.widget))
        .role("group")
        .items_center()
        .shrink()
        .outlined(k, k.radius.sm)
        .children([false, true].into_iter().map(|table| {
            let key = query_view_key(&owner.widget, table);
            let owner = owner.clone();
            let revision = revision.clone();
            let activate = move |state: &mut AppState, tx: &mut Tx| {
                state.select_retained_query_view(&owner, &revision, table, tx)
            };
            let label = t(if table {
                "dashboard.tileTable"
            } else {
                "dashboard.tileChart"
            });
            let button = super::super::chart_widget_tile::view_segment(k, &key, label, selected == table);
            crate::ui::dialog::on_activate(button, key, activate)
        }))
}
