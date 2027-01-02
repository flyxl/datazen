use super::*;

impl AppState {
    pub(in crate::views::dashboard) fn selected_basic_report_owner_is_current(&self, board: &str) -> bool {
        if !self.uses_exact_dashboard_route() {
            return false;
        }
        let active = self.preferred_dashboard_id();
        active.as_deref() == Some(board)
            && self
                .desktop
                .resolve_native_dashboard_board(board)
                .is_ok_and(|found| found.is_some_and(|found| found.id == board))
    }

    pub(super) fn open_selected_basic_report(&mut self, board: &str) {
        if self.dashboard.dashboard_report_open || !self.native_dashboard_rename_available() {
            return;
        }
        self.dashboard.widget_error = None;
        match super::super::native_basic_sql_draft::Draft::prepare_selected(self, board) {
            Ok(draft) => {
                self.dashboard.dashboard_report_open = true;
                self.dashboard.basic_dashboard_sql_draft = Some(draft);
            }
            Err(_) => self.dashboard.widget_error = Some(t("dashboard.reportNeedsConnection").into()),
        }
    }

    pub(in crate::views::dashboard) fn open_selected_sql_report(&mut self, board: &str) {
        if !self.native_dashboard_rename_available()
            || !self.selected_basic_report_owner_is_current(board)
        {
            return;
        }
        self.dashboard.widget_error = None;
        self.open_stock_sql_drawer(board);
        self.dashboard.stock_sql_prepare_failed = false;
    }

    pub(crate) fn refresh_visible_dashboard_reports(&mut self, only_on_open: bool) {
        if self.active != Section::Dashboards
            || self.dashboard.native_dashboard_selection.widget_edit.is_open()
        {
            return;
        }
        let board = self.preferred_dashboard_id();
        let Some(board) = board else {
            return;
        };
        let Ok(Some(readback)) = self.desktop.read_native_dashboard(&board) else {
            return;
        };
        let on_open = only_on_open.then(|| self.desktop.native_dashboard_on_open_reports(&board));
        for widget in readback.widgets {
            if on_open
                .as_ref()
                .is_some_and(|ids| !ids.contains(&widget.id))
            {
                continue;
            }
            match widget.source {
                NativeDashboardWidgetSource::RetainedQueryChart => {
                    self.refresh_query_chart(datazen_ui_api::NativeDashboardQueryRefresh {
                        epoch: 0,
                        board_id: board.clone(),
                        widget_id: widget.id,
                        workflow_id: widget.workflow_id,
                    });
                }
                NativeDashboardWidgetSource::LegacyDefaultChart { native_id }
                    if !only_on_open || !self.dashboard.widget_bars.contains_key(&native_id) =>
                {
                    self.refresh_saved_dashboard_sql(native_id);
                }
                _ => {}
            }
        }
    }

    pub(super) fn refresh_exact_legacy_chart(&mut self, board: &str, widget_id: &str, chart_id: u64) {
        if self.active != Section::Dashboards
            || self.dashboard.native_dashboard_selection.widget_edit.is_open()
        {
            return;
        }
        let current = self.preferred_dashboard_id();
        if current.as_deref() != Some(board) {
            return;
        }
        let Ok(Some(readback)) = self.desktop.read_native_dashboard(board) else {
            return;
        };
        if readback.board.id != board
            || !readback.widgets.iter().any(|entry| {
                entry.id == widget_id
                    && entry.source
                        == (NativeDashboardWidgetSource::LegacyDefaultChart {
                            native_id: chart_id,
                        })
            })
        {
            return;
        }
        if self.desktop.supports_native_dashboard_sql_add() {
            self.refresh_saved_dashboard_sql(chart_id);
        } else {
            self.begin_widget_bars_read(chart_id);
        }
    }
}

pub(in crate::views::dashboard) const BASIC_REPORT_ADD: &str = "dashboard-exact-basic-add";

pub(in crate::views::dashboard) fn basic_report_add_available(state: &AppState, board: &str) -> bool {
    state
        .desktop
        .supports_selected_native_basic_dashboard_sql_draft(board)
        && !state.desktop.supports_native_dashboard_report_create()
        && !state.desktop.supports_native_dashboard_captured_query_add()
        && !state.desktop.supports_native_dashboard_pending_query()
}
