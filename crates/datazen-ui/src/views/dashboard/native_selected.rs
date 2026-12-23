//! Exact board readback, separate from the singleton hidden-SQL bar flow.
//! Entering this route or clicking a board must never execute a workflow.
use std::sync::Arc;

mod board_create;
pub(in crate::views) use board_create::new_board_action;
use board_create::NewBoardNotice;

use datazen_ui_api::dashboard_types::NativeWorkflowDashboardTable;
use datazen_ui_api::{
    native_dashboard_workflow_widget::ProjectionDisplay, NativeDashboardBoard,
    NativeDashboardCaptureError, NativeDashboardQueryChart, NativeDashboardQueryChartConfigOutcome,
    NativeDashboardQueryChartConfigRevision, NativeDashboardQueryChartConfigUpdate,
    NativeDashboardQueryChartConfigUpdateError, NativeDashboardQueryRunScope,
    NativeDashboardQueryViewUpdate, NativeDashboardWidgetIdentity, NativeDashboardWidgetSource,
};
use rune::{col, row, text, tok, El, Mods, ScrollPos, ScrollSpec, Tx};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::{i18n::t, state_def::AppState, types::Section, ui::kit::kit};

#[derive(Default)]
pub(crate) struct Selection {
    pub(super) board: Option<String>,
    pub(super) deletion: super::native_delete::DeleteState,
    pub(super) query_refresh: super::query_refresh::RefreshState,
    pub(super) workflow_widget: super::native_workflow_widget::WorkflowWidget,
    pub(super) rename: super::native_rename::RenameState,
    expanded: Option<Expansion>,
    retained_view_notice: Option<(QueryViewOwner, ChartSaveNotice)>,
    pub(super) history: super::native_query_history::History,
    pub(super) widget_edit: super::native_widget_edit::WidgetEdit,
    pub(super) integer: super::native_integer_tile::IntegerState,
    expand_serial: u64,
    new_board_notice: Option<NewBoardNotice>,
}

impl Selection {
    pub(super) fn admits_workflow_widget(&self) -> bool {
        self.expanded.is_none()
            && !self.integer.drawer.open
            && !self.history.is_open()
            && !self.deletion.has_prompt()
            && !self.rename.is_active()
            && !self.widget_edit.is_open()
    }

    pub(super) fn admits_query_history(&self) -> bool {
        self.admits_workflow_widget() && !self.workflow_widget.presentation_is_open()
    }
}

/// Presentation preference only. Life and revision checks come from the
/// retained Query store; these strings are neither connection nor SQL inputs.
#[derive(Clone, PartialEq, Eq)]
struct QueryViewOwner {
    board: String,
    widget: String,
    workflow: String,
    scope: NativeDashboardQueryRunScope,
}

impl QueryViewOwner {
    fn for_widget(
        state: &AppState,
        board: &str,
        widget: &NativeDashboardWidgetIdentity,
    ) -> Option<Self> {
        Some(Self {
            board: board.into(),
            widget: widget.id.clone(),
            workflow: widget.workflow_id.clone(),
            scope: state.desktop.native_dashboard_query_run_scope(
                board,
                &widget.id,
                &widget.workflow_id,
            )?,
        })
    }

    fn view_state(
        &self,
        state: &AppState,
        revision: &NativeDashboardQueryChartConfigRevision,
    ) -> datazen_ui_api::NativeDashboardQueryViewState {
        state.desktop.native_dashboard_query_view_state(
            &self.board,
            &self.widget,
            &self.workflow,
            &self.scope,
            revision,
        )
    }

    fn current(
        &self,
        state: &AppState,
        revision: &NativeDashboardQueryChartConfigRevision,
    ) -> bool {
        state.desktop.native_dashboard_query_view_is_current(
            &self.board,
            &self.widget,
            &self.workflow,
            &self.scope,
            revision,
        )
    }
}

enum Expansion {
    Legacy(ExpandedChart),
    Retained(RetainedExpansion),
}

#[derive(Clone, PartialEq)]
enum RetainedBody {
    Table(Arc<NativeWorkflowDashboardTable>),
    QueryChart(Arc<NativeDashboardQueryChart>),
}

#[derive(Clone)]
struct RetainedExpansion {
    board: String,
    widget: NativeDashboardWidgetIdentity,
    body: RetainedBody,
    serial: u64,
    opener_ring: bool,
    config: RetainedChartControls,
    query_owner: Option<QueryViewOwner>,
    table_owner: Option<QueryViewOwner>,
}

#[derive(Clone, Default)]
struct RetainedChartControls {
    axis_collapsed: bool,
    select_open: std::collections::HashMap<String, bool>,
    notice: Option<ChartSaveNotice>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ChartSaveNotice {
    Invalid,
    Stale,
    Unverified,
}

impl ChartSaveNotice {
    fn message(self) -> &'static str {
        match self {
            Self::Invalid => "dashboard.nativeChartConfigInvalid",
            Self::Stale => "dashboard.nativeChartConfigStale",
            Self::Unverified => "dashboard.nativeChartConfigUnverified",
        }
    }

    fn locked(self) -> bool {
        matches!(self, Self::Stale | Self::Unverified)
    }
}

const RETAINED_COLLAPSE: &str = "dashboard-exact-retained-collapse";

impl RetainedExpansion {
    fn opener(&self) -> String {
        format!("dashboard-exact-retained-expand-{}", self.widget.id)
    }

    fn matches_tile(&self, board: &str, widget: &NativeDashboardWidgetIdentity) -> bool {
        self.board == board
            && &self.widget == widget
            && match &self.body {
                RetainedBody::Table(_) => {
                    widget.source == NativeDashboardWidgetSource::SavedWorkflowTable
                        && widget.captured_run_id.is_some()
                }
                RetainedBody::QueryChart(_) => {
                    widget.source == NativeDashboardWidgetSource::RetainedQueryChart
                }
            }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct ExpandedChart {
    board: String,
    widget: String,
    workflow: String,
    native_id: u64,
    generation: u32,
    serial: u64,
    opener_ring: bool,
}

const NEW_BOARD: &str = "dashboard-exact-new-panel";
const TAB_STRIP: &str = "dashboard-exact-tabs";
const CHART_COLLAPSE: &str = "dashboard-exact-chart-collapse";

impl ExpandedChart {
    fn matches_widget(&self, board: &str, widget: &NativeDashboardWidgetIdentity) -> bool {
        self.board == board
            && self.widget == widget.id
            && self.workflow == widget.workflow_id
            && widget.source
                == (NativeDashboardWidgetSource::LegacyDefaultChart {
                    native_id: self.native_id,
                })
    }

    fn has_current_bars(&self, state: &AppState) -> bool {
        ready_generation(state, self.native_id) == Some(self.generation)
    }
}

fn ready_generation(state: &AppState, id: u64) -> Option<u32> {
    let cache = state.widget_bars.get(&id)?;
    if cache.loading || cache.error.is_some() || cache.bars.is_none() {
        return None;
    }
    Some(cache.generation)
}

impl AppState {
    pub(crate) fn uses_exact_dashboard_route(&self) -> bool {
        if self.native_dashboard_selection.board.is_some() {
            return true;
        }
        let Ok(board) = self.desktop.native_dashboard_board() else {
            return self.desktop.list_native_dashboard_boards().is_ok();
        };
        let Some(board) = board else { return false };
        // Keep the established singleton route exactly as it was for the
        // old SQL chart/default and empty-board paths. A visible workflow
        // must never reach the old first-SQL-step auto-refresh pipeline.
        match self.desktop.read_native_dashboard(&board.id) {
            Ok(Some(readback)) => readback.widgets.iter().any(|widget| {
                !matches!(
                    widget.source,
                    NativeDashboardWidgetSource::LegacyDefaultChart { .. }
                )
            }),
            Ok(None) => true,
            Err(_) => self.desktop.list_native_dashboard_boards().is_ok(),
        }
    }

    pub(super) fn selected_basic_report_owner_is_current(&self, board: &str) -> bool {
        if !self.uses_exact_dashboard_route() {
            return false;
        }
        let active = self.native_dashboard_selection.board.clone().or_else(|| {
            self.desktop
                .list_native_dashboard_boards()
                .ok()?
                .into_iter()
                .next()
                .map(|entry| entry.id)
        });
        active.as_deref() == Some(board)
            && self
                .desktop
                .resolve_native_dashboard_board(board)
                .is_ok_and(|found| found.is_some_and(|found| found.id == board))
    }

    fn open_selected_basic_report(&mut self, board: &str) {
        if self.dashboard_report_open || !self.native_dashboard_rename_available() {
            return;
        }
        self.widget_error = None;
        match super::native_basic_sql_draft::Draft::prepare_selected(self, board) {
            Ok(draft) => {
                self.dashboard_report_open = true;
                self.basic_dashboard_sql_draft = Some(draft);
            }
            Err(_) => self.widget_error = Some(t("dashboard.reportNeedsConnection").into()),
        }
    }

    pub(super) fn open_selected_sql_report(&mut self, board: &str) {
        if !self.native_dashboard_rename_available()
            || !self.selected_basic_report_owner_is_current(board)
        {
            return;
        }
        self.widget_error = None;
        self.open_stock_sql_drawer(board);
        self.stock_sql_prepare_failed = false;
    }

    pub(crate) fn refresh_visible_dashboard_reports(&mut self, only_on_open: bool) {
        if self.active != Section::Dashboards
            || self.native_dashboard_selection.widget_edit.is_open()
        {
            return;
        }
        let board = self.native_dashboard_selection.board.clone().or_else(|| {
            self.desktop
                .list_native_dashboard_boards()
                .ok()?
                .into_iter()
                .next()
                .map(|board| board.id)
        });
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
                    if !only_on_open || !self.widget_bars.contains_key(&native_id) =>
                {
                    self.refresh_saved_dashboard_sql(native_id);
                }
                _ => {}
            }
        }
    }

    pub(crate) fn select_exact_dashboard(&mut self, id: &str) {
        self.retire_dashboard_sql_drawer();
        if !self.native_dashboard_selection.rename.owns(id) {
            self.retire_native_dashboard_rename();
        }
        self.retire_native_dashboard_delete();
        self.retire_exact_dashboard_chart();
        self.native_dashboard_selection.new_board_notice = None;
        self.native_legacy_report_runs.retire();
        self.native_dashboard_selection.board = Some(id.to_owned());
        self.select(Section::Dashboards);
    }

    fn activate_elected_dashboard_tab(&mut self, id: &str) {
        if self.active != Section::Dashboards {
            return;
        }
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else {
            return;
        };
        let mut matching = boards.iter().filter(|board| board.id == id);
        if matching.next().is_some() && matching.next().is_none() {
            self.select_exact_dashboard(id);
        }
    }

    pub(super) fn native_dashboard_rename_available(&self) -> bool {
        let selection = &self.native_dashboard_selection;
        self.active == Section::Dashboards
            && !self.dashboard_report_open
            && !selection.widget_edit.is_open()
            && !selection.deletion.has_prompt()
            && !selection.query_refresh.has_pending()
            && selection.expanded.is_none()
            && !self.widget_bars.values().any(|bars| bars.loading)
            && !self.connection_dialog_open
            && self.connection_rename.is_none()
            && !self.import_dialog_open
            && !self.install_wapp_open
            && self.wapp_remove_request.is_none()
            && self.workflow_confirm_request.is_none()
            && !self.global_query_history_active()
            && !super::native_attach::active(self)
    }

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
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else {
            return false;
        };
        let current = self
            .native_dashboard_selection
            .board
            .as_deref()
            .or_else(|| boards.first().map(|board| board.id.as_str()));
        if current != Some(request.board.as_str()) || !boards.iter().any(|b| b.id == request.board)
        {
            return false;
        }
        let Ok(Some(readback)) = self.desktop.read_native_dashboard(&request.board) else {
            return false;
        };
        readback.board.id == request.board
            && readback
                .widgets
                .iter()
                .any(|widget| request.matches_widget(&readback.board.id, widget))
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

    fn expand_exact_dashboard_chart(&mut self, mut request: ExpandedChart, tx: &mut Tx) {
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

    fn collapse_exact_dashboard_chart(&mut self, serial: u64, tx: &mut Tx) {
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
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else {
            return;
        };
        let active = state
            .board
            .as_deref()
            .or_else(|| boards.first().map(|b| b.id.as_str()));
        if active != Some(owner.board.as_str()) || !owner.current(self, revision) {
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

    fn retained_expansion_is_current(&self, retained: &RetainedExpansion) -> bool {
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
        let Ok(boards) = self.desktop.list_native_dashboard_boards() else {
            return View::Unknown;
        };
        let current = self
            .native_dashboard_selection
            .board
            .as_deref()
            .or_else(|| boards.first().map(|board| board.id.as_str()));
        if current != Some(retained.board.as_str())
            || boards
                .iter()
                .filter(|board| board.id == retained.board)
                .count()
                != 1
        {
            return View::Unknown;
        }
        let Ok(Some(report)) = self.desktop.read_native_dashboard(&retained.board) else {
            return View::Unknown;
        };
        if report.board.id != retained.board
            || report
                .widgets
                .iter()
                .filter(|widget| retained.matches_tile(&report.board.id, widget))
                .count()
                != 1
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

    fn expand_retained_dashboard_widget(&mut self, mut retained: RetainedExpansion, tx: &mut Tx) {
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

    fn retained_chart_controls_mut(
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

    fn commit_retained_chart_config(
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
        let Some(next_config) = super::query_result_chart::config_update(&chart.config, &next)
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

    fn collapse_retained_dashboard_widget(&mut self, serial: u64, tx: &mut Tx) {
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

    fn refresh_exact_legacy_chart(&mut self, board: &str, widget_id: &str, chart_id: u64) {
        if self.active != Section::Dashboards
            || self.native_dashboard_selection.widget_edit.is_open()
        {
            return;
        }
        let current = self.native_dashboard_selection.board.clone().or_else(|| {
            self.desktop
                .list_native_dashboard_boards()
                .ok()?
                .into_iter()
                .next()
                .map(|entry| entry.id)
        });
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

pub(super) const BASIC_REPORT_ADD: &str = "dashboard-exact-basic-add";

pub(super) fn basic_report_add_available(state: &AppState, board: &str) -> bool {
    state
        .desktop
        .supports_selected_native_basic_dashboard_sql_draft(board)
        && !state.desktop.supports_native_dashboard_report_create()
        && !state.desktop.supports_native_dashboard_captured_query_add()
        && !state.desktop.supports_native_dashboard_pending_query()
}

pub(in crate::views) fn page(
    state: &AppState,
    theme: tok::Theme,
    dark: bool,
    body_overlays: &mut Vec<El>,
) -> El {
    let k = kit(dark);
    let mut page = col()
        .key("dashboards-page")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(k.c.page);
    let boards = match state.desktop.list_native_dashboard_boards() {
        Ok(boards) => boards,
        Err(_) => {
            return page.child(notice(
                k,
                "dashboard-exact-list-error",
                "dashboard.nativeCatalogError",
                true,
            ))
        }
    };
    let selected_id = state
        .native_dashboard_selection
        .board
        .as_deref()
        .or_else(|| boards.first().map(|board| board.id.as_str()));
    let scroll = std::rc::Rc::new(std::cell::Cell::new(ScrollPos::default()));
    let watch = scroll.clone();
    let mut tabs = row()
        .key(TAB_STRIP)
        .grow(1.0)
        .min_w(0.0)
        .shrink()
        .scroll_x()
        .on_scroll_offset(move |position| watch.set(position))
        .on_wheel(move |_: &mut AppState, wheel, tx| {
            // The board tabs are the only target of the React-style vertical
            // wheel redirect. Leave native horizontal gestures and Shift+wheel
            // to Rune's normal scroll path.
            if wheel.mods != Mods::default()
                || !wheel.dy.is_finite()
                || wheel.dy == 0.0
                || wheel.dy.abs() <= wheel.dx.abs()
            {
                return false;
            }
            let position = scroll.get();
            let delta = if position.direction.is_rtl() {
                wheel.dy
            } else {
                -wheel.dy
            };
            let next = (position.offset[0] + delta).clamp(0.0, position.max[0]);
            if next == position.offset[0] {
                return false;
            }
            tx.live_only();
            tx.scroll_to_x(TAB_STRIP, next);
            true
        })
        .shrink();
    for board in &boards {
        let id = board.id.clone();
        let selected = selected_id == Some(id.as_str());
        let key = format!("dashboard-exact-board-{id}");
        let activate = {
            let id = id.clone();
            move |state: &mut AppState| state.activate_elected_dashboard_tab(&id)
        };
        let mut button = row()
            .key(key.clone())
            .role("button")
            .label(board.name.clone())
            .h(32.0)
            .max_w(160.0)
            .shrink()
            .px(12.0)
            .center_y()
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base)
            .focusable(true)
            .focus_ring(2.0, 2.0, k.c.border_focus)
            .on_press(activate)
            .child(
                text(board.name.clone())
                    .font(k.ty.text_xsmall_medium)
                    .color(k.c.text_base)
                    .truncate(),
            );
        if selected {
            button = button.fill(k.c.page).child(
                row()
                    .h(2.0)
                    .fill(k.c.bg_accent)
                    .pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .a11y_hidden(),
            );
        }
        tabs = tabs.child(crate::ui::dialog::focused_enter(
            button,
            key,
            move |state: &mut AppState, _| state.activate_elected_dashboard_tab(&id),
        ));
    }
    let new_action = new_board_action(state, k, &boards);
    page = page
        .child(
            row()
                .key("dashboard-exact-tab-row")
                .w_full()
                .h(33.0)
                .shrink()
                .center_y()
                .fill(k.c.layer_02)
                .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
                .child(tabs)
                .children(new_action),
        )
        .children(super::native_delete::notice(state, k))
        .children(
            state
                .native_dashboard_selection
                .new_board_notice
                .map(|feedback| {
                    notice(
                        k,
                        "dashboard-exact-new-panel-feedback",
                        feedback.message(),
                        true,
                    )
                    .w_full()
                    .shrink()
                    .px(12.0)
                    .py(6.0)
                }),
        );
    let Some(id) = selected_id else {
        return page.child(notice(
            k,
            "dashboard-exact-no-boards",
            "dashboard.emptyBoards",
            false,
        ));
    };
    let readback = match state.desktop.read_native_dashboard(id) {
        Ok(Some(readback)) if readback.board.id == id => readback,
        Ok(_) => {
            return page.child(notice(
                k,
                "dashboard-exact-board-missing",
                "dashboard.nativeBoardMissing",
                true,
            ))
        }
        Err(_) => {
            return page.child(notice(
                k,
                "dashboard-exact-board-error",
                "dashboard.nativeCatalogError",
                true,
            ))
        }
    };
    page = page
        .child(
            super::super::dashboards_workflows::report_toolbar(
                state,
                &readback.board,
                readback.widgets.len(),
                k,
                dark,
            )
            .children(super::native_delete::action(
                state,
                k,
                &readback.board,
                None,
            )),
        )
        .children(super::native_rename::notice(state, &readback.board, k))
        .children(super::native_widget_edit::notice(
            state,
            &readback.board.id,
            k,
        ));
    let mut retained_ready = None;
    let mut expanded_has_terminal = false;
    let mut report = col()
        .key("dashboard-exact-selected")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(12.0)
        .padding(16.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if readback.widgets.is_empty() {
        report = report.child(notice(
            k,
            "dashboard-exact-empty",
            "dashboard.nativeNoWidget",
            false,
        ));
    }
    let board = &readback.board.id;
    let basic_add = basic_report_add_available(state, board);
    let stock_add = state.desktop.supports_native_dashboard_sql_add() && !basic_add;
    let add_report =
        super::native_widget_edit::add_report(state, board, k, stock_add).or_else(|| {
            basic_add.then(|| {
                let selected = board.clone();
                let activate =
                    move |s: &mut AppState, _tx: &mut Tx| s.open_selected_basic_report(&selected);
                let button = Button::new(t("dashboard.newWidget"))
                    .variant(ButtonVariant::Ghost)
                    .on_press_tx(activate.clone())
                    .disabled(state.dashboard_report_open)
                    .build(k)
                    .key(BASIC_REPORT_ADD);
                col()
                    .w_full()
                    .min_h(180.0)
                    .center()
                    .border(1.0, k.c.border_base)
                    .child(crate::ui::dialog::focused_enter(
                        button,
                        BASIC_REPORT_ADD.into(),
                        activate,
                    ))
            })
        });
    if (basic_add || stock_add) && !state.dashboard_report_open {
        if let Some(error) = &state.widget_error {
            page = page.child(text(error.clone()).role("alert").wrap().px(12.0).py(6.0));
        }
    }
    if !readback.widgets.is_empty() || add_report.is_some() {
        // Read the committed content width, not the window or sidebar.
        // Narrow layouts stack tiles; wider layouts use the persisted
        // 12-column spans that React's Dashboard grid also reads.
        const GRID: &str = "dashboard-exact-grid";
        const GAP: f32 = 12.0;
        let measured_width = rune::memo::layout_with(GRID, |rect| rect[2]);
        let (responsive_columns, _) =
            crate::views::dashboards_workflows::dashboard_column_geometry(measured_width);
        let grid_width = measured_width
            .filter(|width| width.is_finite() && *width > 0.0)
            .unwrap_or(420.0);
        let columns = if responsive_columns <= 1 {
            1
        } else {
            super::native_widget_layout::GRID_COLUMNS as usize
        };
        let mut grid = col().key(GRID).w_full().min_w(0.0).gap(GAP);
        for indices in super::native_widget_layout::grid_rows(&readback.widgets, columns) {
            let mut grid_row = row().w_full().min_w(0.0).gap(GAP);
            for index in indices {
                let widget = &readback.widgets[index];
                let width =
                    super::native_widget_layout::width_points(grid_width, widget, columns, GAP);
                let (mut widget_tile, retained, terminal) =
                    tile(state, &readback.board, widget, theme, dark, k);
                widget_tile = widget_tile
                    .min_h((widget.layout.h.clamp(2, 12) as f32) * 80.0)
                    .child(super::native_widget_layout::controls(
                        &readback.board.id,
                        &readback.widgets,
                        widget,
                        index,
                        k,
                    ));
                if matches!(
                    &state.native_dashboard_selection.expanded,
                    Some(Expansion::Retained(open)) if open.matches_tile(&readback.board.id, widget)
                ) {
                    retained_ready = retained;
                    expanded_has_terminal = terminal;
                }
                grid_row = grid_row.child(widget_tile.w(width).min_w(0.0));
            }
            grid = grid.child(grid_row);
        }
        if let Some(add) = add_report {
            grid = grid.child(add);
        }
        report = report.child(grid);
    }
    let page = page.child(report);
    let expanded = state
        .native_dashboard_selection
        .expanded
        .as_ref()
        .and_then(|expansion| {
            match expansion {
                Expansion::Legacy(chart) => {
                    if !chart.has_current_bars(state) {
                        return None;
                    }
                    let widget = readback
                        .widgets
                        .iter()
                        .find(|widget| chart.matches_widget(id, widget))?;
                    Some(expanded_chart(state, chart, &widget.title, theme, k))
                }
                Expansion::Retained(open) => {
                    let widget = readback
                        .widgets
                        .iter()
                        .find(|widget| open.matches_tile(id, widget))?;
                    // Use only normal tile readback, never issue a separate capture
                    // request from the expansion callback, view, or poll. The chart
                    // API has no native capture revision to detect identical replacement.
                    if expanded_has_terminal {
                        return None;
                    }
                    Some(expanded_retained(
                        open,
                        &widget.title,
                        retained_ready.as_ref() == Some(&open.body),
                        dark,
                        k,
                    ))
                }
            }
        });
    let history =
        super::native_query_history::overlay(state, &readback.board.id, &readback.widgets, dark, k);
    let edit =
        super::native_widget_edit::overlay(state, &readback.board.id, dark, k, body_overlays);
    // The same selected readback authorizes Expand; just place the resulting
    // modal in the Dashboard body layer. Drawers still belong to this page.
    body_overlays.extend(expanded);
    super::native_basic_sql_draft::overlay(state, id, dark, body_overlays);
    super::native_stock_create::overlay(state, dark, body_overlays);
    super::native_integer_tile::overlay(state, id, &readback.widgets, dark, body_overlays);
    let workflow_history = super::native_workflow_widget::overlay(
        state,
        &readback.board.id,
        &readback.widgets,
        dark,
        k,
        body_overlays,
    );
    page.children(history)
        .children(edit)
        .children(workflow_history)
}

fn expanded_chart(
    state: &AppState,
    chart: &ExpandedChart,
    title: &str,
    theme: tok::Theme,
    k: &Kit,
) -> El {
    let serial = chart.serial;
    let label = t("dashboard.collapse");
    let body = if state
        .widget_bars
        .get(&chart.native_id)
        .and_then(|cache| cache.bars.as_ref())
        .is_some_and(Vec::is_empty)
    {
        text(t("dashboard.emptyResult"))
            .font(k.ty.body)
            .color(k.c.text_muted)
    } else {
        super::super::dashboards_workflows::bar_chart_sized(state, chart.native_id, theme, 400.0)
    };
    col()
        .key(format!("dashboard-exact-chart-expanded-{serial}"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(k.c.page)
        .role("dialog")
        .label(title.to_owned())
        .modal_tx(false, move |s: &mut AppState, tx| {
            s.collapse_exact_dashboard_chart(serial, tx)
        })
        .child(
            row()
                .w_full()
                .shrink()
                .gap(8.0)
                .px(16.0)
                .py(8.0)
                .center_y()
                .justify_between()
                .border(1.0, k.c.border_base)
                .child(
                    text(title.to_owned())
                        .font(k.ty.body)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    Button::new(label)
                        .variant(ButtonVariant::Ghost)
                        .on_press_tx(move |s: &mut AppState, tx| {
                            s.collapse_exact_dashboard_chart(serial, tx)
                        })
                        .build(k)
                        .key(CHART_COLLAPSE),
                ),
        )
        .child(
            col()
                .key("dashboard-exact-chart-expanded-content")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .padding(16.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(body),
        )
}

fn expanded_retained(
    open: &RetainedExpansion,
    title: &str,
    current: bool,
    dark: bool,
    k: &Kit,
) -> El {
    let serial = open.serial;
    let collapse = move |state: &mut AppState, tx: &mut Tx| {
        state.collapse_retained_dashboard_widget(serial, tx)
    };
    let button = Button::new(t("dashboard.collapse"))
        .variant(ButtonVariant::Ghost)
        .on_press_tx(collapse)
        .build(k)
        .key(RETAINED_COLLAPSE);
    let rendered = match (&open.body, current) {
        (RetainedBody::Table(data), true) => captured_table(data, k),
        (RetainedBody::QueryChart(chart), true) if open.table_owner.is_some() => {
            query_view_table(&chart.table, true, k)
        }
        (RetainedBody::QueryChart(chart), true) => expanded_query_chart(open, chart, dark, k),
        (_, false) => notice(
            k,
            "dashboard-exact-retained-unavailable",
            match &open.body {
                RetainedBody::Table(_) => "dashboard.nativeWorkflowCaptureError",
                RetainedBody::QueryChart(_) => "dashboard.nativeAttachStaleQuery",
            },
            true,
        ),
    };
    let content = col()
        .key("dashboard-exact-retained-expanded-content")
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0);
    // The captured Query Chart/Table already own their interior spacing.
    // Keep the old margins for standalone Workflow tables and error notices.
    let content = if current && matches!(&open.body, RetainedBody::QueryChart(_)) {
        content
    } else {
        content.padding(16.0)
    };
    col()
        .key(format!("dashboard-exact-retained-expanded-{serial}"))
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(k.c.page)
        .role("dialog")
        .label(title.to_owned())
        .modal_tx(false, collapse)
        .child(
            row()
                .w_full()
                .shrink()
                .gap(8.0)
                .px(16.0)
                .py(8.0)
                .center_y()
                .justify_between()
                .border(1.0, k.c.border_base)
                .child(
                    text(title.to_owned())
                        .font(k.ty.body)
                        .color(k.c.text_base)
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(crate::ui::dialog::focused_enter(
                    button,
                    RETAINED_COLLAPSE.into(),
                    collapse,
                )),
        )
        .child(content.child(rendered))
}

fn expanded_query_chart(
    open: &RetainedExpansion,
    chart: &NativeDashboardQueryChart,
    dark: bool,
    k: &Kit,
) -> El {
    use super::query_result_chart::{fields, mount_retained, render_vm};
    use crate::components::chart::axis_configurator::AxisConfigurator;

    let locked = open.config.notice.is_some_and(ChartSaveNotice::locked);
    let model = render_vm(&chart.config);
    let canvas = col()
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(mount_retained(chart, dark, None));
    let layout = row()
        .key("dashboard-exact-chart-config-layout")
        .w_full()
        .grow(1.0)
        .min_h(0.0);
    let Some(revision) = chart.config_revision.as_ref() else {
        return layout.child(canvas);
    };
    let fields = fields(chart);
    if fields.is_empty() || chart.table.rows.is_empty() {
        return layout.child(canvas);
    }
    let serial = open.serial;
    let mut layer = Vec::new();
    let axis = (!locked).then(|| {
        let for_change = revision.clone();
        let for_select = revision.clone();
        let for_collapse = revision.clone();
        AxisConfigurator::<AppState>::new(&fields, &model, None)
            .collapsed(open.config.axis_collapsed)
            .on_collapsed_tx(move |state, value, tx| {
                // A queued key/pointer event may arrive after the board or
                // data source changed. Never move focus on a stale overlay.
                let Some(Expansion::Retained(open)) = &state.native_dashboard_selection.expanded
                else {
                    return;
                };
                if open.serial != serial || !state.retained_expansion_is_current(open) {
                    return;
                }
                if let Some(controls) = state.retained_chart_controls_mut(serial, &for_collapse) {
                    controls.axis_collapsed = value;
                    controls.select_open.clear();
                    tx.focus(
                        if value {
                            "chart-axis-config-toggle"
                        } else {
                            "chart-axis-config-collapse"
                        },
                        tx.by_keys(),
                    );
                }
            })
            .on_change(move |state, config| {
                // AxisConfigurator only emits after an option is chosen or
                // a series/palette control is activated, never on mount/open.
                state.commit_retained_chart_config(serial, &for_change, config);
            })
            .on_select_open(
                open.config.select_open.clone(),
                move |state, key, is_open| {
                    if let Some(controls) = state.retained_chart_controls_mut(serial, &for_select) {
                        controls.select_open.insert(key.to_owned(), is_open);
                    }
                },
            )
            .build(dark, &mut layer)
    });
    let feedback = open.config.notice.map(|status| {
        notice(
            k,
            "dashboard-exact-chart-config-notice",
            status.message(),
            true,
        )
    });
    let sidebar_width = if open.config.axis_collapsed && !locked {
        24.0
    } else {
        208.0
    };
    let panel = col()
        .key("dashboard-exact-chart-config")
        .w(sidebar_width)
        .shrink()
        .min_h(0.0)
        .gap(4.0)
        .children(feedback)
        .child(col().w_full().grow(1.0).min_h(0.0).children(axis));
    layout.child(panel).child(canvas).children(layer)
}

fn tile(
    state: &AppState,
    selected: &NativeDashboardBoard,
    widget: &NativeDashboardWidgetIdentity,
    theme: tok::Theme,
    dark: bool,
    k: &Kit,
) -> (El, Option<RetainedBody>, bool) {
    let board = selected.id.as_str();
    let mut tile = col()
        .key(format!("dashboard-exact-widget-{}", widget.id))
        .w_full()
        .gap(6.0)
        .padding(8.0)
        .radius(k.radius.md)
        .fill(k.c.bg_base)
        .border(1.0, k.c.border_base);
    let pending_title_min = if widget.source == NativeDashboardWidgetSource::PendingQueryReport {
        56.0
    } else {
        0.0
    };
    let retained_card = widget.source == NativeDashboardWidgetSource::RetainedQueryChart;
    let mut header = row()
        .key(format!("dashboard-exact-widget-header-{}", widget.id))
        .w_full()
        .center_y()
        .gap(4.0)
        .min_h(24.0)
        .child(
            text(widget.title.clone())
                .key(format!("dashboard-exact-widget-title-{}", widget.id))
                .font(k.ty.text_xsmall_medium)
                .color(k.c.text_base)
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
    let table = (widget.source == NativeDashboardWidgetSource::SavedWorkflowTable)
        .then(|| {
            widget.captured_run_id.as_deref().map(|run_id| {
                state.desktop.read_native_dashboard_capture(
                    board,
                    &widget.id,
                    &widget.workflow_id,
                    run_id,
                )
            })
        })
        .flatten();
    let chart = (widget.source == NativeDashboardWidgetSource::RetainedQueryChart).then(|| {
        state
            .desktop
            .read_native_dashboard_query_chart(board, &widget.id, &widget.workflow_id)
    });
    let (table_error, chart_error, retained) = match (table, chart) {
        (Some(Ok(table)), _) => (None, None, Some(RetainedBody::Table(Arc::new(table)))),
        (_, Some(Ok(chart))) => (None, None, Some(RetainedBody::QueryChart(chart))),
        (table, chart) => (
            table.and_then(Result::err),
            chart.and_then(Result::err),
            None,
        ),
    };
    let query = match &retained {
        Some(RetainedBody::QueryChart(chart)) => Some(chart),
        _ => None,
    };
    let query_view = query.and_then(|chart| {
        Some((
            QueryViewOwner::for_widget(state, board, widget)?,
            chart.config_revision.as_ref()?,
        ))
    });
    let table_selected =
        query.is_some_and(|chart| chart.preferred_display == ProjectionDisplay::Table);
    let view_notice = state
        .native_dashboard_selection
        .retained_view_notice
        .as_ref()
        .and_then(|(saved, notice)| {
            query_view
                .as_ref()
                .filter(|(owner, _)| owner == saved)
                .map(|_| *notice)
        });
    use datazen_ui_api::NativeDashboardQueryViewState as View;
    // Replace the former per-card validity read. The same verified snapshot
    // supplies the latest terminal; no history index scan or SQL on render.
    let presentation = query_view
        .as_ref()
        .map_or(View::Unknown, |(owner, revision)| {
            owner.view_state(state, revision)
        });
    let query_view_valid = matches!(presentation, View::Ready | View::Alert);
    if presentation == View::Alert {
        header = header.child(super::super::dashboards_workflows::report_alert_badge(
            k.c.text_base,
        ));
    }
    let visible_capture = query.is_none() || query_view_valid;
    let selected_table = table_selected && query_view_valid;
    header = header.children(
        query_view
            .as_ref()
            .filter(|_| query_view_valid)
            .map(|(owner, revision)| query_view_switch(owner, revision, selected_table, k)),
    );
    if retained_card {
        header = header
            .child(super::query_refresh::button(state, board, widget, dark, k))
            .child(super::native_query_history::button(board, widget, k));
    }
    let workflow_target = datazen_ui_api::native_dashboard_workflow_widget::Target {
        board: board.to_owned(),
        widget: widget.id.clone(),
        workflow: widget.workflow_id.clone(),
    };
    let has_active_projection = widget.source == NativeDashboardWidgetSource::SavedWorkflowTable
        && super::native_workflow_widget::has_current_output(state, &workflow_target);
    if let Some(body) = &retained {
        if visible_capture
            && !has_active_projection
            && (!table_selected || selected_table)
            && !state.native_dashboard_selection.query_refresh.has_pending()
        {
            let request = RetainedExpansion {
                board: board.to_owned(),
                widget: widget.clone(),
                body: body.clone(),
                serial: state.native_dashboard_selection.expand_serial,
                opener_ring: false,
                config: RetainedChartControls::default(),
                query_owner: query_view.as_ref().map(|(owner, _)| owner.clone()),
                table_owner: query_view
                    .as_ref()
                    .filter(|_| selected_table)
                    .map(|(owner, _)| owner.clone()),
            };
            let key = request.opener();
            let invoke = move |state: &mut AppState, tx: &mut Tx| {
                state.expand_retained_dashboard_widget(request.clone(), tx);
            };
            let button = super::chart_widget_tile::header_icon(
                k,
                &key,
                t("dashboard.expand"),
                &crate::icons::ICON_MAXIMIZE_2,
            )
            .on_press_tx(invoke.clone());
            header = header.child(crate::ui::dialog::focused_enter(button, key, invoke));
        }
    }
    use datazen_ui_api::native_dashboard_widget_edit::Source;
    let title_source = match retained.as_ref() {
        Some(RetainedBody::QueryChart(chart)) => chart
            .config_revision
            .clone()
            .map(|expected| Source::QueryChart { expected }),
        Some(RetainedBody::Table(_)) => widget
            .captured_run_id
            .clone()
            .map(|run_id| Source::WorkflowTable { run_id }),
        None if widget.source == NativeDashboardWidgetSource::SavedWorkflowTable
            && widget.captured_run_id.is_none() =>
        {
            state
                .desktop
                .native_dashboard_workflow_widget_scope(&workflow_target)
                .map(|ticket| Source::Projection { ticket })
        }
        None if matches!(
            widget.source,
            NativeDashboardWidgetSource::LegacyDefaultChart { .. }
        ) && !state.desktop.supports_native_legacy_dashboard_report()
            && state.desktop.supports_native_dashboard_sql_add() =>
        {
            Some(Source::SavedSqlReport)
        }
        None => None,
    };
    header = header.children(
        title_source
            .and_then(|source| super::native_widget_edit::button(state, board, widget, source, k)),
    );
    if let Some(status) = view_notice {
        tile = tile.child(notice(
            k,
            "dashboard-retained-display-notice",
            status.message(),
            true,
        ));
    }
    let mut pending_body = None;
    if widget.source == NativeDashboardWidgetSource::PendingQueryReport {
        // Other source layouts are unaffected. The pending report title
        // shares one wrapping header with the exact qualified controls.
        header = header.flex_wrap();
        if let Some((actions, body)) =
            super::native_workflow_widget::pending_chrome(state, &workflow_target, dark, k)
        {
            header = header.children(actions);
            pending_body = Some(body);
        }
        if state.desktop.supports_native_dashboard_pending_query() {
            header = header.child(super::native_widget_edit::pending_button(
                board,
                Some(&widget.id),
                k,
            ));
        }
    }
    tile = tile.child(header.children(super::native_delete::action(
        state,
        k,
        selected,
        Some(widget),
    )));
    match widget.source {
        NativeDashboardWidgetSource::SavedWorkflowTable => {
            let in_scope =
                super::native_workflow_widget::visible(state, &workflow_target, false, dark, k);
            tile = tile.children(in_scope);
            if has_active_projection {
                // The verified current run is the active content, rather
                // than a second result appended to an old creation capture.
            } else if let Some(RetainedBody::Table(data)) = &retained {
                tile = tile.child(captured_table(data, k));
            } else {
                let (key, message, error) = match table_error {
                    _ if widget.captured_run_id.is_none() => (
                        "dashboard-exact-output-not-run",
                        "dashboard.nativeWorkflowNotRun",
                        false,
                    ),
                    Some(NativeDashboardCaptureError::NoLongerRetained) => (
                        "dashboard-exact-output-no-longer-retained",
                        "dashboard.nativeWorkflowCaptureRemoved",
                        false,
                    ),
                    Some(NativeDashboardCaptureError::NotTabular) => (
                        "dashboard-exact-output-error",
                        "dashboard.nativeWorkflowOutputError",
                        true,
                    ),
                    _ => (
                        "dashboard-exact-capture-read-error",
                        "dashboard.nativeWorkflowCaptureError",
                        true,
                    ),
                };
                tile = tile.child(notice(k, key, message, error));
            }
        }
        NativeDashboardWidgetSource::RetainedQueryChart => {
            let chart = if matches!(presentation, View::SqlError | View::Timeout) {
                let (key, msg) = if presentation == View::SqlError {
                    ("dashboard-query-latest-sql-error", "dashboard.runError")
                } else {
                    ("dashboard-query-latest-timeout", "dashboard.runTimeout")
                };
                notice(k, &format!("{key}-{}", widget.id), msg, true)
            } else if query.is_some() && !query_view_valid {
                notice(
                    k,
                    "dashboard-exact-query-table-stale",
                    "dashboard.nativeAttachStaleQuery",
                    true,
                )
            } else if selected_table {
                query_view_table(
                    &query
                        .expect("an exact presentation has its retained result")
                        .table,
                    false,
                    k,
                )
            } else if let Some(RetainedBody::QueryChart(chart)) = &retained {
                super::query_result_chart::mount_inline(chart, dark)
            } else {
                let (key, message, error) = match chart_error {
                    Some(NativeDashboardCaptureError::NoLongerRetained) => (
                        "dashboard-exact-query-result-expired",
                        "dashboard.nativeQueryCaptureRemoved",
                        false,
                    ),
                    Some(NativeDashboardCaptureError::PermissionDenied) => (
                        "dashboard-exact-query-result-denied",
                        "dashboard.nativeQueryRefreshDenied",
                        true,
                    ),
                    _ => (
                        "dashboard-exact-query-result-error",
                        "dashboard.nativeAttachStaleQuery",
                        true,
                    ),
                };
                notice(k, key, message, error)
            };
            // The operation result can fail to authenticate/read/connect after
            // an earlier persisted SQL terminal. It has no run ID, so cannot
            // safely be deduplicated against that terminal.
            tile = tile.children(super::query_refresh::failure(state, &widget.id, k));
            tile = tile.child(chart);
        }
        NativeDashboardWidgetSource::LegacyDefaultChart { native_id } => {
            if state.desktop.supports_native_legacy_dashboard_report() {
                let (action, body) =
                    super::native_legacy_report::view(state, board, widget, native_id, k);
                return (tile.child(action).child(body), retained, false);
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
                    Button::new(t("dashboard.refreshWidget"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |state: &mut AppState| {
                            state.refresh_exact_legacy_chart(&refresh_board, &widget_id, native_id)
                        })
                        .build(k)
                        .key(format!("dashboard-exact-chart-refresh-{native_id}")),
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
                    Button::new(t("dashboard.expand"))
                        .variant(ButtonVariant::Ghost)
                        .on_press_tx(move |s: &mut AppState, tx| {
                            s.expand_exact_dashboard_chart(request.clone(), tx)
                        })
                        .build(k)
                        .key(format!("dashboard-exact-chart-expand-{native_id}")),
                );
            }
            if state
                .desktop
                .native_dashboard_query_run_scope(board, &widget.id, &widget.workflow_id)
                .is_some()
            {
                actions = actions.child(super::native_query_history::button(board, widget, k));
            }
            let chart = super::super::dashboards_workflows::scheduled_report_chart(
                state, board, widget, native_id, theme, k,
            )
            .unwrap_or_else(|| {
                super::super::dashboards_workflows::bar_chart(state, native_id, theme)
            });
            tile = tile.child(actions).child(chart);
        }
        NativeDashboardWidgetSource::PendingQueryReport => {
            // Keep this report's grid slot when its connection no longer
            // qualifies. The live body and its controls stay absent until
            // the original read-only source returns.
            if let Some(body) = pending_body {
                tile = tile.child(body);
            } else {
                tile = tile.child(
                    col()
                        .key("dashboard-pending-query-source-status")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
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
        NativeDashboardWidgetSource::IdleSqlTable | NativeDashboardWidgetSource::IdleSqlChart => {
            // The stock Save path supplies only a recipe, never a run or
            // artifact lease. Do not offer execution or an empty result grid.
            tile = tile.child(super::native_integer_tile::body(
                state, board, widget, dark, k,
            ));
        }
        NativeDashboardWidgetSource::MissingWorkflow => {
            tile = tile.child(notice(
                k,
                "dashboard-exact-workflow-missing",
                "dashboard.nativeWorkflowMissing",
                true,
            ));
        }
        NativeDashboardWidgetSource::UnsupportedWidget => {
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
        if visible_capture { retained } else { None },
        matches!(presentation, View::SqlError | View::Timeout),
    )
}

fn notice(k: &Kit, key: &str, message: &str, error: bool) -> El {
    text(t(message))
        .key(key)
        .role("status")
        .font(k.ty.body)
        .wrap()
        .color(if error { k.c.danger.fg } else { k.c.text_muted })
}

fn query_view_key(widget: &str, table: bool) -> String {
    format!(
        "dashboard-query-view-{}-{widget}",
        if table { "table" } else { "chart" }
    )
}

fn query_view_switch(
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
        .radius(k.radius.sm)
        .border(1.0, k.c.border_base)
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
            let button = super::chart_widget_tile::view_segment(k, &key, label, selected == table)
                .on_press_tx(activate.clone());
            crate::ui::dialog::focused_enter(button, key, activate)
        }))
}

fn query_view_table(data: &NativeWorkflowDashboardTable, expanded: bool, k: &Kit) -> El {
    // Same authorized table, and same grid builder as retained History.
    // Bound the inline result; expanded presentation may still scroll it.
    let area = col()
        .key("dashboard-query-retained-table")
        .w_full()
        .min_w(0.0);
    let area = if expanded {
        area.grow(1.0).min_h(0.0)
    } else {
        area.h(248.0)
    };
    captured_grid(
        data,
        k,
        area,
        "dashboard.emptyResult",
        true,
        expanded.then_some("dashboard-retained-fullscreen-grid-viewport"),
    )
}

fn captured_table(data: &NativeWorkflowDashboardTable, k: &Kit) -> El {
    let content = col()
        .key("dashboard-exact-workflow-table")
        .w_full()
        .gap(4.0)
        .child(notice(
            k,
            "dashboard-exact-output-captured",
            "dashboard.nativeWorkflowCaptured",
            false,
        ));
    captured_grid(
        data,
        k,
        content,
        "dashboard.nativeWorkflowNoRows",
        false,
        None,
    )
}

pub(super) fn query_history_table(data: &NativeWorkflowDashboardTable, k: &Kit) -> El {
    captured_grid(
        data,
        k,
        col()
            .key("dashboard-query-history-table")
            .w_full()
            .min_w(0.0),
        "dashboard.emptyResult",
        true,
        Some("dashboard-history-grid-viewport"),
    )
}

fn captured_grid(
    data: &NativeWorkflowDashboardTable,
    k: &Kit,
    content: El,
    empty: &str,
    numbered: bool,
    pane: Option<&'static str>,
) -> El {
    let columns = data
        .columns
        .iter()
        .map(|c| (c.name.as_str(), c.data_type.as_str()));
    captured_cells(
        columns,
        &data.rows,
        data.truncated,
        k,
        content,
        empty,
        numbered,
        pane,
    )
}

// Use the same captured grid as other reports. Scalar snapshots contain no
// declared types, so leave that header line empty rather than guessing one.
pub(super) fn integer_table(data: &super::native_integer_tile::DisplayTable, k: &Kit) -> El {
    let kind = if data.integer_only { "INTEGER" } else { "" };
    let columns = data.columns.iter().map(|name| (name.as_str(), kind));
    captured_cells(
        columns,
        &data.rows,
        false,
        k,
        col()
            .key("dashboard-integer-table")
            .w_full()
            .min_w(0.0)
            .gap(4.0),
        "dashboard.nativeWorkflowNoRows",
        false,
        None,
    )
}

fn captured_cells<'a>(
    columns: impl ExactSizeIterator<Item = (&'a str, &'a str)>,
    rows: &[Vec<serde_json::Value>],
    truncated: bool,
    k: &Kit,
    mut content: El,
    empty: &str,
    numbered: bool,
    pane: Option<&'static str>,
) -> El {
    let populated = !rows.is_empty();
    if populated {
        content = content.grow(1.0).min_h(0.0);
    }
    let width = (columns.len() as f32 * 128.0 - 8.0).max(0.0) + if numbered { 48.0 } else { 0.0 };
    // Fullscreen and archived history share this presentation; ordinary tables,
    // scalar tiles and inline results keep their original measured width.
    // Widen the background/row only, not individual data columns. Wide data
    // still scrolls horizontally rather than compressing away its columns.
    let viewport_key = pane.unwrap_or("dashboard-exact-table-scroll");
    let presented = pane
        .and_then(|key| rune::memo::layout_with(key, |r| r[2]))
        .filter(|w| w.is_finite())
        .unwrap_or(0.0);
    let width = width.max(presented);
    if pane.is_some() {
        content = content.border(1.0, k.c.border_base);
    }
    let mut grid = col().key("dashboard-exact-data-grid").w(width).min_w(width);
    let mut headers = row().key("dashboard-exact-data-headers").gap(8.0);
    if pane.is_some() {
        headers = headers.w_full();
    }
    if populated {
        headers = headers.sticky_top(0.0).shrink().fill(k.c.layer_02);
    }
    if numbered {
        headers = headers.child(
            text("#")
                .role("columnheader")
                .w(40.0)
                .px(8.0)
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        );
    }
    for (index, (name, kind)) in columns.enumerate() {
        headers = headers.child(
            col()
                .key(format!("dashboard-exact-column-{index}"))
                .w(120.0)
                .child(
                    text(name.to_owned())
                        .font(k.ty.text_xsmall_medium)
                        .color(k.c.text_base)
                        .truncate(),
                )
                .child(
                    text(kind.to_owned())
                        .font(k.ty.text_xsmall)
                        .color(k.c.text_muted)
                        .truncate(),
                ),
        );
    }
    grid = grid.child(headers);
    for (index, values) in rows.iter().enumerate() {
        let mut cells = row()
            .key(format!("dashboard-exact-value-row-{index}"))
            .h(28.0)
            .shrink()
            .center_y()
            .gap(8.0);
        if numbered {
            cells = cells.child(
                text((index + 1).to_string())
                    .role("rowheader")
                    .key(format!("dashboard-query-retained-row-number-{index}"))
                    .w(40.0)
                    .px(8.0)
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted),
            );
        }
        for (ordinal, value) in values.iter().enumerate() {
            let value = match value {
                serde_json::Value::Null => "NULL".to_owned(),
                serde_json::Value::String(value) => value.clone(),
                value => value.to_string(),
            };
            cells = cells.child(
                text(value)
                    .key(format!("dashboard-exact-cell-{index}-{ordinal}"))
                    .w(120.0)
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_base)
                    .selectable(true)
                    .truncate(),
            );
        }
        grid = grid.child(cells);
    }
    let viewport = col().key(viewport_key).w_full().min_w(0.0);
    content = content.child(if populated {
        viewport.grow(1.0).min_h(0.0).scroll_xy().child(grid)
    } else {
        viewport.scroll_x().child(grid)
    });
    if rows.is_empty() {
        content = content.child(notice(k, "dashboard-exact-no-rows", empty, false));
    }
    if truncated {
        content = content.child(notice(
            k,
            "dashboard-exact-truncated",
            "dashboard.nativeWorkflowTruncated",
            false,
        ));
    }
    content
}

#[cfg(test)]
mod retained_expansion_tests {
    use super::*;

    #[test]
    fn retained_table_lease_never_matches_another_board_widget_or_run() {
        let widget = NativeDashboardWidgetIdentity {
            id: "tabular".into(),
            title: "Same title".into(),
            workflow_id: "saved-flow".into(),
            source: NativeDashboardWidgetSource::SavedWorkflowTable,
            captured_run_id: Some("run-a".into()),
            layout: Default::default(),
        };
        let lease = RetainedExpansion {
            board: "board-a".into(),
            widget: widget.clone(),
            serial: 0,
            opener_ring: false,
            config: RetainedChartControls::default(),
            query_owner: None,
            table_owner: None,
            body: RetainedBody::Table(Arc::new(NativeWorkflowDashboardTable {
                columns: Vec::new(),
                rows: Vec::new(),
                truncated: false,
            })),
        };
        assert!(lease.matches_tile("board-a", &widget));
        assert!(!lease.matches_tile("board-b", &widget));
        let mut replacement = widget.clone();
        replacement.id = "other".into();
        assert!(!lease.matches_tile("board-a", &replacement));
        let mut replacement = widget;
        replacement.captured_run_id = Some("run-b".into());
        assert!(!lease.matches_tile("board-a", &replacement));
        replacement.captured_run_id = None;
        assert!(!lease.matches_tile("board-a", &replacement));
        replacement.source = NativeDashboardWidgetSource::RetainedQueryChart;
        assert!(!lease.matches_tile("board-a", &replacement));
    }
}

#[cfg(test)]
mod exact_table_card_floor_test {
    use super::*;
    use std::cell::RefCell;
    thread_local! { static TILE_RECTS: RefCell<[Option<[f32; 4]>; 2]> = const { RefCell::new([None, None]) }; }

    fn view(state: &AppState, cx: &mut rune::Cx<AppState>) -> El {
        let (a, b) = (
            cx.layout("dashboard-exact-widget-a"),
            cx.layout("dashboard-exact-widget-b"),
        );
        TILE_RECTS.with(|v| *v.borrow_mut() = [a, b]);
        let board = NativeDashboardBoard {
            id: "default".into(),
            name: "Synthetic".into(),
        };
        let k = kit(false);
        let make = |id: &str, source| NativeDashboardWidgetIdentity {
            id: id.into(),
            title: id.into(),
            workflow_id: format!("wf-{id}"),
            source,
            captured_run_id: None,
            layout: datazen_ui_api::native_dashboard_layout::WidgetLayout {
                x: 0,
                y: 0,
                w: 6,
                h: 4,
            },
        };
        let theme = crate::ui::theme::app_theme(false);
        let a = make("a", NativeDashboardWidgetSource::IdleSqlTable);
        let b = make("b", NativeDashboardWidgetSource::UnsupportedWidget);
        let a_tile = tile(state, &board, &a, theme, false, k)
            .0
            .min_h((a.layout.h.clamp(2, 12) as f32) * 80.0);
        let b_tile = tile(state, &board, &b, theme, false, k)
            .0
            .min_h((b.layout.h.clamp(2, 12) as f32) * 80.0);
        col()
            .w_full()
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                col()
                    .w_full()
                    .gap(12.0)
                    .equal_columns(2)
                    .child(a_tile)
                    .child(b_tile),
            )
    }

    #[test]
    fn exact_table_status_cards_keep_equal_height_and_spacing() {
        for size in [(960.0, 640.0), (1440.0, 900.0)] {
            let mut rt =
                rune::Runtime::new(AppState::default(), view, size, rune::Env::new(false, 1.0));
            for _ in 0..12 {
                rt.frame(1.0 / 60.0);
            }
            let [a, b] = TILE_RECTS.with(|v| *v.borrow());
            let (a, b) = (a.unwrap(), b.unwrap());
            assert_eq!((a[1], a[3]), (b[1], b[3]));
            assert_eq!(a[3], super::super::dashboard_panel::DASHBOARD_CARD_MIN_H);
            assert!((b[0] - (a[0] + a[2]) - 12.0).abs() < 0.01);
        }
    }
}
