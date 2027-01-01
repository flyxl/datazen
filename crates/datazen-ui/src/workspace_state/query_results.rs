//! Result tabs, paging, presentation and completion of a running query.
use super::query_error_display;
use crate::components::chart::native_export::ChartExportStatus;
use crate::components::data_table::data_export_dialog::DataExportStatus;
use crate::components::query::query_artifact_export::ArtifactExportReceipt;
use crate::data_grid::DataGrid;
use crate::state_def::result_edits::{finish_preview, EditJob, RunningEdit};
use crate::state_def::QueryResultTab;
use crate::state_def::{AppState, NativeQueryExportStatus as Export};
use datazen_ui_api::WorkspaceApi;
use datazen_ui_api::{AdapterJob, NativeChartExportOwner, NativeQueryEditsOutcome};
use datazen_ui_api::{NativeQueryPage, TablePage};

impl QueryResultTab {
    pub(crate) fn has_artifact(&self, id: &str) -> bool {
        self.published_results
            .as_ref()
            .is_some_and(|results| results.artifact_ids.iter().any(|artifact| artifact == id))
            || self
                .artifact
                .as_ref()
                .is_some_and(|source| source.artifact_id == id)
    }

    pub(super) fn finish_published_export(&mut self, result: Result<(String, u64), String>) {
        if !self.published_export.busy || self.published_export_review.is_some() {
            return;
        }
        match result {
            Ok((artifact_id, byte_length)) if self.has_artifact(&artifact_id) => self
                .published_export
                .finish_export(&ArtifactExportReceipt::Saved {
                    artifact_id,
                    byte_length,
                }),
            Err(error) => self.published_export.fail_export(error),
            _ => self
                .published_export
                .finish_export(&ArtifactExportReceipt::Cancelled),
        }
    }
}

impl AppState {
    pub(crate) fn query_result_writable(&self) -> bool {
        self.active == crate::types::Section::Workspace
            && self.tabs.selected_query().is_some()
            && self.desktop.read_native_safe_mode() == Ok(false)
            && self.query_editor_matches_connection()
            && !self.query_loading_for_editor()
            && self.effective_result_view() == crate::types::ResultView::Table
            && self
                .selected_result()
                .and_then(|tab| tab.artifact.as_ref())
                .is_some_and(|source| !source.writable_keys.is_empty())
    }

    pub(crate) fn submit_query_edits(&mut self, preview: bool, ring: bool) {
        if !self.query_result_writable() {
            return;
        }
        let Some((grid, tab)) = self.result_grid.as_ref().zip(self.selected_result()) else {
            return;
        };
        let Some(request) = tab.edit_request(grid, preview) else {
            return;
        };
        let execution_id = request.execution_id.clone();
        let accepted = self
            .desktop
            .begin_job(AdapterJob::CommitNativeQueryEdits(request));
        if let Some(tab) = self.selected_result_mut() {
            tab.result_edits
                .submitted(tab.id, execution_id, preview, ring, accepted);
        }
    }

    pub(super) fn finish_query_edits(&mut self, id: u32, outcome: NativeQueryEditsOutcome) {
        let show = self.selected_query_result == Some(id) && self.query_result_writable();
        let Some((tab, selected_grid)) = self.retained_result_with_editor_grid(id) else {
            return;
        };
        let Some(RunningEdit { execution_id, job }) = tab.result_edits.running.take() else {
            return;
        };
        if !tab
            .artifact
            .as_ref()
            .is_some_and(|source| source.execution_id == execution_id)
        {
            return;
        }
        match job {
            EditJob::Preview {
                epoch,
                ring,
                show: visible,
            } => {
                if visible && show {
                    finish_preview(&mut tab.result_edits, epoch, ring, outcome);
                }
            }
            EditJob::Commit(cells) => {
                let grid = selected_grid.or(tab.grid.as_mut());
                tab.result_edits.apply(grid, cells, outcome);
            }
        }
    }

    pub(super) fn finish_chart_export(
        &mut self,
        owner: NativeChartExportOwner,
        result: Result<(), String>,
    ) {
        let status = match owner {
            NativeChartExportOwner::Query(id) => self
                .retained_query_result_mut(id)
                .and_then(|tab| tab.chart.export.as_mut()),
            NativeChartExportOwner::Workflow(id) => self
                .workflow_chart_image_export
                .as_mut()
                .filter(|export| export.id == id)
                .map(|export| &mut export.status),
        };
        if let Some(status @ ChartExportStatus::Saving) = status {
            *status = match result {
                Ok(()) => ChartExportStatus::Saved,
                Err(error) => ChartExportStatus::Failed(error),
            };
        }
    }

    /// Commands operate on the visible result. Jobs can also finish on a parked editor.
    pub(crate) fn selected_result(&self) -> Option<&QueryResultTab> {
        let id = self.selected_query_result?;
        self.query_result_tabs.iter().find(|tab| tab.id == id)
    }

    pub(crate) fn selected_result_mut(&mut self) -> Option<&mut QueryResultTab> {
        let id = self.selected_query_result?;
        self.query_result_tabs.iter_mut().find(|tab| tab.id == id)
    }

    pub(super) fn park_selected_query_result_grid(&mut self) {
        self.reset_native_result_find();
        self.query_export_dialog = None;
        let grid = self.result_grid.take();
        if let Some(tab) = self.selected_result_mut() {
            tab.chart.dismiss_overlays();
            tab.result_edits.dismiss();
            tab.grid = grid;
        } else {
            self.result_grid = grid;
        }
    }

    pub(super) fn restore_selected_query_result_grid(&mut self) {
        self.result_grid = self.selected_result_mut().and_then(|tab| tab.grid.take());
    }

    /// A picker may outlive its dialog. Release the original tab without
    /// starting a write or touching the new editor's form.
    pub(crate) fn accept_query_export_picker(&mut self, id: u32) -> bool {
        let current =
            self.query_export_dialog == Some(id) && self.selected_query_result == Some(id);
        let Some(tab) = self.retained_query_result_mut(id) else {
            return false;
        };
        if !matches!(tab.export_status, Some(Export::ChoosingFile)) {
            return false;
        }
        tab.export_status = current.then_some(Export::Saving);
        current
    }

    pub(crate) fn finish_query_export(&mut self, id: u32, outcome: Export) {
        let Some(tab) = self.retained_query_result_mut(id) else {
            return;
        };
        if !matches!(tab.export_status, Some(Export::Saving)) {
            return;
        }
        let (status, error) = match &outcome {
            Export::Saved => (DataExportStatus::Success, None),
            Export::Failed(error) => (DataExportStatus::Form, Some(error.clone())),
            Export::Cancelled => (DataExportStatus::Form, None),
            _ => return,
        };
        tab.export_status = Some(outcome);
        if self.query_export_dialog == Some(id) {
            self.query_export_form.status = status;
            self.query_export_form.error = error;
        }
    }

    pub(super) fn ensure_query_result_tab_for_generation(&mut self, generation: u32) -> u32 {
        if let Some(id) = self
            .query_result_tabs
            .iter()
            .find(|t| t.generation == Some(generation))
            .map(|t| t.id)
        {
            return id;
        }
        self.add_query_result_tab(Some(generation))
    }

    pub(super) fn add_query_result_tab(&mut self, generation: Option<u32>) -> u32 {
        let id = self.next_query_result_id;
        self.next_query_result_id += 1;
        let label = format!("Result {}", self.query_result_tabs.len() + 1);
        self.query_result_tabs.push(QueryResultTab {
            id,
            label,
            generation,
            execution_stats: None,
            executed_sql: String::new(),
            owner_editor_tab: None,
            owner_target: None,
            result_edits: Default::default(),
            error_key: None,
            error_message: None,
            error_copied_until: None,
            artifact: None,
            published_export_review: None,
            published_results: None,
            published_export: Default::default(),
            export_status: None,
            auto_chart: false,
            chart: Default::default(),
            grid: None,
            pinned: false,
        });
        id
    }

    /// A3: select a query result sub-tab by id.
    pub fn select_query_result_tab(&mut self, id: u32) -> bool {
        if !self.query_result_tabs.iter().any(|t| t.id == id) {
            return false;
        }
        if self.selected_query_result != Some(id) {
            self.park_selected_query_result_grid();
            self.selected_query_result = Some(id);
            self.restore_selected_query_result_grid();
        }
        self.result_focused = false;
        true
    }

    /// A3: toggle pin state for a result sub-tab.
    pub fn toggle_pin_query_result_tab(&mut self, id: u32) {
        if let Some(tab) = self.query_result_tabs.iter_mut().find(|t| t.id == id) {
            tab.pinned = !tab.pinned;
        }
    }

    /// A3: close a result sub-tab (pinned or not) if present.
    pub fn close_query_result_tab(&mut self, id: u32) -> bool {
        let Some(index) = self.query_result_tabs.iter().position(|t| t.id == id) else {
            return false;
        };
        let was_selected = self.selected_query_result == Some(id);
        if was_selected {
            self.reset_native_result_find();
            // drop active grid (it is not parked in the tab)
            self.result_grid = None;
            self.selected_query_result = None;
        }
        let dropped = self.query_result_tabs.remove(index);
        self.release_result_resources([dropped]);
        if was_selected {
            self.selected_query_result = self.query_result_tabs.last().map(|t| t.id);
            self.restore_selected_query_result_grid();
            self.result_focused = false;
        }
        true
    }

    /// A3: honest toolbar affordances when no host capability exists.
    pub fn query_action_notice(&mut self, notice: impl Into<String>) {
        self.query_notice = Some(notice.into());
    }

    pub fn explain_query(&mut self) {
        if !self.desktop.supports_native_explain() {
            self.query_action_notice("Explain is not available in this host");
            return;
        }
        if self.connect_loading.is_some()
            || self.native_query.is_some()
            || self.query_loading.is_some()
        {
            return;
        }
        let Some(tab) = self.tabs.selected_query().map(|tab| tab.id) else {
            return;
        };
        if !self.bind_query_editor_for_execution() {
            return;
        }
        let sql = match self
            .sql
            .query_execution_text(|sql| self.desktop.editor_statement_ranges(sql))
        {
            Ok(Some(sql)) => sql,
            Ok(None) => return,
            Err(error) => {
                self.query_action_notice(error);
                return;
            }
        };
        let target = self.query_database_target();
        let generation = self.next_query_generation();
        self.query_database_picker_tab = None;
        if self
            .desktop
            .begin_native_explain(generation, sql.clone(), target)
        {
            self.query_notice = None;
            self.query_loading = Some(generation);
            self.native_query = Some(crate::native_query_close::NativeQuery::new(
                generation, tab, sql,
            ));
            self.query_plan = Some(crate::state_def::NativeExplainState {
                tab_id: tab,
                generation,
                outcome: None,
                tree_overrides: Default::default(),
            });
        } else {
            self.query_action_notice("The query plan could not start.");
        }
    }

    pub fn insert_snippet_sql(&mut self, sql: &str) {
        if !sql.is_empty() {
            self.sql.insert(sql);
            self.result_focused = false;
        }
    }

    /// Load a query result into the selected result tab's grid (and legacy mirror).
    pub fn load_result_page(&mut self, columns: Vec<String>, rows: Vec<Vec<String>>) {
        let page = self.workspace.open_result(columns, rows);
        self.install_result_page(page);
    }

    fn install_result_page(&mut self, page: TablePage) {
        let mut grid = DataGrid::new();
        grid.load_page_owned(page);
        grid.set_editable(false);
        self.result_grid = Some(grid);
        self.result_focused = false;
        // A5: a fresh result starts in table view with no active find.
        self.result_view = crate::types::ResultView::Table;
        self.reset_native_result_find();
    }

    pub(super) fn load_native_query_result(&mut self, result: NativeQueryPage) {
        let NativeQueryPage {
            page,
            column_types,
            null_cells,
        } = result;
        let page = self.workspace.open_result(page.columns, page.rows);
        self.install_result_page(page);
        if let Some(grid) = self.result_grid.as_mut() {
            grid.set_query_column_types(column_types);
            grid.set_result_nulls(null_cells);
            grid.size_query_columns();
        }
    }

    /// Bump and return the next query generation. Every run and every cancel
    /// starts one.
    pub fn next_query_generation(&mut self) -> u32 {
        self.retire_query_read_only_flight();
        self.query_generation += 1;
        self.query_generation
    }

    /// A result page arrives for a generation. Stale generations — superseded by
    /// a newer run or invalidated by a cancel — are dropped on the floor.
    /// A3: lands in the matching result tab and makes it selected.
    pub fn deliver_query_result(&mut self, generation: u32, page: TablePage) {
        self.deliver_query_result_with_stats(generation, page.into(), None);
    }

    pub(super) fn deliver_query_result_with_stats(
        &mut self,
        generation: u32,
        page: NativeQueryPage,
        execution_stats: Option<datazen_ui_api::QueryExecutionStats>,
    ) {
        if generation != self.query_generation {
            return;
        }
        self.park_selected_query_result_grid();
        let tab_id = self.ensure_query_result_tab_for_generation(generation);
        self.selected_query_result = Some(tab_id);
        self.restore_selected_query_result_grid();
        if let Some(tab) = self
            .query_result_tabs
            .iter_mut()
            .find(|tab| tab.id == tab_id)
        {
            tab.execution_stats = execution_stats;
        }
        if execution_stats.is_some_and(|stats| stats.affected_rows.is_some()) {
            self.result_grid = None;
            self.result_focused = false;
        } else {
            self.load_native_query_result(page);
        }
        // Only a fresh, complete native single-statement publication can
        // auto-open Chart. Keep this preference scoped to its own result tab
        // so a selected retained result is not silently charted instead.
        let auto_chart = execution_stats.is_some_and(|stats| {
            stats.affected_rows.is_none()
                && stats.truncated_to.is_none()
                && stats.native_chart_ready
        }) && self.desktop.read_native_auto_chart_on_query() == Ok(true);
        if let Some(tab) = self
            .query_result_tabs
            .iter_mut()
            .find(|tab| tab.id == tab_id)
        {
            tab.auto_chart = auto_chart;
        }
        self.park_selected_query_result_grid();
        self.restore_selected_query_result_grid();
    }

    pub(super) fn deliver_query_failure(&mut self, generation: u32, error: &str) {
        if generation != self.query_generation {
            return;
        }
        let (classification, message) = query_error_display::split_safe_diagnostic(error);
        // Keep the stable translation as fallback; driver detail reaches the
        // panel only after the host has sanitized it.
        let key = match classification {
            "the statement failed: Cancelled" => return,
            "the statement failed: SqlError" => "query.nativeStatementRejected",
            _ => "query.nativeStatementFailed",
        };
        if let Some(tab) = self
            .query_result_tabs
            .iter_mut()
            .find(|tab| tab.generation == Some(generation))
        {
            tab.error_key = Some(key);
            tab.error_message = message.map(str::to_owned);
            tab.error_copied_until = None;
        }
    }

    pub(crate) fn mark_query_error_copied(&mut self, id: u32, now: f64) {
        if let Some(tab) = self.query_result_tabs.iter_mut().find(|tab| tab.id == id) {
            tab.error_copied_until = Some(now + 1.5);
        }
    }

    pub(crate) fn query_copy_feedback_tick(&mut self, now: f64) -> bool {
        let mut dirty = false;
        for tab in &mut self.query_result_tabs {
            if tab.error_copied_until.is_some_and(|until| now >= until) {
                tab.error_copied_until = None;
                dirty = true;
            }
        }
        dirty
    }

    /// Cancel the in-flight query: bumping the generation invalidates every
    /// outstanding one, so their results are dropped when they arrive. A
    /// query job in flight also stops waiting: its marker leaves with the
    /// generation, and a late delivery finds only the stale check.
    pub fn cancel_query(&mut self) {
        if self.desktop.supports_native_query_stop() {
            if let Some(generation) = self
                .native_query
                .as_ref()
                .filter(|_| self.native_query_selected())
                .map(|query| query.generation)
            {
                self.request_running_query_stop(generation, false);
            }
            return;
        }
        if self.query_loading.is_some() && !self.query_loading_for_editor() {
            return;
        }
        self.next_query_generation();
        self.query_loading = None;
    }

    pub(crate) fn effective_result_view(&self) -> crate::types::ResultView {
        use crate::types::ResultView;
        let requested = self.selected_result().map_or(self.result_view, |tab| {
            if tab.auto_chart {
                ResultView::Chart
            } else {
                tab.chart.view
            }
        });
        if requested == ResultView::Chart
            && !self
                .result_grid
                .as_ref()
                .is_some_and(crate::state_def::ChartState::available)
        {
            return ResultView::Table;
        }
        requested
    }

    /// A5: switch the query result presentation (table/chart).
    pub fn set_result_view(&mut self, view: crate::types::ResultView) {
        if let Some(tab) = self.selected_result_mut() {
            tab.auto_chart = false;
            tab.chart.view = view;
            if view != crate::types::ResultView::Chart {
                tab.chart.dismiss_overlays();
            } else {
                tab.result_edits.dismiss();
            }
        }
        if view != crate::types::ResultView::Table {
            self.reset_native_result_find();
        }
        self.result_view = view;
    }
}
