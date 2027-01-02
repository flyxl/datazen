//! Exact retained/legacy expansion lifecycle, focus, revision and chart editing.
use super::*;

impl AppState {
    pub(crate) fn retire_exact_dashboard_chart(&mut self) {
        self.retire_widget_title_edit();
        let selection = &mut self.native_dashboard_selection;
        selection.expanded = None;
        selection.history.close();
        selection.workflow_widget.close_presentations();
        selection.integer.reset(self.desktop.as_mut());
        selection.expand_serial = selection.expand_serial.saturating_add(1);
    }

    fn exact_dashboard_chart_is_current(&self, request: &ExpandedChart) -> bool {
        if self.active != Section::Dashboards || !request.has_current_bars(self) {
            return false;
        }
        // Mirror the actual page's list admission as well as exact readback;
        // a list failure hides the entire board even if an old ID still resolves.
        self.listed_dashboard(&request.board)
            .is_some_and(|readback| {
                readback
                    .widgets
                    .iter()
                    .any(|widget| request.matches_widget(&readback.board.id, widget))
            })
    }

    // No new wake source. This cheap early return is the entire cost when
    // collapsed; the stock adapter's readback uses live in-memory snapshots.
    pub(crate) fn retire_invalid_exact_dashboard_chart(&mut self, tx: &mut Tx) -> bool {
        let retired_edit = self.retire_invalid_widget_title_edit();
        let retired_history = self.retire_invalid_query_history();
        let Some(expansion) = &self.native_dashboard_selection.expanded else {
            return retired_history || retired_edit;
        };
        use datazen_ui_api::NativeDashboardQueryViewState as View;
        let terminal_focus = match expansion {
            Expansion::Legacy(chart) if self.exact_dashboard_chart_is_current(chart) => {
                return retired_history || retired_edit
            }
            Expansion::Retained(open) => match self.retained_expansion_state(open) {
                View::Ready | View::Alert => return retired_history || retired_edit,
                View::SqlError | View::Timeout => {
                    let owns_focus = tx.focused().is_none_or(|k| {
                        k == RETAINED_COLLAPSE || k.starts_with("chart-axis-") || k == open.opener()
                    });
                    let ring = open.opener_ring || tx.by_keys() || tx.focus_visible();
                    // Expand no longer exists. Retire this one exact modal,
                    // then return to the still-mounted History of the same tile.
                    Some((
                        owns_focus,
                        format!("dashboard-query-history-open-{}", open.widget.id),
                        ring,
                    ))
                }
                View::Unknown => None,
            },
            Expansion::Legacy(_) => None,
        };
        if let Some((restore, key, ring)) = terminal_focus {
            let s = &mut self.native_dashboard_selection;
            s.expanded = None;
            s.expand_serial = s.expand_serial.saturating_add(1);
            if restore {
                tx.return_focus(key, ring);
            }
            return true;
        }
        self.retire_exact_dashboard_chart();
        true
    }

    pub(super) fn expand_exact_dashboard_chart(&mut self, mut request: ExpandedChart, tx: &mut Tx) {
        if self.native_dashboard_selection.history.is_open()
            || self.native_dashboard_selection.widget_edit.is_open()
            || self.native_dashboard_selection.expand_serial != request.serial
            || !self.exact_dashboard_chart_is_current(&request)
        {
            return;
        }
        let Some(serial) = request.serial.checked_add(1) else {
            return;
        };
        request.serial = serial;
        request.opener_ring = tx.by_keys() || tx.focus_visible();
        self.native_dashboard_selection.expand_serial = serial;
        self.native_dashboard_selection.expanded = Some(Expansion::Legacy(request));
    }

    pub(super) fn collapse_exact_dashboard_chart(&mut self, serial: u64, tx: &mut Tx) {
        if self.active != Section::Dashboards {
            return;
        }
        let Some(Expansion::Legacy(chart)) =
            self.native_dashboard_selection.expanded.as_ref().filter(
                |expansion| matches!(expansion, Expansion::Legacy(chart) if chart.serial == serial),
            )
        else {
            return;
        };
        let opener = format!("dashboard-exact-chart-expand-{}", chart.native_id);
        let focus = tx
            .focused()
            .is_none_or(|key| key == CHART_COLLAPSE || key == opener.as_str())
            && self.exact_dashboard_chart_is_current(chart);
        let ring = chart.opener_ring || tx.by_keys() || tx.focus_visible();
        self.retire_exact_dashboard_chart();
        if focus {
            // Requests only this canonical opener if it is still shown and
            // focusable in the post-close frame; no neighboring tile fallback.
            tx.focus(opener, ring);
        }
    }

    pub(super) fn retained_expansion_is_current(&self, retained: &RetainedExpansion) -> bool {
        use datazen_ui_api::NativeDashboardQueryViewState as View;
        matches!(
            self.retained_expansion_state(retained),
            View::Ready | View::Alert
        )
    }

    fn retained_expansion_state(
        &self,
        retained: &RetainedExpansion,
    ) -> datazen_ui_api::NativeDashboardQueryViewState {
        use datazen_ui_api::NativeDashboardQueryViewState as View;
        if self.active != Section::Dashboards
            || self.native_dashboard_selection.query_refresh.has_pending()
        {
            return View::Unknown;
        }
        if self
            .owned_dashboard_widget(&retained.board, |widget| {
                retained.matches_tile(&retained.board, widget)
            })
            .is_none()
        {
            return View::Unknown;
        }
        match &retained.body {
            RetainedBody::Table(_) => View::Ready,
            RetainedBody::QueryChart(chart) => retained
                .query_owner
                .as_ref()
                .zip(chart.config_revision.as_ref())
                .map_or(View::Unknown, |(owner, revision)| {
                    owner.view_state(self, revision)
                }),
        }
    }

    pub(super) fn expand_retained_dashboard_widget(&mut self, mut retained: RetainedExpansion, tx: &mut Tx) {
        let selection = &self.native_dashboard_selection;
        if selection.expanded.is_some()
            || selection.history.is_open()
            || selection.widget_edit.is_open()
            || selection.expand_serial != retained.serial
            || selection.deletion.has_prompt()
            || selection.rename.is_active()
            || self.dashboard_report_open
            || !self.retained_expansion_is_current(&retained)
        {
            return;
        }
        let Some(next) = retained.serial.checked_add(1) else {
            return;
        };
        retained.serial = next;
        retained.opener_ring = tx.by_keys() || tx.focus_visible();
        self.native_dashboard_selection.expand_serial = next;
        self.native_dashboard_selection.expanded = Some(Expansion::Retained(retained));
        tx.focus(RETAINED_COLLAPSE, tx.by_keys());
    }

    pub(super) fn retained_chart_controls_mut(
        &mut self,
        serial: u64,
        revision: &NativeDashboardQueryChartConfigRevision,
    ) -> Option<&mut RetainedChartControls> {
        if self.active != Section::Dashboards {
            return None;
        }
        let Some(Expansion::Retained(open)) = &mut self.native_dashboard_selection.expanded else {
            return None;
        };
        let RetainedBody::QueryChart(chart) = &open.body else {
            return None;
        };
        if open.serial != serial
            || chart.config_revision.as_ref() != Some(revision)
            || open.config.notice.is_some_and(ChartSaveNotice::locked)
        {
            return None;
        }
        Some(&mut open.config)
    }

    pub(super) fn commit_retained_chart_config(
        &mut self,
        serial: u64,
        expected: &NativeDashboardQueryChartConfigRevision,
        next: crate::components::chart::chart_canvas::ChartConfig,
    ) {
        let selection = &self.native_dashboard_selection;
        let Some(Expansion::Retained(open)) = &selection.expanded else {
            return;
        };
        let RetainedBody::QueryChart(chart) = &open.body else {
            return;
        };
        if open.serial != serial
            || chart.config_revision.as_ref() != Some(expected)
            || open.config.notice.is_some_and(ChartSaveNotice::locked)
            || selection.deletion.has_prompt()
            || selection.rename.is_active()
            || self.dashboard_report_open
            || !self.retained_expansion_is_current(open)
        {
            return;
        }
        let Some(next_config) = super::super::query_result_chart::config_update(&chart.config, &next)
        else {
            return;
        };
        let request = NativeDashboardQueryChartConfigUpdate {
            board_id: open.board.clone(),
            widget_id: open.widget.id.clone(),
            workflow_id: open.widget.workflow_id.clone(),
            expected: expected.clone(),
            config: next_config.clone(),
        };
        let result = self
            .desktop
            .update_native_dashboard_query_chart_config(request);
        let Some(Expansion::Retained(open)) = &mut self.native_dashboard_selection.expanded else {
            return;
        };
        let RetainedBody::QueryChart(chart) = &mut open.body else {
            return;
        };
        if open.serial != serial || chart.config_revision.as_ref() != Some(expected) {
            return;
        }
        open.config.notice = match result {
            Ok(
                NativeDashboardQueryChartConfigOutcome::Updated { revision }
                | NativeDashboardQueryChartConfigOutcome::Unchanged { revision },
            ) => {
                // The exact host result attests the same retained rows. Adopt
                // its new revision/config, not a separately fetched artifact.
                let chart = Arc::make_mut(chart);
                chart.config_revision = Some(revision);
                chart.config = next_config;
                open.config.select_open.clear();
                None
            }
            Err(NativeDashboardQueryChartConfigUpdateError::InvalidConfig) => {
                Some(ChartSaveNotice::Invalid)
            }
            Err(NativeDashboardQueryChartConfigUpdateError::Stale) => Some(ChartSaveNotice::Stale),
            Err(
                NativeDashboardQueryChartConfigUpdateError::Unavailable
                | NativeDashboardQueryChartConfigUpdateError::PersistFailed,
            ) => Some(ChartSaveNotice::Unverified),
        };
    }

    pub(super) fn collapse_retained_dashboard_widget(&mut self, serial: u64, tx: &mut Tx) {
        let Some(Expansion::Retained(retained)) = &self.native_dashboard_selection.expanded else {
            return;
        };
        if retained.serial != serial || self.active != Section::Dashboards {
            return;
        }
        let opener = retained.opener();
        let restore = tx.focused().is_none_or(|key| {
            key == RETAINED_COLLAPSE
                || key == opener.as_str()
                || matches!(
                    key,
                    "chart-axis-config-collapse" | "chart-axis-config-toggle"
                )
        }) && self.retained_expansion_is_current(retained);
        let ring = retained.opener_ring || tx.by_keys() || tx.focus_visible();
        self.retire_exact_dashboard_chart();
        if restore {
            tx.return_focus(opener, ring);
        }
    }
}
