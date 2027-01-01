//! Result tabs, paging, presentation and completion of a running query.
use super::query_error_display;
use crate::components::chart::native_export::ChartExportStatus;
use crate::components::data_table::data_export_dialog::DataExportStatus;
use crate::components::query::query_artifact_export::ArtifactExportReceipt;
use crate::data_grid::DataGrid;
use crate::state_def::result_edits::{finish_preview, EditJob, RunningEdit};
use crate::state_def::QueryResultTab;
use crate::state_def::{AppState, NativeQueryExportStatus as Export, QueryResultSession};
use datazen_ui_api::{AdapterJob, NativeChartExportOwner, NativeQueryEditsOutcome};
use datazen_ui_api::{NativeQueryPage, QueryExecutionStats, TablePage};

impl QueryResultTab {
    pub(crate) fn dismiss_overlays(&mut self) {
        self.chart.dismiss_overlays();
        self.result_edits.dismiss();
    }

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
    /// The current retained result must belong to the current editor and the
    /// same live connection/database target. Neither a display row nor a
    /// parked editor's result grants that local ownership.
    pub(crate) fn selected_native_result_owner(&self) -> Option<&QueryResultTab> {
        if self.active != crate::types::Section::Workspace {
            return None;
        }
        let result = self.results.selected()?;
        let editor_tab = result.owner_editor_tab?;
        if self.tabs.selected_query()?.id != editor_tab {
            return None;
        }
        let target = result.owner_target.as_ref()?;
        let current_target = self
            .query_database_target()
            .or_else(|| self.desktop.native_from_catalog_target());
        (self.desktop_connection.as_deref() == Some(target.connection_id.as_str())
            && current_target.as_ref() == Some(target))
            .then_some(result)
    }

    pub(crate) fn query_result_writable(&self) -> bool {
        self.active == crate::types::Section::Workspace
            && self.tabs.selected_query().is_some()
            && self.desktop.read_native_safe_mode() == Ok(false)
            && self.query_editor_matches_connection()
            && !self.query_loading_for_editor()
            && self.effective_result_view() == crate::types::ResultView::Table
            && self
                .results
                .selected()
                .and_then(|tab| tab.artifact.as_ref())
                .is_some_and(|source| !source.writable_keys.is_empty())
    }

    pub(crate) fn submit_query_edits(&mut self, preview: bool, ring: bool) {
        if !self.query_result_writable() {
            return;
        }
        let Some((grid, tab)) = self.results.grid.as_ref().zip(self.results.selected()) else {
            return;
        };
        let Some(request) = tab.edit_request(grid, preview) else {
            return;
        };
        let execution_id = request.execution_id.clone();
        let accepted = self
            .desktop
            .begin_job(AdapterJob::CommitNativeQueryEdits(request));
        if let Some(tab) = self.results.selected_mut() {
            tab.result_edits
                .submitted(tab.id, execution_id, preview, ring, accepted);
        }
    }

    pub(super) fn finish_query_edits(&mut self, id: u32, outcome: NativeQueryEditsOutcome) {
        let show = self.results.selected == Some(id) && self.query_result_writable();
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

    /// A picker may outlive its dialog. Release the original tab without
    /// starting a write or touching the new editor's form.
    pub(crate) fn accept_query_export_picker(&mut self, id: u32) -> bool {
        let current = self.results.export_dialog == Some(id) && self.results.selected == Some(id);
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
        if self.results.export_dialog == Some(id) {
            self.results.export_form.status = status;
            self.results.export_form.error = error;
        }
    }

    #[cfg(test)]
    pub(super) fn ensure_query_result_tab_for_generation(&mut self, generation: u32) -> u32 {
        self.results
            .ensure_tab(Some(generation), self.query_editor_tabs.result_ids())
    }

    #[cfg(test)]
    pub(super) fn add_query_result_tab(&mut self, generation: Option<u32>) -> u32 {
        self.results
            .add_tab(generation, self.query_editor_tabs.result_ids())
    }

    /// A3: select a visible query result sub-tab by id.
    pub fn select_query_result_tab(&mut self, id: u32) -> bool {
        self.results.select(id)
    }

    /// A3: toggle pin state for a result sub-tab.
    pub fn toggle_pin_query_result_tab(&mut self, id: u32) {
        if let Some(tab) = self.results.tabs.iter_mut().find(|t| t.id == id) {
            tab.pinned = !tab.pinned;
        }
    }

    /// A3: close a result sub-tab (pinned or not) if present.
    pub fn close_query_result_tab(&mut self, id: u32) -> bool {
        let Some(index) = self.results.tabs.iter().position(|t| t.id == id) else {
            return false;
        };
        let dropped = self.results.tabs.remove(index);
        if self.results.selected == Some(id) {
            self.results.dismiss_overlays();
            self.results.selected = self.results.tabs.last().map(|tab| tab.id);
            self.results.restore_selected_grid();
            self.results.focused = false;
        }
        self.release_result_resources([dropped]);
        true
    }

    /// A3: honest toolbar affordances when no host capability exists.
    pub fn query_action_notice(&mut self, notice: impl Into<String>) {
        self.results.notice = Some(notice.into());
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
            self.results.notice = None;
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
            self.results.focused = false;
        }
    }

    /// Load into the selected editor's result surface.
    pub fn load_result_page(&mut self, columns: Vec<String>, rows: Vec<Vec<String>>) {
        if self.demo_fallback_allowed() {
            self.workspace.mark_result_open();
        }
        self.results.install_page(TablePage::read_only_query_result(columns, rows));
    }

    /// Bump and return the next query generation. Every run and every cancel
    /// starts one.
    pub fn next_query_generation(&mut self) -> u32 {
        self.retire_query_read_only_flight();
        self.query_generation += 1;
        self.query_generation
    }

    /// Synchronous results are produced by the selected editor. Stale
    /// generations, including cancelled runs, cannot recreate a result.
    pub fn deliver_query_result(&mut self, generation: u32, page: TablePage) {
        if generation == self.query_generation {
            if self.demo_fallback_allowed() {
                self.workspace.mark_result_open();
            }
            let _ = self.results.deliver_page(
                Some(generation),
                page.into(),
                None,
                self.query_editor_tabs.result_ids(),
                || false,
            );
        }
    }

    pub(crate) fn mark_query_error_copied(&mut self, id: u32, now: f64) {
        if let Some(tab) = self.results.tabs.iter_mut().find(|tab| tab.id == id) {
            tab.error_copied_until = Some(now + 1.5);
        }
    }

    pub(crate) fn query_copy_feedback_tick(&mut self, now: f64) -> bool {
        let mut dirty = false;
        for tab in &mut self.results.tabs {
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
        let requested = self.results.selected().map_or(self.results.view, |tab| {
            if tab.auto_chart {
                ResultView::Chart
            } else {
                tab.chart.view
            }
        });
        if requested == ResultView::Chart
            && !self
                .results
                .grid
                .as_ref()
                .is_some_and(crate::state_def::ChartState::available)
        {
            return ResultView::Table;
        }
        requested
    }

    /// A5: switch the query result presentation (table/chart).
    pub fn set_result_view(&mut self, view: crate::types::ResultView) {
        if let Some(tab) = self.results.selected_mut() {
            tab.auto_chart = false;
            tab.chart.view = view;
            if view != crate::types::ResultView::Chart {
                tab.chart.dismiss_overlays();
            } else {
                tab.result_edits.dismiss();
            }
        }
        if view != crate::types::ResultView::Table {
            self.results.reset_find();
        }
        self.results.view = view;
    }
}

impl QueryResultSession {
    pub(super) fn mount(&mut self, generation: Option<u32>, next_id: &mut u32) -> u32 {
        self.park_selected_grid();
        let id = self.ensure_tab(generation, next_id);
        self.selected = Some(id);
        self.restore_selected_grid();
        id
    }

    fn ensure_tab(&mut self, generation: Option<u32>, next_id: &mut u32) -> u32 {
        generation
            .and_then(|generation| {
                self.tabs
                    .iter()
                    .find(|tab| tab.generation == Some(generation))
                    .map(|tab| tab.id)
            })
            .unwrap_or_else(|| self.add_tab(generation, next_id))
    }

    pub(super) fn add_tab(&mut self, generation: Option<u32>, next_id: &mut u32) -> u32 {
        *next_id += 1;
        let id = *next_id;
        self.tabs.push(QueryResultTab {
            id,
            label: format!("Result {}", self.tabs.len() + 1),
            generation,
            ..QueryResultTab::default()
        });
        id
    }

    fn install_page(&mut self, page: TablePage) {
        self.detail.reset();
        let mut grid = DataGrid::new();
        grid.load_page_owned(page);
        grid.set_editable(false);
        self.grid = Some(grid);
        self.focused = false;
        self.view = crate::types::ResultView::Table;
        self.reset_find();
    }

    fn load_native_page(&mut self, result: NativeQueryPage) {
        let NativeQueryPage {
            page,
            column_types,
            null_cells,
        } = result;
        self.install_page(TablePage::read_only_query_result(page.columns, page.rows));
        if let Some(grid) = &mut self.grid {
            grid.set_query_column_types(column_types);
            grid.set_result_nulls(null_cells);
            grid.size_query_columns();
        }
    }

    pub(super) fn deliver_page(
        &mut self,
        generation: Option<u32>,
        page: NativeQueryPage,
        stats: Option<QueryExecutionStats>,
        next_id: &mut u32,
        auto_chart: impl FnOnce() -> bool,
    ) -> Option<&mut QueryResultTab> {
        self.mount(generation, next_id);
        self.focused = false;
        if stats.is_some_and(|stats| stats.affected_rows.is_some()) {
            self.grid = None;
        } else {
            self.load_native_page(page);
        }
        let tab = self.selected_mut()?;
        tab.dismiss_overlays();
        tab.execution_stats = stats;
        // Only a complete native single-statement publication auto-opens Chart.
        tab.auto_chart = stats.is_some_and(|stats| {
            stats.affected_rows.is_none()
                && stats.truncated_to.is_none()
                && stats.native_chart_ready
        }) && auto_chart();
        Some(tab)
    }

    pub(super) fn deliver_failure(
        &mut self,
        generation: u32,
        error: &str,
    ) -> Option<&mut QueryResultTab> {
        let tab = self
            .tabs
            .iter_mut()
            .find(|tab| tab.generation == Some(generation))?;
        let (classification, message) = query_error_display::split_safe_diagnostic(error);
        if classification != "the statement failed: Cancelled" {
            tab.error_key = Some(if classification == "the statement failed: SqlError" {
                "query.nativeStatementRejected"
            } else {
                "query.nativeStatementFailed"
            });
            tab.error_message = message.map(str::to_owned);
            tab.error_copied_until = None;
        }
        Some(tab)
    }
}
