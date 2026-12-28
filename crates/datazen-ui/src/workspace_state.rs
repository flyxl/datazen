//! AppState method implementations.

#![allow(unused_imports)]
use crate::constants::*;
use crate::data_grid::DataGrid;
use crate::sql_editor::SqlEditor;
use crate::state_def::*;
use crate::types::{Section, TableView, Tool};
use crate::views::{next_connection, workflow_yaml};
use crate::{icons, splitter};
use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ColumnDraft, ColumnFilter, ColumnSort, ConnectionProfile,
    DashboardWidget, DesktopAdapter, MemoryWorkspace, NativeQueryPage, NativeTablePage,
    NativeTableRowCount, ProgressSnapshot, QueryApi, Setting, SettingsApi, TabKind, TablePage,
    Tabs, UnimplementedAdapter, Workflow, WorkflowStepResult, WorkspaceApi,
    DESKTOP_NOT_IMPLEMENTED,
};
use rune::tok::{self, type_};
use rune::{
    col, oklch, row, text, text_input, App, AppSpec, Color, Cx, El, FileDialogOptions,
    FileDialogResult, Ime, Key, KeyEvent, TextEdit, Titlebar, Tx,
};

mod connection_change;
mod query_database_target;
#[cfg(test)]
mod query_delivery_tests;
#[path = "workspace_state/query_error_chat.rs"]
mod query_error_chat;
#[path = "workspace_state/query_error_diagnosis.rs"]
pub(crate) mod query_error_diagnosis;
#[path = "workspace_state/query_error_display.rs"]
mod query_error_display;
#[path = "workspace_state/query_error_retry.rs"]
pub(crate) mod query_error_retry;
pub(crate) mod table_drafts;
pub(crate) mod time_display;

/// Tracks an explicit Next request from a visible nonexact offset page.
/// It never modifies totals and never applies to ordinary reads.
pub(crate) struct TableNextProbe {
    generation: u32,
    tab_id: u32,
    connection: Option<String>,
    table: String,
    from: u32,
    page_size: u32,
    sort: Option<ColumnSort>,
    filter: Option<ColumnFilter>,
    exhausted: bool,
}

impl TableNextProbe {
    fn still_scoped(&self, state: &AppState) -> bool {
        self.generation == state.read_generation
            && self.connection == state.desktop_connection
            && state.connect_loading.is_none()
            && state.grid.has_page()
            && state.grid.table_label() == self.table
            && state.grid.page() == self.from
            && state.grid.page_size() == self.page_size
            && state.effective_table_page_size(&self.table) == self.page_size
            && state.tabs.selected().is_some_and(|tab| {
                tab.kind == TabKind::Table && tab.id == self.tab_id && tab.title == self.table
            })
            && state.manual_sort_for_table(&self.table) == self.sort.as_ref()
            && state.filter == self.filter
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TablePageSizeOwner {
    tab: u32,
    connection: String,
    session: u32,
    database: String,
    schema: String,
    table: String,
}

pub(crate) struct ConnectedFkActions {
    request: datazen_ui_api::NativeForeignKeyActionsRequest,
    tab: u32,
    rows: Option<Vec<datazen_ui_api::NativeForeignKeyActions>>,
}

impl ConnectedFkActions {
    fn matches(&self, request: &datazen_ui_api::NativeForeignKeyActionsRequest, tab: u32) -> bool {
        self.tab == tab && self.request == *request
    }
}

fn paired_fk_actions(
    keys: &[datazen_ui_api::ForeignKeySpec],
    actions: &[datazen_ui_api::NativeForeignKeyActions],
) -> bool {
    let mut unique = std::collections::HashSet::new();
    keys.len() == actions.len()
        && keys.iter().zip(actions).all(|(key, action)| {
            key == &action.key
                && unique.insert((
                    key.name.as_str(),
                    key.columns.as_slice(),
                    key.target_table.as_str(),
                    key.target_columns.as_slice(),
                ))
        })
}

impl AppState {
    pub(crate) fn live_native_table_page(&self) -> bool {
        if self.active != crate::types::Section::Workspace
            || !self.desktop.supports_native_table_transactions()
            || self.selected_bound_table().is_some()
            || self.native_kv.is_some()
            || self.er_schema.is_some()
            || self.ai_chat_open
            || self.desktop_catalog.is_none()
        {
            return false;
        }
        let Some(tab) = self.tabs.selected() else {
            return false;
        };
        if tab.kind != TabKind::Table
            || (self.grid.has_page() && self.grid.table_label() != tab.title)
            || (!self.grid.has_page() && self.table_read_error.is_none())
        {
            return false;
        }
        self.desktop_connection.as_ref().is_some_and(|id| {
            self.desktop_connections
                .as_ref()
                .is_some_and(|profiles| profiles.iter().any(|profile| &profile.id == id))
        })
    }

    /// Resolve an ordinary table in the live catalog, not in retained grid rows.
    fn table_page_size_owner(&self, title: &str) -> Option<TablePageSizeOwner> {
        if self.connect_loading.is_some() || self.native_kv.is_some() {
            return None;
        }
        let tab = self.tabs.selected()?;
        if tab.kind != TabKind::Table || tab.title != title {
            return None;
        }
        if let Some(target) = self.selected_bound_table() {
            return (self.selected_bound_view() && self.bound_structure_is_current(target)).then(
                || TablePageSizeOwner {
                    tab: tab.id,
                    connection: target.connection.clone(),
                    session: target.session,
                    database: target.database.clone(),
                    schema: target.schema.clone(),
                    table: title.to_owned(),
                },
            );
        }
        let mut matches = self
            .desktop_catalog
            .as_ref()?
            .databases
            .iter()
            .flat_map(|db| db.schemas.iter().map(move |schema| (db, schema)))
            .filter(|(_, schema)| schema.tables.iter().any(|name| name == title));
        let (db, schema) = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        Some(TablePageSizeOwner {
            tab: tab.id,
            connection: self.desktop_connection.clone()?,
            session: self.navigator_value_search_session_generation?,
            database: db.name.clone(),
            schema: schema.name.clone(),
            table: title.to_owned(),
        })
    }

    fn table_page_size_override(&self, title: &str) -> Option<u32> {
        self.table_page_size_owner(title).and_then(|owner| {
            self.table_page_sizes
                .get(&owner.tab)
                .filter(|(stored, _)| *stored == owner)
                .map(|(_, size)| *size)
        })
    }

    pub(crate) fn effective_table_page_size(&self, title: &str) -> u32 {
        self.table_page_size_override(title)
            .unwrap_or_else(|| self.table_page_size())
    }

    /// Offer the control only for a delivered page from the existing live
    /// ordinary read job, not demo/synchronous fallback or a driver allowlist.
    pub(crate) fn table_page_size_control_owner(&self) -> Option<(u32, u32, u32)> {
        let (owner, read) = self.table_page_size_offer.as_ref()?;
        if self.active != Section::Workspace
            || self.table_view != TableView::Data
            || self.read_generation != *read
            || self.table_read_error.is_some()
            || !self.grid.has_page()
            || self.grid.table_label() != owner.table
            || self.table_page_size_owner(&owner.table).as_ref() != Some(owner)
        {
            return None;
        }
        Some((owner.tab, owner.session, *read))
    }

    pub(crate) fn choose_table_page_size(&mut self, tab: u32, session: u32, read: u32, size: u32) {
        if ![25, 50, 100, 200, 500].contains(&size)
            || self.active != Section::Workspace
            || self.table_view != TableView::Data
            || self.read_generation != read
            || self.table_loading.is_some()
            || self.table_read_error.is_some()
            || self.commit_loading.is_some()
            || self.grid.is_editing()
            || self.grid.dirty_cells() != 0
            || !self.grid.has_page()
        {
            return;
        }
        let title = self.grid.table_label().to_owned();
        let Some(owner) = self.table_page_size_owner(&title) else {
            return;
        };
        if (owner.tab, owner.session) != (tab, session)
            || self.effective_table_page_size(&title) == size
        {
            return;
        }
        self.table_page_sizes.insert(tab, (owner.clone(), size));
        self.read_first_page_after_resize(owner);
    }

    fn read_first_page_after_resize(&mut self, owner: TablePageSizeOwner) {
        self.table_page = 0;
        self.grid.set_editable(false);
        self.show_table(&owner.table);
        self.table_page_size_retry = Some((owner, self.read_generation));
    }

    pub(crate) fn table_page_size_retry_owner(&self) -> Option<(TablePageSizeOwner, u32)> {
        let (owner, read) = self.table_page_size_retry.as_ref()?;
        if self.active != Section::Workspace
            || self.table_view != TableView::Data
            || self.read_generation != *read
            || self.table_loading.is_some()
            || self.table_read_error.is_none()
            || self.commit_loading.is_some()
            || self.grid.is_editing()
            || self.grid.dirty_cells() != 0
            || self.table_page_size_owner(&owner.table).as_ref() != Some(owner)
            || self.table_page_size_override(&owner.table).is_none()
        {
            return None;
        }
        Some((owner.clone(), *read))
    }

    pub(crate) fn retry_table_page_size(&mut self, owner: &TablePageSizeOwner, read: u32) {
        if self.table_page_size_retry_owner().as_ref() == Some(&(owner.clone(), read)) {
            self.read_first_page_after_resize(owner.clone());
        }
    }

    pub fn show_table(&mut self, title: &str) -> bool {
        if let Some(owner) = self.selected_bound_table().cloned() {
            if title != owner.table || !self.request_bound_table(owner, self.table_page) {
                self.grid = DataGrid::new();
                self.grid.set_editable(false);
                self.table_loading = None;
                self.table_read_error =
                    Some("The selected table session changed. Reopen the table.".into());
                return false;
            }
            return true;
        }

        // N1: a live host takes the read as a job and answers on its own
        // schedule. Until the delivery lands the grid keeps its previous
        // page and the footer says the read is in flight; a declined job
        // falls through to the synchronous paths below (H4's contract).
        let generation = self.next_read_generation();
        let read_owner = self.table_page_size_owner(title);
        let has_override = self.table_page_size_override(title).is_some();
        let sort = self.manual_sort_for_table(title).cloned();
        let page_size = self.effective_table_page_size(title);
        let job = AdapterJob::ReadTable {
            generation,
            table: title.to_owned(),
            page: self.table_page,
            page_size,
            sort: sort.clone(),
            filter: self.filter.clone(),
            structured: self.effective_structured_filter(),
        };
        if self.desktop.begin_job(job) {
            self.table_read_error = None;
            if self.grid.table_label() != title {
                self.table_commit_error = None;
                self.grid = DataGrid::new();
                self.grid.set_editable(false);
            }
            self.table_loading = Some(generation);
            self.table_page_size_read = read_owner
                .clone()
                .map(|owner| (owner, generation, page_size));
            if has_override {
                self.grid.set_editable(false);
            }
            self.active = Section::Workspace;
            if let Some(owner) = read_owner.as_ref() {
                self.capture_time_display_raw(owner, generation, page_size);
            }
            // Same-name tabs can retain the preceding rows while the read
            // runs; never display the preceding tab's column layout there.
            crate::data_grid::field_filter::restore_after_read(self);
            return true;
        }
        if has_override {
            // Never satisfy this live tab using the demo fallback.
            self.table_loading = None;
            self.grid.set_editable(false);
            self.table_read_error = Some("The table page could not be loaded.".into());
            return false;
        }
        if !self.structured_filter.is_empty() {
            self.table_read_error = Some("Structured filters require a live SQLite table.".into());
            return false;
        }
        // H4: the desktop adapter's read use case first; the port's memory
        // use case answers while the adapter is unwired. When both fail the
        // grid keeps its previous page.
        let page = self.table_page;
        let size = self.effective_table_page_size(title);
        let filter = self.filter.clone();
        let read = self
            .desktop
            .read_table_page(title, page, size, sort.as_ref(), filter.as_ref())
            .or_else(|_| {
                self.workspace
                    .open_table(title, page, size, sort.as_ref(), filter.as_ref())
            });
        match read {
            Ok(page) => {
                self.table_page = page.page;
                self.grid.load_page(&page);
                self.grid.set_editable(page.read_only.is_none());
                self.apply_table_column_widths();
                crate::data_grid::field_filter::restore_after_read(self);
                self.active = Section::Workspace;
                true
            }
            Err(_) => false,
        }
    }

    fn deliver_table_page(&mut self, generation: u32, page: Result<NativeTablePage, String>) {
        self.install_table_page(generation, page, false);
    }

    fn install_table_page(
        &mut self,
        generation: u32,
        page: Result<NativeTablePage, String>,
        capture_time_display_seed: bool,
    ) {
        if self
            .table_page_size_read
            .as_ref()
            .is_some_and(|(_, read, _)| *read == generation)
        {
            let (owner, read, size) = self.table_page_size_read.take().expect("matched read");
            if self.table_page_size_owner(&owner.table).as_ref() != Some(&owner) {
                if self.table_loading == Some(read) {
                    self.table_loading = None;
                }
                return;
            }
            if let Some(delivery) = page
                .as_ref()
                .ok()
                .filter(|_| generation == self.read_generation)
            {
                if delivery.page.table != owner.table || delivery.page.page_size != size {
                    if self.table_loading == Some(read) {
                        self.table_loading = None;
                    }
                    self.table_read_error =
                        Some("The table page no longer matches this tab.".into());
                    return;
                }
                self.table_page_size_offer = Some((owner, read));
            }
        }
        if self.table_loading == Some(generation) {
            self.table_loading = None;
        }
        if generation != self.read_generation {
            return;
        }
        match page {
            Ok(read) => {
                self.table_read_error = None;
                if let Some(mut probe) = self.table_next_probe.take() {
                    if !probe.exhausted
                        && probe.still_scoped(self)
                        && self.table_page == probe.from + 1
                        && read.bounded_offset
                        && !matches!(read.row_count, NativeTableRowCount::Exact(_))
                        && read.page.page == probe.from + 1
                        && read.page.page_size == probe.page_size
                        && read.page.table == probe.table
                        && read.page.sort == probe.sort
                        && read.page.filter == probe.filter
                        && read.page.rows.is_empty()
                    {
                        // The previous published rows remain genuinely visible;
                        // this empty, same-scope probe only answers "no Next".
                        self.table_page = probe.from;
                        probe.exhausted = true;
                        self.table_next_probe = Some(probe);
                        // Same displayed page: the scoped empty successor did not replace it.
                        crate::data_grid::filter_sql::bind_delivery(self);
                        return;
                    }
                }
                self.table_page = read.page.page;
                self.grid.load_table_page_with_column_sizing(&read);
                crate::data_grid::filter_sql::bind_delivery(self);
                self.grid.set_editable(read.page.read_only.is_none());
                if read.page.read_only.is_none() {
                    self.request_native_table_transaction(
                        &read.page.table,
                        datazen_ui_api::native_table_transaction::Operation::Refresh,
                    );
                }
                self.apply_table_column_widths();
                crate::data_grid::field_filter::restore_after_read(self);
                self.invalidate_time_display_seed();
                if capture_time_display_seed {
                    self.capture_accepted_time_display_raw(generation, &read);
                }
            }
            Err(error) => {
                if let Some(probe) = self.table_next_probe.take() {
                    if !probe.exhausted && probe.still_scoped(self) {
                        self.table_page = probe.from;
                    }
                }
                self.grid.set_editable(false);
                self.table_read_error = Some(error);
                if let Some(table) = self
                    .tabs
                    .selected()
                    .filter(|tab| tab.kind == TabKind::Table)
                    .map(|tab| tab.title.clone())
                {
                    self.request_native_table_transaction(
                        &table,
                        datazen_ui_api::native_table_transaction::Operation::Refresh,
                    );
                }
            }
        }
    }

    /// Reopen the selected table tab at the current page, sort and filter.
    pub fn reload_table_page(&mut self) {
        if let Some(tab) = self.tabs.selected() {
            if tab.kind == TabKind::Table {
                self.show_table(&tab.title.clone());
            }
        }
    }
    pub(crate) fn table_page_size_change_in_flight(&self) -> bool {
        self.table_page_size_read
            .as_ref()
            .is_some_and(|(owner, _, _)| {
                self.table_page_sizes
                    .get(&owner.tab)
                    .is_some_and(|(stored, _)| stored == owner)
            })
    }

    pub(crate) fn can_next_table_page(&self) -> bool {
        !self.table_page_size_change_in_flight()
            && self.grid.can_next_page()
            && (matches!(self.grid.row_count(), NativeTableRowCount::Exact(_))
                || (!self
                    .table_next_probe
                    .as_ref()
                    .is_some_and(|probe| probe.exhausted && probe.still_scoped(self))
                    && self.table_loading.is_none()
                    && self.table_read_error.is_none()
                    && self.connect_loading.is_none()
                    && self.effective_table_page_size(self.grid.table_label())
                        == self.grid.page_size()
                    && self.tabs.selected().is_some_and(|tab| {
                        tab.kind == TabKind::Table && tab.title == self.grid.table_label()
                    })))
    }

    pub fn next_table_page(&mut self) {
        if !self.can_next_table_page() {
            return;
        }
        if matches!(self.grid.row_count(), NativeTableRowCount::Exact(_)) {
            self.table_page = self.table_page.saturating_add(1);
            self.reload_table_page();
            return;
        }
        let Some(tab) = self.tabs.selected() else {
            return;
        };
        let mut probe = TableNextProbe {
            generation: self.read_generation,
            tab_id: tab.id,
            connection: self.desktop_connection.clone(),
            table: tab.title.clone(),
            from: self.grid.page(),
            page_size: self.grid.page_size(),
            sort: self.manual_sort_for_table(&tab.title).cloned(),
            filter: self.filter.clone(),
            exhausted: false,
        };
        self.table_page = probe.from + 1;
        self.reload_table_page();
        if self.read_generation != probe.generation
            && self.table_loading == Some(self.read_generation)
        {
            probe.generation = self.read_generation;
            self.table_next_probe = Some(probe);
        }
    }
    pub fn prev_table_page(&mut self) {
        if self.table_page_size_change_in_flight() || !self.grid.has_page() || self.grid.page() == 0
        {
            return;
        }
        self.table_page = self.table_page.saturating_sub(1);
        self.reload_table_page();
    }

    /// Only the selected table tab owns a manual ordering for this read.
    pub(crate) fn manual_sort_for_table(&self, title: &str) -> Option<&ColumnSort> {
        if self.connect_loading.is_some() {
            return None;
        }
        self.tabs
            .selected()
            .filter(|tab| tab.kind == TabKind::Table && tab.title == title)
            .and_then(|tab| self.manual_table_sorts.get(&tab.id))
    }

    pub(crate) fn set_selected_table_manual_sort(&mut self, sort: Option<ColumnSort>) {
        let Some(id) = self
            .tabs
            .selected()
            .filter(|tab| tab.kind == TabKind::Table)
            .map(|tab| tab.id)
        else {
            return;
        };
        if let Some(sort) = sort {
            self.manual_table_sorts.insert(id, sort);
        } else {
            self.manual_table_sorts.remove(&id);
        }
    }

    pub(crate) fn can_cycle_table_sort(&self) -> bool {
        self.active == Section::Workspace
            && self.connect_loading.is_none()
            && self.grid.has_page()
            && self.tabs.selected().is_some_and(|tab| {
                tab.kind == TabKind::Table && tab.title == self.grid.table_label()
            })
    }

    /// A header click cycles its column: none, ascending, descending, back to none.
    pub fn cycle_sort(&mut self, column: u32) {
        if !self.can_cycle_table_sort() {
            return;
        }
        let Some(name) = self.grid.column_name(column).map(str::to_owned) else {
            return;
        };
        let next = match self.manual_sort_for_table(self.grid.table_label()) {
            Some(sort) if sort.column == name && !sort.descending => Some(ColumnSort {
                column: name,
                descending: true,
            }),
            Some(sort) if sort.column == name => None,
            _ => Some(ColumnSort {
                column: name,
                descending: false,
            }),
        };
        self.set_selected_table_manual_sort(next);
        self.table_page = 0;
        self.reload_table_page();
    }

    /// The filter bar's Enter: read the editor, target the chosen column, return to page 1.
    pub fn apply_filter(&mut self) {
        self.clear_structured_filters();
        if let Some(tab) = self.tabs.selected() {
            self.bound_value_filters.remove(&tab.id);
        }
        let column = self.grid.column_name(self.filter_column).map(str::to_owned);
        let text = self.filter_editor.text.trim().to_owned();
        self.filter = match (column, text.is_empty()) {
            (Some(column), false) => Some(ColumnFilter {
                column,
                contains: text,
            }),
            _ => None,
        };
        self.table_page = 0;
        self.reload_table_page();
    }
    pub fn cycle_filter_column(&mut self) {
        if self.grid.cols == 0 {
            return;
        }
        self.filter_column = (self.filter_column + 1) % self.grid.cols;
        if self.filter.is_some() {
            self.apply_filter();
        }
    }

    /// Commit every staged edit to the stored rows, then reload the page.
    pub fn commit_staged_edits(&mut self) {
        if self.table_loading.is_some()
            || self.connect_loading.is_some()
            || self.grid.read_only_reason().is_some()
            || self.try_commit_reviewed_cells()
        {
            return;
        }
        if self.grid.has_any_staged_row_deletion() {
            return;
        }
        // N1/N6: a live host takes the batch as a job. The dirty marks stay
        // until the delivery lands — the job twin of H5's rule that a real
        // failure keeps them.
        if let Some(batch) = self.grid.commit_batch() {
            let generation = self.read_generation;
            if self
                .desktop
                .begin_job(AdapterJob::CommitCells { generation, batch })
            {
                self.commit_loading = Some(generation);
                self.table_commit_error = None;
                return;
            }
        }
        // H5: the desktop adapter's commit use case first — the grid's staged
        // edits travel as one batch. The fixed not-implemented error means
        // the host has not wired the use case yet, and the port's own staged
        // edits answer instead; any other failure is real and keeps the
        // dirty marks (no reload, so the grid keeps its staged state).
        if self.grid.has_nullable_edits() || self.grid.has_binary_edits() {
            return;
        }
        let table = self.grid.table_label().to_owned();
        let edits = self.grid.staged_edits();
        match self.desktop.commit_cells(&table, &edits) {
            Ok(_) => self.reload_settled_table(),
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                if self.workspace.commit_staged().is_ok() {
                    self.reload_settled_table();
                }
            }
            Err(error) => self.table_commit_error = Some(error),
        }
    }

    /// Drop every staged edit and reload the page back to the stored values.
    pub fn rollback_staged_edits(&mut self) {
        self.table_commit_error = None;
        self.workspace.rollback_staged();
        self.reload_settled_table();
    }

    fn park_selected_query_result_grid(&mut self) {
        self.reset_native_result_find();
        self.query_export_dialog = None;
        let grid = self.result_grid.take();
        if let Some(id) = self.selected_query_result {
            if let Some(tab) = self.query_result_tabs.iter_mut().find(|t| t.id == id) {
                tab.chart.dismiss_overlays();
                tab.result_edits.dismiss();
                tab.grid = grid;
                return;
            }
        }
        // No selected tab: keep legacy grid only (should be rare).
        self.result_grid = grid;
    }

    fn restore_selected_query_result_grid(&mut self) {
        self.result_grid = None;
        if let Some(id) = self.selected_query_result {
            if let Some(index) = self.query_result_tabs.iter().position(|t| t.id == id) {
                self.result_grid = self.query_result_tabs[index].grid.take();
            }
        }
    }

    fn ensure_query_result_tab_for_generation(&mut self, generation: u32) -> u32 {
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

    fn add_query_result_tab(&mut self, generation: Option<u32>) -> u32 {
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
        let Some(tab) = self
            .tabs
            .selected()
            .filter(|tab| tab.kind == TabKind::Query)
            .map(|tab| tab.id)
        else {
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
        let mut grid = DataGrid::new();
        grid.load_page(&page);
        grid.set_editable(false);
        self.result_grid = Some(grid);
        self.result_focused = false;
        // A5: a fresh result starts in table view with no active find.
        self.result_view = crate::types::ResultView::Table;
        self.reset_native_result_find();
    }

    fn load_native_query_result(&mut self, result: NativeQueryPage) {
        self.load_result_page(result.page.columns, result.page.rows);
        if let Some(grid) = self.result_grid.as_mut() {
            grid.set_query_column_types(result.column_types);
            grid.set_result_nulls(result.null_cells);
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

    fn deliver_query_result_with_stats(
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

    fn deliver_query_failure(&mut self, generation: u32, error: &str) {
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

    pub(crate) fn query_database_selection(
        &self,
    ) -> Option<(u32, datazen_ui_api::QueryDatabaseContext)> {
        if !self.query_editor_matches_connection() {
            return None;
        }
        let tab = self
            .tabs
            .selected()
            .filter(|tab| tab.kind == TabKind::Query)?;
        let mut context = self.desktop.native_query_database_context()?;
        if self.desktop_connection.as_deref() != Some(context.current.connection_id.as_str())
            || self.connect_loading.is_some()
        {
            return None;
        }
        if let Some(target) = self.query_database_targets.get(&tab.id) {
            context.current = target.clone();
        }
        Some((tab.id, context))
    }

    pub(crate) fn native_from_completion_scope(
        &self,
    ) -> Option<crate::sql_editor::CompletionScope> {
        if self.active != Section::Workspace
            || self.connect_loading.is_some()
            || self.desktop_catalog.is_none()
            || !self.query_editor_matches_connection()
        {
            return None;
        }
        let tab = self
            .tabs
            .selected()
            .filter(|tab| tab.kind == TabKind::Query)?;
        let default = self.desktop.native_from_catalog_target()?;
        if self.desktop_connection.as_deref() != Some(default.connection_id.as_str()) {
            return None;
        }
        let target = if let Some(target) = self.query_database_targets.get(&tab.id) {
            let context = self.desktop.native_query_database_context()?;
            if target.connection_id != default.connection_id
                || context.current.connection_id != default.connection_id
                || !context.choices.contains(&target.database)
            {
                return None;
            }
            target.clone()
        } else {
            default
        };
        Some(crate::sql_editor::CompletionScope {
            tab_id: tab.id,
            session_generation: self.navigator_value_search_session_generation?,
            target,
        })
    }

    /// A stale scope may not render, accept a key, or consume a new completion.
    pub(crate) fn catalog_completion_current(&self) -> bool {
        self.sql
            .alias_completion_serial()
            .is_none_or(|serial| self.alias_completion_current(serial))
            && self
                .sql
                .completion_scope()
                .is_none_or(|old| self.native_from_completion_scope().as_ref() == Some(old))
    }

    pub(crate) fn native_completion_has_verified_sqlite_dialect(
        &self,
        scope: &crate::sql_editor::CompletionScope,
    ) -> bool {
        use datazen_ui_api::native_sql_format::NativeSqlFormatLanguage;
        self.desktop
            .native_sql_format_context()
            .is_some_and(|context| {
                context.language == NativeSqlFormatLanguage::Sqlite
                    && context.session_generation == scope.session_generation
                    && context.default_target.connection_id == scope.target.connection_id
            })
    }

    pub(crate) fn refresh_native_from_completion(&mut self) {
        if self.request_alias_columns(false) {
            return;
        }
        if let Some(scope) = self.native_from_completion_scope() {
            if let Some(catalog) = self.desktop_catalog.as_ref() {
                let dialect =
                    crate::components::sql_editor::completion::SqlCompletionDialect::for_dialect_id(
                        "sqlite",
                    );
                let policy = self
                    .native_completion_has_verified_sqlite_dialect(&scope)
                    .then(|| (self.editor_completion_quote_policy(), &dialect));
                self.sql
                    .refresh_from_catalog_with_policy(scope, catalog, policy);
            }
        }
    }

    pub(crate) fn request_query_completion_refresh(&mut self) {
        let Some(connection_id) = self.desktop_connection.clone().filter(|_| {
            self.desktop_catalog
                .as_ref()
                .is_some_and(|catalog| !catalog.databases.is_empty())
        }) else {
            return;
        };
        if self.active != Section::Workspace
            || !self.query_editor_matches_connection()
            || self.connect_loading.is_some()
            || self.query_loading.is_some()
            || self.native_query.is_some()
        {
            return;
        }
        let Some(serial) = self.query_completion_refresh_serial.checked_add(1) else {
            self.query_completion_refresh
                .apply_refresh(Err("The metadata refresh could not be started.".into()));
            return;
        };
        self.query_completion_refresh.db_session_id = connection_id.clone();
        if !self.query_completion_refresh.begin_refresh() {
            return;
        }
        self.query_completion_refresh_serial = serial;
        self.query_notice = None;
        if !self.desktop.begin_job(AdapterJob::RefreshQueryCompletion {
            serial,
            connection_id,
        }) {
            self.query_completion_refresh
                .apply_refresh(Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into()));
        }
    }

    pub(crate) fn request_native_query_completion(&mut self) {
        if self.request_alias_columns(true) {
            return;
        }
        let scope = self.native_from_completion_scope();
        let dialect =
            crate::components::sql_editor::completion::SqlCompletionDialect::for_dialect_id(
                "sqlite",
            );
        let policy = scope
            .as_ref()
            .filter(|scope| self.native_completion_has_verified_sqlite_dialect(scope))
            .map(|_| (self.editor_completion_quote_policy(), &dialect));
        self.sql
            .request_completion_with_policy(scope.zip(self.desktop_catalog.as_ref()), policy);
    }

    pub(crate) fn query_database_target(&self) -> Option<datazen_ui_api::NativeQueryDatabase> {
        query_database_target::resolve(self)
    }

    /// Run the entire document explicitly. Plain Run and its keyboard
    /// shortcut still use only the selected/caret statement.
    pub fn run_query_script(&mut self) {
        self.run_query_script_with_owner(None);
    }

    pub(crate) fn run_query_ask_script(
        &mut self,
        owner: crate::query_editor_tabs::execution_ask::AskOwner,
    ) {
        self.run_query_script_with_owner(Some(owner));
    }

    fn run_query_script_with_owner(
        &mut self,
        ask_owner: Option<crate::query_editor_tabs::execution_ask::AskOwner>,
    ) {
        if self.connect_loading.is_some() || !self.desktop.supports_native_query_script() {
            return;
        }
        if self.query_database_switch.busy()
            || self.native_query.is_some()
            || self.query_loading.is_some()
        {
            self.query_action_notice("A query is still running.");
            return;
        }
        let Some(tab_id) = self
            .tabs
            .selected()
            .filter(|tab| tab.kind == TabKind::Query)
            .map(|tab| tab.id)
        else {
            return;
        };
        if !self.bind_query_editor_for_execution() {
            return;
        }
        let prepared =
            match crate::sql_editor::bind_params::prepare_for_execution(self, self.sql.doc()) {
                Ok(prepared) => prepared,
                Err(missing) => {
                    let notice = crate::i18n::t("query.editor.param.missingValue")
                        .replace("{token}", &missing.label);
                    self.show_result_message(crate::ui::result_message::MessageKind::Error, notice);
                    return;
                }
            };
        let sql = prepared.sql;
        let history_sql = prepared.history_sql;
        let history_values = prepared.history_values;
        let display_sql = history_sql.clone().unwrap_or_else(|| sql.clone());
        let generation = self.next_query_generation();
        self.query_database_picker_tab = None;
        let started = if let Some(owner) = ask_owner {
            self.desktop.begin_owned_native_query_with_history(
                tab_id,
                generation,
                sql.clone(),
                owner.target,
                Some(owner.attachment),
                true,
                history_sql.clone(),
            )
        } else if let Some(target) = self.query_database_target() {
            self.desktop.begin_owned_native_query_with_history(
                tab_id,
                generation,
                sql.clone(),
                target,
                None,
                true,
                history_sql.clone(),
            )
        } else {
            self.desktop.begin_native_query_script_with_history(
                generation,
                sql.clone(),
                history_sql.clone(),
            )
        };
        if started {
            crate::sql_editor::bind_params::record_history(self, &history_values);
            crate::app::dropped_sql::mark_run(self, generation, true);
            self.query_notice = None;
            self.query_loading = Some(generation);
            self.bind_query_result_delivery(generation);
            self.native_query = Some(
                crate::native_query_close::NativeQuery::new(generation, tab_id, sql)
                    .with_display_sql(display_sql),
            );
        } else {
            self.query_action_notice("The SELECT script could not start.");
        }
    }

    fn deliver_query_script(
        &mut self,
        generation: u32,
        pages: Result<Vec<datazen_ui_api::NativeQueryScriptPage>, String>,
    ) {
        let executed = self
            .native_query
            .as_ref()
            .filter(|query| query.generation == generation)
            .and_then(|query| {
                let sql = query.display_sql();
                self.desktop
                    .editor_statement_ranges(sql)?
                    .ok()
                    .map(|ranges| {
                        ranges
                            .into_iter()
                            .map(|range| sql.get(range).unwrap_or_default().trim().to_owned())
                            .collect::<Vec<_>>()
                    })
            })
            .unwrap_or_default();
        let mut statements = executed.into_iter();
        self.finish_running_query(generation, false);
        if self.query_loading == Some(generation) {
            self.query_loading = None;
        }
        if generation != self.query_generation {
            return;
        }
        let pages = match pages {
            Ok(pages) => pages,
            Err(error) => {
                if query_error_display::is_sql_error(&error) {
                    self.park_selected_query_result_grid();
                    self.selected_query_result =
                        Some(self.ensure_query_result_tab_for_generation(generation));
                    self.restore_selected_query_result_grid();
                    self.deliver_query_failure(generation, &error);
                } else {
                    self.query_action_notice(error);
                }
                return;
            }
        };
        let mut pages = pages.into_iter();
        let Some(first) = pages.next() else { return };
        self.deliver_query_result_with_stats(generation, first.page, None);
        let first_id = self.selected_query_result;
        if let Some(tab) = self
            .query_result_tabs
            .iter_mut()
            .find(|tab| Some(tab.id) == first_id)
        {
            tab.artifact = first.artifact;
            tab.published_results = first.published;
            tab.executed_sql = statements.next().unwrap_or_default();
        }
        for page in pages {
            self.park_selected_query_result_grid();
            self.selected_query_result = Some(self.add_query_result_tab(None));
            self.load_native_query_result(page.page);
            if let Some(tab) = self.query_result_tabs.last_mut() {
                tab.artifact = page.artifact;
                tab.published_results = page.published;
                tab.executed_sql = statements.next().unwrap_or_default();
            }
        }
        if let Some(first_id) = first_id {
            self.select_query_result_tab(first_id);
        }
    }

    fn reject_postgres_quoted_literal(&mut self, sql: &str) -> bool {
        use crate::components::db_type_badge::canonical_db_type;
        use crate::i18n::{t, with_language};
        use crate::ui::result_message::MessageKind;
        use crate::views::query::query_execution_gate::suspicious_pg_double_quote;

        let postgres = self
            .desktop_connection
            .as_ref()
            .zip(self.desktop_connections.as_ref())
            .and_then(|(id, profiles)| profiles.iter().find(|profile| &profile.id == id))
            .is_some_and(|profile| canonical_db_type(&profile.engine) == "postgresql");
        if !postgres || !suspicious_pg_double_quote(sql) {
            return false;
        }
        let message = with_language(self.builtin_language(), || {
            t("query.postgresDoubleQuoteHint")
        });
        self.show_result_message(MessageKind::Error, message);
        true
    }

    /// Run the statement at the cursor. A failed execution changes nothing; a
    /// successful one lands in the result grid only if still current.
    /// A3: creates a new result tab for this run and selects it (pinned tabs
    /// remain; unpinned prior tabs are kept for switching). A synchronous
    /// failure restores the previously selected result so the UI stays as it was.
    pub fn run_query(&mut self) {
        self.run_query_with_owner(
            None,
            crate::query_editor_tabs::execution_ask::Opener::Editor,
        );
    }

    pub(crate) fn run_query_from(
        &mut self,
        tx: &mut Tx,
        opener: crate::query_editor_tabs::execution_ask::Opener,
    ) {
        self.run_query_with_owner(None, opener);
        self.focus_new_query_review(tx);
    }

    pub(crate) fn run_query_ask_canonical(
        &mut self,
        owner: crate::query_editor_tabs::execution_ask::AskOwner,
        tx: &mut Tx,
        opener: crate::query_editor_tabs::execution_ask::Opener,
    ) {
        self.run_query_with_owner(Some(owner), opener);
        self.focus_new_query_review(tx);
    }

    fn run_query_with_owner(
        &mut self,
        ask_owner: Option<crate::query_editor_tabs::execution_ask::AskOwner>,
        opener: crate::query_editor_tabs::execution_ask::Opener,
    ) {
        use crate::query_editor_tabs::execution_review::Guard;
        if self.query_review_pending()
            || self.query_database_switch.busy()
            || self.connect_loading.is_some()
            || !self.bind_query_editor_for_execution()
        {
            return;
        }
        let Some(editor_tab) = self.tabs.selected().map(|tab| tab.id) else {
            return;
        };
        let native = self.desktop.supports_native_query_stop();
        if native && self.native_query.is_some() {
            self.query_action_notice("A query is still running.");
            return;
        }
        let review_owner = match self.sqlite_query_review_guard(ask_owner.as_ref()) {
            Guard::OutsideScope => None,
            Guard::Blocked => {
                self.query_action_notice("Could not verify the current SQLite query owner.");
                return;
            }
            Guard::Scoped(owner) => Some(owner),
        };
        let canonical_only = ask_owner.is_some() || review_owner.is_some();
        // A retry can replace a prior transaction-control notice with a
        // parser result (or a fresh result). Never leave the old notice on
        // screen after the editor document has changed.
        self.query_notice = None;
        let sql = match self.sql.query_execution_text(|doc| {
            let answer = self.desktop.editor_statement_ranges(doc);
            if canonical_only {
                Some(crate::query_editor_tabs::execution_ask::canonical_ranges(
                    doc, answer,
                ))
            } else {
                answer
            }
        }) {
            Ok(Some(sql)) => sql,
            Ok(None) => return,
            Err(error) => {
                self.show_result_message(crate::ui::result_message::MessageKind::Error, error);
                return;
            }
        };
        if review_owner.is_none()
            && self.defer_unclosed_native_transaction(editor_tab, sql.clone(), ask_owner.clone())
        {
            return;
        }
        if let Some(owner) = review_owner {
            // Native SQLite never dispatches a reconstructed/fallback statement.
            // Issue exactly these verified bytes or hold them for a one-use review.
            self.prepare_sqlite_query_review(editor_tab, sql, owner, opener);
        } else {
            self.issue_prepared_query(editor_tab, sql, ask_owner, None);
        }
    }

    pub(crate) fn issue_prepared_query(
        &mut self,
        editor_tab: u32,
        sql: String,
        ask_owner: Option<crate::query_editor_tabs::execution_ask::AskOwner>,
        read_only_notice: Option<crate::query_editor_tabs::execution_review::ReadOnlyNoticeScope>,
    ) {
        let canonical_only = ask_owner.is_some();
        let native = self.desktop.supports_native_query_stop();
        let prepared = match crate::sql_editor::bind_params::prepare_for_execution(self, &sql) {
            Ok(prepared) => prepared,
            Err(missing) => {
                let notice = crate::i18n::t("query.editor.param.missingValue")
                    .replace("{token}", &missing.label);
                self.show_result_message(crate::ui::result_message::MessageKind::Error, notice);
                return;
            }
        };
        let sql = prepared.sql;
        let history_sql = prepared.history_sql;
        let history_values = prepared.history_values;
        let display_sql = history_sql.clone().unwrap_or_else(|| sql.clone());
        if self.reject_postgres_quoted_literal(&sql) {
            return;
        }
        let previous_selected = self.selected_query_result;
        let generation = self.next_query_generation();
        let target = ask_owner
            .as_ref()
            .map(|owner| owner.target.clone())
            .or_else(|| self.query_database_target());
        let owner_target = target
            .clone()
            .or_else(|| self.desktop.native_from_catalog_target());
        self.query_notice = None;
        self.park_selected_query_result_grid();
        let tab_id = self.ensure_query_result_tab_for_generation(generation);
        if let Some(tab) = self
            .query_result_tabs
            .iter_mut()
            .find(|tab| tab.id == tab_id)
        {
            tab.executed_sql.clone_from(&display_sql);
            tab.owner_editor_tab = Some(editor_tab);
            tab.owner_target.clone_from(&owner_target);
        }
        self.selected_query_result = Some(tab_id);
        self.restore_selected_query_result_grid();
        self.result_focused = false;
        // N1: a live host runs the statement as a job; the editor keeps its
        // document and the result area says the query is in flight until the
        // delivery lands (dropped when its generation went stale, as in Q5).
        self.query_database_picker_tab = None;
        let notice_owner = ask_owner.clone();
        let started = if let Some(owner) = ask_owner {
            self.desktop.begin_owned_native_query_with_history(
                editor_tab,
                generation,
                sql.clone(),
                owner.target,
                Some(owner.attachment),
                false,
                history_sql.clone(),
            )
        } else if let Some(target) = owner_target.as_ref() {
            self.desktop.begin_owned_native_query_with_history(
                editor_tab,
                generation,
                sql.clone(),
                target.clone(),
                None,
                false,
                history_sql.clone(),
            )
        } else {
            self.desktop.begin_job(AdapterJob::RunQuery {
                generation,
                sql: sql.clone(),
            })
        };
        if started {
            crate::sql_editor::bind_params::record_history(self, &history_values);
            crate::app::dropped_sql::mark_run(self, generation, false);
            self.query_loading = Some(generation);
            self.bind_query_result_delivery(generation);
            if native {
                if let (Some(owner), Some(scope)) = (notice_owner, read_only_notice) {
                    self.arm_query_read_only_flight(editor_tab, generation, owner, scope);
                }
                if let Some(tab) = self.tabs.selected() {
                    self.native_query = Some(
                        crate::native_query_close::NativeQuery::new(generation, tab.id, sql)
                            .with_display_sql(display_sql),
                    );
                }
            }
            return;
        }
        if canonical_only || target.is_some() || native {
            // A Native worker can reject an otherwise supported request
            // (e.g. the channel closed). Never report demo execution in
            // place of the declined live command.
            let _ = self.close_query_result_tab(tab_id);
            if self.selected_query_result != previous_selected {
                if let Some(prev) = previous_selected {
                    let _ = self.select_query_result_tab(prev);
                }
            }
            self.query_action_notice(if target.is_some() {
                "The selected query database is no longer available."
            } else {
                "The query worker could not start the statement."
            });
            return;
        }
        match self.workspace.execute(&sql) {
            Ok(page) => self.deliver_query_result(generation, page),
            Err(_) => {
                // Synchronous failure: drop the empty pending tab and restore the
                // previous result view.
                self.query_loading = None;
                let _ = self.close_query_result_tab(tab_id);
                if self.selected_query_result != previous_selected {
                    if let Some(prev) = previous_selected {
                        let _ = self.select_query_result_tab(prev);
                    }
                }
            }
        }
    }

    /// Bump and return the next table read generation. Every read request —
    /// a fresh open, a page turn, a reload — starts one, so a delivery from
    /// a read the state has moved past is dropped (N1, plan invariant 3).
    pub fn next_read_generation(&mut self) -> u32 {
        let generation = self
            .next_available_table_read_generation()
            .expect("Native table read generation exhausted");
        self.start_table_read_generation(generation);
        generation
    }

    fn start_table_read_generation(&mut self, generation: u32) {
        self.clear_time_display_read();
        self.table_page_size_picker = None;
        self.table_page_size_read = None;
        self.table_page_size_retry = None;
        self.table_page_size_offer = None;
        self.table_detail.dismiss();
        self.table_freeze.dismiss();
        self.table_field_filter.dismiss();
        self.table_next_probe = None;
        self.read_generation = generation;
    }

    /// Bump and return the next structure generation (E1). Every structure
    /// request — a table open, a view switch, an ER open — starts one, so a
    /// delivery from a read the table's entry has moved past is dropped.
    pub fn next_structure_generation(&mut self) -> u32 {
        self.table_ddl_context = None;
        self.structure_generation += 1;
        self.structure_generation
    }

    pub(crate) fn selected_bound_table(&self) -> Option<&datazen_ui_api::NativeStructureTarget> {
        self.bound_table_tabs.get(&self.tabs.selected()?.id)
    }

    pub(crate) fn selected_bound_view(&self) -> bool {
        self.selected_bound_table()
            .zip(self.desktop_catalog.as_ref())
            .is_some_and(|(target, catalog)| target.is_view_in(catalog))
    }

    pub(crate) fn selected_bound_value_filter(
        &self,
    ) -> Option<&datazen_ui_api::native_navigator_objects::ValuePredicate> {
        self.bound_value_filters.get(&self.tabs.selected()?.id)
    }

    pub(crate) fn clear_bound_value_filter(&mut self) {
        if let Some(tab) = self.tabs.selected() {
            self.bound_value_filters.remove(&tab.id);
            self.table_page = 0;
            self.reload_table_page();
        }
    }

    pub(crate) fn bound_structure_is_current(
        &self,
        target: &datazen_ui_api::NativeStructureTarget,
    ) -> bool {
        self.active == Section::Workspace
            && self.connect_loading.is_none()
            && self.desktop_connection.as_deref() == Some(target.connection.as_str())
            && self.navigator_value_search_session_generation == Some(target.session)
            && self.selected_bound_table() == Some(target)
            && self
                .desktop_catalog
                .as_ref()
                .is_some_and(|catalog| target.is_present_in(catalog))
    }

    #[allow(dead_code)]
    pub(crate) fn request_bound_table(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
        page: u32,
    ) -> bool {
        if !self.bound_structure_is_current(&target) {
            return false;
        }
        let page_size = self.effective_table_page_size(&target.table);
        let read_owner = self.table_page_size_owner(&target.table);
        let generation = self.next_read_generation();
        if !self.desktop.begin_job(AdapterJob::ReadBoundTable {
            generation,
            target: target.clone(),
            page,
            page_size,
            sort: self.manual_sort_for_table(&target.table).cloned(),
            filter: self.filter.clone(),
            structured: self.effective_structured_filter(),
            value_search: self.selected_bound_value_filter().cloned(),
        }) {
            return false;
        }
        self.table_read_error = None;
        self.table_loading = Some(generation);
        self.table_page_size_read = read_owner.map(|owner| (owner, generation, page_size));
        self.grid.set_editable(false);
        self.bound_table = Some((generation, target, None));
        true
    }

    pub(crate) fn request_bound_structure(
        &mut self,
        target: datazen_ui_api::NativeStructureTarget,
    ) -> bool {
        if !self.bound_structure_is_current(&target) {
            return false;
        }
        let generation = self.next_structure_generation();
        if !self.desktop.begin_job(AdapterJob::ReadBoundStructure {
            generation,
            target: target.clone(),
        }) {
            self.bound_structure = Some((
                generation,
                target,
                Some(Err(crate::i18n::t("common.loadTableStructureFailed").into())),
            ));
            return false;
        }
        self.bound_structure = Some((generation, target, None));
        true
    }

    fn connected_fk_request(
        &self,
        generation: u32,
        title: &str,
    ) -> Option<(datazen_ui_api::NativeForeignKeyActionsRequest, u32)> {
        if self.active != Section::Workspace
            || self.table_view != crate::types::TableView::ForeignKeys
            || self.connect_loading.is_some()
            || self.selected_bound_table().is_some()
            || self.table_read_error.is_some()
            || !self.grid.has_page()
            || self.grid.table_label() != title
        {
            return None;
        }
        let tab = self
            .tabs
            .selected()
            .filter(|tab| tab.kind == TabKind::Table && tab.title == title)?;
        let attachment = self.desktop.native_navigator_objects_attachment()?;
        if self.desktop_connection.as_deref() != Some(attachment.connection.as_str())
            || self.navigator_value_search_session_generation != Some(attachment.generation)
        {
            return None;
        }
        let mut relations = self
            .desktop_catalog
            .as_ref()?
            .databases
            .iter()
            .flat_map(|db| {
                db.schemas.iter().flat_map(move |schema| {
                    schema
                        .tables
                        .iter()
                        .map(move |name| (db, schema, name, true))
                        .chain(
                            schema
                                .views
                                .iter()
                                .map(move |name| (db, schema, name, false)),
                        )
                })
            })
            .filter(|(_, _, name, _)| name.as_str() == title);
        let (database, schema, _, is_table) = relations.next()?;
        if !is_table || relations.next().is_some() {
            return None;
        }
        let target = datazen_ui_api::NativeStructureTarget {
            connection: attachment.connection.clone(),
            session: attachment.generation,
            database: database.name.clone(),
            schema: schema.name.clone(),
            table: title.to_owned(),
        };
        Some((
            datazen_ui_api::NativeForeignKeyActionsRequest {
                generation,
                attachment,
                target,
            },
            tab.id,
        ))
    }

    pub(crate) fn connected_fk_actions_for(
        &self,
        title: &str,
    ) -> Option<&[datazen_ui_api::NativeForeignKeyActions]> {
        let entry = self.structures.get(title)?;
        if entry.loading || entry.error.is_some() {
            return None;
        }
        let (current, tab) = self.connected_fk_request(entry.generation, title)?;
        let accepted = self
            .connected_fk_actions
            .as_ref()
            .filter(|recent| recent.matches(&current, tab))?;
        let actions = accepted.rows.as_deref()?;
        paired_fk_actions(&entry.data.as_ref()?.foreign_keys, actions).then_some(actions)
    }

    /// E1: ask for one table's structure as a job — the four reads (DDL,
    /// columns, indexes, foreign keys) travel together and land as one
    /// delivery. A host that declines the job keeps the synchronous reads:
    /// the decline promises the synchronous methods serve, and the demo
    /// process's memory port is memory-speed — the same cache fills on the
    /// spot and the render path stays adapter-free either way.
    pub fn begin_structure_read(&mut self, table: &str) {
        self.connected_fk_actions = None;
        if let Some(owner) = self.selected_bound_table().cloned() {
            if table == owner.table {
                self.request_bound_structure(owner);
            }
            return;
        }

        let generation = self.next_structure_generation();
        let job = AdapterJob::ReadStructure {
            generation,
            table: table.to_owned(),
        };
        let fk_request = self.connected_fk_request(generation, table);
        if self.desktop.begin_job(job) {
            self.connected_fk_actions = fk_request.map(|(request, tab)| ConnectedFkActions {
                request,
                tab,
                rows: None,
            });
            self.structures.insert(
                table.to_owned(),
                StructureState {
                    generation,
                    loading: true,
                    error: None,
                    data: None,
                },
            );
            return;
        }
        let data = datazen_ui_api::TableStructure {
            ddl: self.structure_ddl(table).unwrap_or_default(),
            columns: self.structure_columns(table).unwrap_or_default(),
            primary_keys: Vec::new(),
            indexes: self.structure_indexes(table).unwrap_or_default(),
            foreign_keys: self.structure_foreign_keys(table).unwrap_or_default(),
            ..Default::default()
        };
        self.structures.insert(
            table.to_owned(),
            StructureState {
                generation,
                loading: false,
                error: None,
                data: Some(data),
            },
        );
    }

    /// Bump and return the next widget-bars generation (E2). Every bars
    /// request — a dashboards open, a widget save, a manual refresh —
    /// starts one, so a delivery from a read the widget's entry has moved
    /// past is dropped.
    pub fn next_widget_bars_generation(&mut self) -> u32 {
        self.widget_bars_generation += 1;
        self.widget_bars_generation
    }

    /// E2: ask for one widget's bars as a job — the widget's query runs
    /// over the live session on the worker's runtime. A host that declines
    /// the job keeps the synchronous bars read (the demo process's memory
    /// port) and the same cache fills on the spot.
    pub fn begin_widget_bars_read(&mut self, id: u64) {
        let generation = self.next_widget_bars_generation();
        let job = AdapterJob::WidgetBars { generation, id };
        if self.desktop.begin_job(job) {
            self.widget_bars.insert(
                id,
                WidgetBarsState {
                    generation,
                    loading: true,
                    error: None,
                    bars: None,
                },
            );
            return;
        }
        let bars = self.host_widget_bars(id);
        self.widget_bars.insert(
            id,
            WidgetBarsState {
                generation,
                loading: false,
                error: None,
                bars: Some(bars),
            },
        );
    }

    pub(crate) fn refresh_saved_dashboard_sql(&mut self, id: u64) {
        let generation = self.next_widget_bars_generation();
        if self
            .desktop
            .begin_job(AdapterJob::RefreshNativeDashboardSql { generation, id })
        {
            self.widget_bars.insert(
                id,
                WidgetBarsState {
                    generation,
                    loading: true,
                    error: None,
                    bars: None,
                },
            );
        } else {
            self.begin_widget_bars_read(id);
        }
    }

    /// E2: ask for every widget's bars — the page's open, a save and the
    /// manual refresh button all restart the whole chart set.
    pub fn refresh_widget_bars(&mut self) {
        let ids: Vec<u64> = self.host_widgets().iter().map(|widget| widget.id).collect();
        for id in ids {
            self.begin_widget_bars_read(id);
        }
    }

    pub(crate) fn effective_result_view(&self) -> crate::types::ResultView {
        use crate::types::ResultView;
        let requested = self
            .query_result_tabs
            .iter()
            .find(|tab| Some(tab.id) == self.selected_query_result)
            .map_or(self.result_view, |tab| {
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
                .is_some_and(crate::views::result_workspace::live_chart::available)
        {
            return ResultView::Table;
        }
        requested
    }

    /// A5: switch the query result presentation (table/chart).
    pub fn set_result_view(&mut self, view: crate::types::ResultView) {
        if let Some(tab) = self
            .query_result_tabs
            .iter_mut()
            .find(|tab| Some(tab.id) == self.selected_query_result)
        {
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

    /// A host job's answer arrived on the poll path. The loading marker of
    /// the finished request always clears; the state itself is written only
    /// when the delivery's generation is still the current one.
    pub fn deliver_host_job(&mut self, delivery: AdapterDelivery) {
        match delivery {
            AdapterDelivery::NativeMcpClient {
                epoch,
                action,
                result,
            } => {
                crate::views::settings::mcp_client_live::deliver(self, epoch, action, result);
            }
            AdapterDelivery::NativeDashboardScheduleUpdated => {}
            AdapterDelivery::NativeDashboardNotification { title, body } => {
                self.shell_feedback.dashboard_notification(title, body)
            }
            AdapterDelivery::ColumnStats { revision, result } => {
                crate::data_grid::native_column_stats::deliver(self, revision, result);
            }
            AdapterDelivery::QueryCompletionColumns {
                serial,
                target,
                result,
            } => self.finish_alias_columns(serial, target, result),
            AdapterDelivery::QueryCompletionRefreshed {
                serial,
                connection_id,
                result,
            } => {
                if serial != self.query_completion_refresh_serial
                    || self.desktop_connection.as_deref() != Some(connection_id.as_str())
                {
                    return;
                }
                match result {
                    Ok(catalog) => {
                        self.desktop_catalog = Some(catalog);
                        self.query_completion_refresh.apply_refresh(Ok(()));
                        self.refresh_native_from_completion();
                        if let Some(message) = self.query_completion_refresh.done_message.clone() {
                            self.query_notice = Some(message);
                        }
                    }
                    Err(error) => self.query_completion_refresh.apply_refresh(Err(error)),
                }
            }
            AdapterDelivery::NativePrompts { epoch, result } => {
                self.receive_native_prompts(epoch, result)
            }
            AdapterDelivery::SqliteSchemaCatalogRead {
                epoch,
                side,
                result,
            } => {
                self.native_transfer
                    .schema_catalog_read_completed(epoch, side, result);
                self.finish_migration_profile_load();
                self.finish_schema_config_import();
            }
            AdapterDelivery::NativeTransferRead {
                epoch,
                side,
                result,
            } => {
                crate::i18n::with_language(self.builtin_language(), || {
                    self.native_transfer.read_completed(epoch, side, result);
                });
                self.refresh_database_mapping();
                if side == datazen_ui_api::native_transfer::TransferSide::Source {
                    let transfer = &mut self.native_transfer;
                    if let Some(catalog) = &transfer.source.catalog {
                        transfer.sql_file.apply_loaded_columns(&catalog.columns);
                    }
                }
                self.finish_migration_profile_load();
                self.finish_schema_config_import();
            }
            AdapterDelivery::NativeTransferReviewed { epoch, result } => {
                self.native_transfer.review_completed(epoch, result);
            }
            AdapterDelivery::NativeMigrationHistoryRead {
                epoch,
                operation,
                result,
            } => {
                self.apply_native_migration_history(epoch, operation, result);
            }
            AdapterDelivery::NativeSyncHistoryRecovered { epoch, result } => {
                self.apply_native_sync_history_recovery(epoch, result);
            }
            AdapterDelivery::NativeTransferFinished { epoch, result } => {
                self.finish_native_transfer_worker(epoch, result);
            }
            AdapterDelivery::NativeDatabaseTransfer { epoch, result } => {
                self.finish_database_transfer(epoch, result);
            }
            AdapterDelivery::NativeTransferSqlFileReviewed { epoch, result } => {
                self.finish_transfer_sql_file_review(epoch, result);
            }
            AdapterDelivery::NativeTransferSqlFileFinished { epoch, result } => {
                self.finish_transfer_sql_file(epoch, result);
            }
            AdapterDelivery::NativeMigrationProfiles {
                epoch,
                kind,
                result,
            } => {
                self.migration_profile_reply(epoch, kind, result);
            }
            AdapterDelivery::NativeCsvReviewed { epoch, result } => {
                if crate::views::native_table_import::owns_delivery(self, epoch) {
                    crate::views::native_table_import::reviewed(self, result);
                } else {
                    self.csv_reviewed(epoch, result);
                }
            }
            AdapterDelivery::NativeCsvAppended { epoch, result } => {
                if crate::views::native_table_import::owns_delivery(self, epoch) {
                    crate::views::native_table_import::appended(self, result);
                } else {
                    self.csv_appended(epoch, result);
                }
            }
            AdapterDelivery::NativeSyncPreviewed { epoch, result } => {
                self.native_transfer.sync_completed(epoch, result);
            }
            AdapterDelivery::NativeDataSync { epoch, result } => {
                self.finish_formal_sync(epoch, result)
            }
            AdapterDelivery::NativeDataSyncJobProgress { epoch, job } => {
                self.update_formal_sync_job(epoch, job)
            }
            AdapterDelivery::NativeDataSyncJobsRead(result) => {
                let native = &mut self.native_transfer;
                match result {
                    Ok(jobs) => {
                        for job in jobs {
                            if !native.sync_jobs.iter().any(|known| known.id == job.id) {
                                native.sync_jobs.push(job);
                            }
                        }
                        native.sync_jobs.truncate(5);
                    }
                    Err(error) => native.sync_jobs_error = Some(error),
                }
            }
            AdapterDelivery::NativeDataSyncExplained { epoch, result } => {
                self.finish_data_sync_explanation(epoch, result)
            }
            AdapterDelivery::NativeSchemaConfigSaved { epoch, result } => {
                self.schema_config_saved(epoch, result);
            }
            AdapterDelivery::NativeSchemaObjectsRead { epoch, result } => {
                self.schema_objects_read(epoch, result);
            }
            AdapterDelivery::NativeSchemaPlanPrepared { epoch, result } => {
                self.schema_plan_prepared(epoch, result);
            }
            AdapterDelivery::NativeSchemaPlanDeployed { epoch, result } => {
                self.schema_plan_deployed(epoch, result);
            }
            AdapterDelivery::NativeSchemaCompared { epoch, result } => {
                if self.native_transfer.schema_tables.is_comparing() {
                    self.schema_table_compared(epoch, result);
                } else {
                    self.native_transfer.embedded_schema_compared(epoch, result);
                }
            }
            AdapterDelivery::ConnectionProbed { request_id, result } => {
                if self.connection_dialog_open
                    && self.connection_probe_pending
                    && request_id == self.connection_probe_id
                {
                    self.connection_probe_pending = false;
                    self.connection_probe_result = Some(result);
                }
            }
            AdapterDelivery::RedisProbed { epoch, result } => {
                if self.connection_dialog_open && epoch == self.connection_dialog_epoch {
                    self.redis_probe_pending = false;
                    self.redis_probe_result = Some(result);
                }
            }
            AdapterDelivery::KvRead { request, result } => self.receive_kv(request, result),
            AdapterDelivery::ConnectionsListed(result) => self.apply_connection_list(result),
            AdapterDelivery::ConnectionOpened {
                generation,
                id,
                catalog,
            } => {
                if self.connect_loading == Some(generation) {
                    self.connect_loading = None;
                    self.connecting_connection_id = None;
                }
                #[cfg(any(target_os = "linux", target_os = "macos"))]
                let onboarding_connection =
                    crate::app::native_onboarding::take_sample_open(self, generation, &id);
                if generation != self.read_generation {
                    return;
                }
                match catalog {
                    Ok(catalog) => {
                        let switched = self.retire_previous_connection_tables(&id);
                        self.record_recent_connection(&id);
                        self.failed_connection_open = None;
                        self.close_navigator_value_search();
                        // The session opened: the live catalog is the truth, the
                        // workspace starts fresh and the first table opens
                        // through the same read path as every other one.
                        // E1: a new session is a new truth — the structure
                        // cache empties with it.
                        self.structures.clear();
                        self.connected_fk_actions = None;
                        // E2: the widgets' queries bind the connection —
                        // their bars reload with the new session.
                        self.widget_bars.clear();
                        self.native_legacy_report_runs.retire();
                        // E3: the new session's catalog walks start clean.
                        self.inbound_refs = None;
                        self.inbound_loading = None;
                        self.fk_error = None;
                        self.fk_breadcrumbs.clear();
                        self.collapsed.clear();
                        self.table_page = 0;
                        self.manual_table_sorts.clear();
                        self.table_freeze.clear_session();
                        self.table_field_filter.clear_session();
                        self.filter = None;
                        self.clear_structured_filters();
                        self.filter_column = 0;
                        self.filter_editor = TextEdit::new(String::new());
                        let kv = self
                            .visible_connections()
                            .into_iter()
                            .find(|profile| profile.id == id)
                            .and_then(|profile| {
                                datazen_ui_api::native_kv::native_kv_driver(&profile.engine)
                            });
                        let kv_request = self.bind_kv_workspace(kv, &id, generation);
                        let session_generation = self.kv_lease_generation().unwrap_or(generation);
                        self.query_database_picker_tab = None;
                        self.query_plan = None;
                        self.cancel_query_editor_input();
                        self.rebind_scoped_table_tabs(&id, generation, &catalog);
                        self.query_tool_reset_session();
                        self.query_completion_refresh_serial =
                            self.query_completion_refresh_serial.saturating_add(1);
                        self.query_completion_refresh = Default::default();
                        self.desktop_catalog = Some(catalog.clone());
                        self.desktop_connection = Some(id.clone());
                        self.navigator_value_search_session_generation = Some(session_generation);
                        crate::views::navigator::native_objects::attach(self, &catalog);
                        self.grid = DataGrid::new();
                        self.grid.set_editable(false);
                        self.table_read_error = None;
                        self.query_history.reset_context();
                        self.refresh_query_history_if_open();
                        let from_connections =
                            matches!(self.active, Section::Connections | Section::Home);
                        let from_history = from_connections || self.active == Section::SqlLibrary;
                        self.active = Section::Workspace;
                        if self.native_kv.is_some() {
                            self.tabs = Default::default();
                            self.hub.clear_session();
                            self.reset_query_editor_tabs();
                            self.query_database_targets.clear();
                            self.desktop_error = None;
                            if let Some(request) = kv_request {
                                self.dispatch_kv(request);
                            }
                            return;
                        }
                        #[cfg(any(target_os = "linux", target_os = "macos"))]
                        if let Some(prefill) = onboarding_connection.filter(|_| from_connections) {
                            if prefill {
                                crate::app::native_onboarding::prefill_sample(self, &id);
                            }
                            // Do not automatically preview any table or run a query.
                            return;
                        }
                        if self
                            .navigator_objects
                            .current(self)
                            .is_some_and(|owner| owner.document_reads)
                        {
                            // A document catalog belongs to its collection pane, not the SQL table preview.
                            return;
                        }
                        if switched {
                            self.show_connected_home();
                        }
                        if self.finish_history_row_open(generation, &id, from_history) {
                            return;
                        }
                        let first = catalog
                            .databases
                            .first()
                            .and_then(|database| database.schemas.first())
                            .and_then(|schema| schema.tables.first().cloned());
                        if self
                            .tabs
                            .selected()
                            .is_some_and(|tab| tab.kind == TabKind::Table)
                        {
                            self.sync_grid_to_selected_tab();
                        } else if let Some(table) = first {
                            self.show_table(&table);
                        }
                    }
                    Err(sentence) => {
                        self.finish_history_row_open(generation, &id, false);
                        self.reconcile_failed_kv_open(&id);
                        self.failed_connection_open =
                            (matches!(self.active, Section::Connections | Section::Home)
                                && self.desktop_connection.is_none())
                            .then(|| (id, sentence.clone()));
                        self.desktop_error = Some(sentence);
                    }
                }
            }
            AdapterDelivery::ValueSearched { generation, hits } => {
                if self.value_search_loading != Some(generation)
                    || generation != self.value_search_generation
                {
                    return;
                }
                self.value_search_loading = None;
                match hits {
                    Ok(hits) => {
                        self.value_search_hits = hits;
                        self.value_search_error = None;
                    }
                    Err(error) => {
                        self.value_search_hits.clear();
                        self.value_search_error = Some(error);
                    }
                }
            }
            AdapterDelivery::TableReadPreview { epoch, result } => {
                crate::data_grid::filter_sql::deliver(self, epoch, result);
            }
            AdapterDelivery::TablePage { generation, page } => {
                let page = page.map(|page| NativeTablePage {
                    applied_plan: None,
                    cell_copy_kinds: Vec::new(),
                    column_types: Vec::new(),
                    row_count: NativeTableRowCount::Exact(u64::from(page.total_rows)),
                    page,
                    bounded_offset: false,
                });
                if self.reject_untyped_time_display(generation) {
                    return;
                }
                if self.ignore_duplicate_time_display_read(generation) {
                    return;
                }
                self.deliver_table_page(generation, page);
            }
            AdapterDelivery::NativeTablePage { generation, page } => {
                if self.reject_untyped_time_display(generation) {
                    return;
                }
                if self.ignore_duplicate_time_display_read(generation) {
                    return;
                }
                // Only a newly accepted native raw page can seed the
                // dedicated button; stale/empty-probe outcomes are not seeds.
                self.install_table_page(generation, page, true);
            }
            AdapterDelivery::NativeTableTimeDisplay {
                generation,
                page,
                proof,
            } => {
                self.deliver_table_time_display(generation, page, proof);
            }
            AdapterDelivery::NativeTableTimeDisplayCommitted { ack, committed } => {
                self.commit_table_time_display(ack, committed);
            }
            AdapterDelivery::BoundTable {
                generation,
                target,
                result,
            } => {
                if !self.bound_structure_is_current(&target) {
                    return;
                }
                if let Some((waiting, owner, slot)) = &mut self.bound_table {
                    if *waiting == generation && *owner == target && slot.is_none() {
                        *slot = Some(result.clone());
                        self.deliver_table_page(generation, result);
                    }
                }
            }
            AdapterDelivery::BoundStructure {
                generation,
                target,
                result,
            } => {
                if crate::views::navigator::native_batch_export::single::receive_structure(
                    self, generation, &target, &result,
                ) {
                    return;
                }
                if !self.bound_structure_is_current(&target) {
                    return;
                }
                if let Some((waiting, owner, slot)) = &mut self.bound_structure {
                    if *waiting == generation && *owner == target && slot.is_none() {
                        *slot = Some(result);
                    }
                }
            }
            AdapterDelivery::StructureRead {
                generation,
                table,
                structure,
            } => {
                // E1: the answer lands only on the entry still waiting for
                // this generation — a newer read (a view switch, a reopen,
                // the DDL drafts' apply) replaced the entry and the late
                // answer drops on the floor.
                if !self
                    .structures
                    .get(&table)
                    .is_some_and(|entry| entry.generation == generation)
                {
                    return;
                }
                // Do not disturb the pending sidecar for a newer or other table.
                if self.connected_fk_actions.as_ref().is_some_and(|pending| {
                    pending.request.generation == generation
                        && pending.request.target.table == table
                }) {
                    let mut pending = self.connected_fk_actions.take().expect("matched above");
                    let actions = self
                        .desktop
                        .take_native_foreign_key_actions(&pending.request);
                    if self
                        .connected_fk_request(generation, &table)
                        .is_some_and(|(request, tab)| pending.matches(&request, tab))
                    {
                        if let (Ok(data), Some(actions)) = (&structure, actions) {
                            if paired_fk_actions(&data.foreign_keys, &actions) {
                                pending.rows = Some(actions);
                                self.connected_fk_actions = Some(pending);
                            }
                        }
                    }
                }
                let entry = self.structures.get_mut(&table).expect("checked above");
                entry.loading = false;
                match structure {
                    Ok(data) => {
                        entry.data = Some(data);
                        entry.error = None;
                    }
                    Err(error) => {
                        entry.data = None;
                        entry.error = Some(error);
                    }
                }
            }
            AdapterDelivery::NativeDashboardQueryRefreshed { request, result } => {
                self.deliver_dashboard_query_refresh(request, result);
            }
            AdapterDelivery::NativeLegacyDashboardReportRan { request, result } => {
                crate::views::dashboard::native_legacy_report::deliver(self, request, result);
            }
            AdapterDelivery::WidgetBarsRead {
                generation,
                id,
                bars,
            } => {
                // E2: the answer lands only on the entry still waiting for
                // this generation — a newer request (a reopen, a save, the
                // refresh button) replaced the entry and the late answer
                // drops.
                let Some(entry) = self.widget_bars.get_mut(&id) else {
                    return;
                };
                if entry.generation != generation {
                    return;
                }
                entry.loading = false;
                match bars {
                    Ok(bars) => {
                        entry.bars = Some(bars);
                        entry.error = None;
                    }
                    Err(error) => {
                        entry.bars = None;
                        entry.error = Some(error);
                    }
                }
            }
            AdapterDelivery::InboundRefsRead {
                generation,
                table,
                refs,
            } => {
                // E3: the scan's answer lands on the current generation and
                // the loaded table only — a newer ask replaced the request,
                // and a table the grid has moved past keeps its list to
                // itself.
                if self.inbound_loading == Some(generation) {
                    self.inbound_loading = None;
                }
                if generation != self.inbound_generation || table != self.grid.table_label() {
                    return;
                }
                match refs {
                    Ok(refs) => {
                        self.inbound_refs = Some(refs);
                        self.fk_error = None;
                    }
                    Err(error) => {
                        self.inbound_refs = None;
                        self.fk_error = Some(error);
                    }
                }
            }
            AdapterDelivery::CellPreviewRead { nonce, result } => {
                self.deliver_cell_preview(nonce, result);
            }
            AdapterDelivery::NativeTableTransaction {
                generation,
                snapshot,
            } => {
                self.deliver_native_table_transaction(generation, snapshot);
            }
            AdapterDelivery::CommitCount { generation, count } => {
                self.finish_reviewed_commit(generation, &count);
                if self.commit_loading == Some(generation) {
                    self.commit_loading = None;
                }
                if self.settle_draft_commit(generation, &count) {
                    return;
                }
                if generation == self.read_generation {
                    self.table_commit_error = count.as_ref().err().cloned();
                }
                if generation != self.read_generation || count.is_err() {
                    if count.is_err()
                        && matches!(
                            self.native_table_transactions.state,
                            datazen_ui_api::native_table_transaction::State::Active
                                | datazen_ui_api::native_table_transaction::State::Aborted
                        )
                    {
                        if let Some(table) = self
                            .tabs
                            .selected()
                            .filter(|tab| tab.kind == TabKind::Table)
                            .map(|tab| tab.title.clone())
                        {
                            self.request_native_table_transaction(
                                &table,
                                datazen_ui_api::native_table_transaction::Operation::Refresh,
                            );
                        }
                    }
                    return;
                }
                self.reload_settled_table();
            }
            AdapterDelivery::QueryHistoryRead { generation, result } => {
                if !self.uses_toolbar_history_search() {
                    self.query_history.deliver(generation, result);
                }
            }
            AdapterDelivery::ToolbarQueryHistorySearched { generation, result } => {
                self.deliver_toolbar_history_search(generation, result);
            }
            AdapterDelivery::ToolbarHistoryClear { epoch, result } => {
                self.deliver_toolbar_history_clear(epoch, result);
            }
            AdapterDelivery::ToolbarFavoritesRead { generation, result } => {
                crate::views::workspace::query_favorite_ui::deliver(self, generation, result);
            }
            AdapterDelivery::GlobalQueryHistoryRead { epoch, result } => {
                self.deliver_global_query_history(epoch, result);
            }
            AdapterDelivery::QueryTerminal { generation } => {
                self.finish_running_query(generation, true);
            }
            AdapterDelivery::QueryStopRejected { generation } => {
                self.note_query_stop_rejected(generation);
            }
            AdapterDelivery::QueryExplained { generation, result } => {
                self.finish_running_query(generation, false);
                if self.query_loading == Some(generation) {
                    self.query_loading = None;
                }
                if let Some(plan) = self.query_plan.as_mut().filter(|plan| {
                    plan.generation == generation && self.query_generation == generation
                }) {
                    plan.outcome =
                        Some(result.map_err(|_| "The query plan could not be prepared.".into()));
                }
            }
            AdapterDelivery::QueryScriptPages { generation, pages } => {
                self.deliver_to_query_editor(generation, |state| {
                    state.deliver_query_script(generation, pages)
                });
                self.refresh_query_history_if_open();
            }
            AdapterDelivery::HistoryRowDeleted { request, result } => {
                self.finish_history_row_delete(request, result)
            }
            AdapterDelivery::HistorySqlSaved { export_id, result } => {
                self.finish_global_history_export(export_id, result);
            }
            AdapterDelivery::WorkflowCsvSaved { export_id, result } => {
                self.finish_workflow_csv(export_id, result);
            }
            AdapterDelivery::NativeQueryEditsCommitted { result_id, outcome } => {
                crate::views::result_workspace::live_write::delivered(self, result_id, outcome);
            }
            AdapterDelivery::NativeTunnelProbeFinished { epoch, result } => {
                self.finish_native_tunnel_probe(epoch, result);
            }
            AdapterDelivery::NativeChartSaved { owner, result } => match owner {
                datazen_ui_api::NativeChartExportOwner::Query(id) => {
                    crate::views::result_workspace::live_chart::finish_export(self, id, result)
                }
                datazen_ui_api::NativeChartExportOwner::Workflow(id) => {
                    crate::views::result_chart::finish_export(self, id, result)
                }
            },
            AdapterDelivery::PublishedQueryArtifactSaved { result_id, result } => {
                crate::views::workspace::published_query_export::finish(self, result_id, result);
            }
            AdapterDelivery::NativeQueryExportSaved { result_id, result } => {
                crate::views::workspace::native_query_export::finish(self, result_id, result);
            }
            AdapterDelivery::QueryPage {
                generation,
                page,
                execution_stats,
                artifact,
                published,
                native_block_reason,
            } => {
                let aborted_transaction = page.as_ref().err().and_then(|error| {
                    let aborted_error =
                        datazen_ui_api::is_aborted_transaction_error(Some(error.as_str()));
                    let query = self
                        .native_query
                        .as_ref()
                        .filter(|query| query.generation == generation)?;
                    let editor_tab = query.editor_tab();
                    let target = self
                        .query_database_targets
                        .get(&editor_tab)
                        .cloned()
                        .or_else(|| {
                            self.desktop
                                .native_query_database_context()
                                .map(|context| context.current)
                        })?;
                    let transaction_open = self
                        .desktop
                        .native_query_transaction_open(editor_tab, &target);
                    if !aborted_error && !transaction_open {
                        return None;
                    }
                    Some((editor_tab, target, error.clone()))
                });
                self.finish_running_query(generation, false);
                if self.query_loading == Some(generation) {
                    self.query_loading = None;
                }
                // Never stage the modal inside generic parked-result dispatch.
                self.stage_query_read_only_receipt(
                    generation,
                    if page.is_err() {
                        native_block_reason
                    } else {
                        None
                    },
                );
                self.deliver_to_query_editor(generation, |state| match page {
                    Ok(page) => {
                        state.deliver_query_result_with_stats(generation, page, execution_stats);
                        if state.query_generation == generation {
                            if let Some(tab) = state
                                .query_result_tabs
                                .iter_mut()
                                .find(|tab| tab.generation == Some(generation))
                            {
                                tab.artifact = artifact;
                                tab.published_results = published;
                            }
                        }
                    }
                    Err(error) => {
                        state.deliver_query_failure(generation, &error);
                        if state.query_generation == generation {
                            if let Some(tab) = state
                                .query_result_tabs
                                .iter_mut()
                                .find(|tab| tab.generation == Some(generation))
                            {
                                tab.published_results = published;
                            }
                        }
                    }
                });
                self.refresh_query_history_if_open();
                if self.query_generation == generation {
                    if let Some((editor_tab, target, detail)) = aborted_transaction {
                        let detail = query_error_display::detail_for_display(&detail).to_owned();
                        self.stage_native_aborted_transaction(editor_tab, target, detail);
                    }
                }
            }
            AdapterDelivery::NativeWorkflowRun {
                generation,
                results,
            } => {
                if self.workflow_loading == Some(generation) {
                    self.workflow_loading = None;
                }
                if generation != self.workflow_generation {
                    return;
                }
                match results {
                    Ok(result) => self.set_native_workflow_report(result),
                    Err(error) => {
                        self.clear_workflow_results();
                        self.workflow_operation_error = Some(error);
                    }
                }
            }
            AdapterDelivery::WorkflowRun {
                generation,
                results,
            } => {
                if self.workflow_loading == Some(generation) {
                    self.workflow_loading = None;
                }
                if generation != self.workflow_generation {
                    return;
                }
                // T019: the lite report and the execution-result panel's
                // projection of it land together.
                match results {
                    Ok(results) => self.set_workflow_results(results),
                    Err(_) => self.clear_workflow_results(),
                }
            }
        }
    }

    /// Any tab event lands in the workspace: the selected tab decides what the
    /// workspace shows, so the tab strip and its content stay on one page.
    pub fn sync_grid_to_selected_tab(&mut self) {
        self.hub.visit(self.tabs.selected().map(|tab| tab.id));
        self.park_table_draft();
        self.retire_table_time_display_route();
        self.table_page_size_picker = None;
        self.table_page_size_retry = None;
        if let Some((owner, read, _)) = self.table_page_size_read.as_ref() {
            if self.tabs.selected().map(|selected| selected.id) != Some(owner.tab) {
                let read = *read;
                self.next_read_generation();
                if self.table_loading == Some(read) {
                    self.table_loading = None;
                }
            }
        }
        self.connected_fk_actions = None;
        self.bound_structure = None;
        self.bound_table = None;
        if self.selected_bound_table().is_some()
            && !self
                .table_view
                .supported_by_bound_table(self.selected_bound_view())
        {
            self.table_view = crate::types::TableView::Data;
        }
        // The live grid belongs to the displaced tab, even if its table has
        // the same display name. A new tab owns no rows until its read lands.
        if self.table_loading.take().is_some() {
            self.next_read_generation();
        }
        self.table_read_error = None;
        self.grid = DataGrid::new();
        self.grid.set_editable(false);
        self.table_detail.dismiss();
        self.table_freeze.dismiss();
        self.table_field_filter.dismiss();
        if self.result_find_owner.is_some() && !self.native_result_find_open() {
            self.reset_native_result_find();
        }
        self.sync_query_editor_to_selected_tab();
        self.sql.clear_catalog_completion();
        self.active = Section::Workspace;
        self.sync_er_to_selected_tab();
        self.table_page = 0;
        self.filter = None;
        self.clear_structured_filters();
        self.filter_column = 0;
        self.filter_editor = TextEdit::new(String::new());
        let selected = self
            .tabs
            .selected()
            .map(|tab| (tab.kind, tab.title.clone()));
        match selected {
            Some((TabKind::Table, title)) => {
                if self.selected_bound_table().is_some() {
                    self.begin_structure_read(&title);
                }
                if !self.restore_table_draft() {
                    self.show_table(&title);
                }
            }
            Some((TabKind::Query | TabKind::Object, _)) | None => {}
        }
    }
    pub fn close_tab(&mut self, id: u32) -> bool {
        if self.maybe_confirm_tab_close(id, None) {
            return false;
        }
        self.close_tab_now(id)
    }

    pub(crate) fn close_tab_with_return_focus(&mut self, id: u32, opener: String) {
        if !self.maybe_confirm_tab_close(id, Some(opener)) {
            self.close_tab_now(id);
        }
    }

    pub(crate) fn close_tab_now(&mut self, id: u32) -> bool {
        if self.database_er_tab_id() == Some(id) {
            return self.close_database_er_tab(id);
        }
        let previous = self.tabs.selected().map(|tab| tab.id);
        let was_query = self
            .tabs
            .tabs()
            .iter()
            .any(|tab| tab.id == id && tab.kind == TabKind::Query);
        self.record_closed_tab(id);
        if !self.tabs.close(id) {
            return false;
        }
        if self.create_table.tab == Some(id) {
            self.create_table = Default::default();
        }
        crate::views::navigator::native_objects::close_tab(self, id);
        crate::views::navigator::native_monitor::close_tab(self, id);
        self.table_drafts.forget(id);
        self.bound_table_tabs.remove(&id);
        self.er_open_menu.forget_tab(id);
        self.bound_value_filters.remove(&id);
        self.manual_table_sorts.remove(&id);
        self.table_page_sizes.remove(&id);
        self.table_freeze.drop_tab(id);
        self.table_field_filter.drop_tab(id);
        self.discard_query_editor_tab(id);
        self.query_database_targets.remove(&id);
        if was_query {
            self.query_tool_destroyed_tab(id);
        }
        self.desktop.retire_native_query_transaction(id);
        if self
            .query_plan
            .as_ref()
            .is_some_and(|plan| plan.tab_id == id)
        {
            self.query_plan = None;
        }
        if self.query_database_picker_tab == Some(id) {
            self.query_database_picker_tab = None;
        }
        if self.tabs.selected().map(|tab| tab.id) != previous {
            self.sync_grid_to_selected_tab();
        }
        true
    }
    pub fn commit_grid_edit(&mut self) {
        if !self.grid.is_editable() {
            return;
        }
        let (row, col) = self.grid.focus();
        let column = self.grid.column_name(col).map(str::to_owned);
        self.grid.commit_edit();
        if let Some(column) = column {
            let value = self.grid.cell(row, col);
            let _ = self.workspace.stage_cell(row, &column, value);
        }
    }
}

#[cfg(test)]
mod bound_structure_tests {
    use super::*;
    use datazen_ui_api::{
        Catalog, DatabaseNode, NativeStructureTarget, SchemaNode, TableStructure,
    };

    #[test]
    fn old_loading_or_error_is_discarded_when_a_tab_changes() {
        let mut state = AppState::default();
        state.workspace.connect("local").unwrap();
        let table = state.open_table_tab("customers").unwrap();
        assert!(state.grid.has_page());
        let old_read = state.read_generation;

        state.table_loading = Some(old_read);
        state.table_read_error = Some("Old table error".into());
        state.open_query_tab("Independent query").unwrap();
        assert!(state.table_loading.is_none());
        assert!(state.table_read_error.is_none());
        assert!(!state.grid.has_page());

        state.deliver_host_job(AdapterDelivery::TablePage {
            generation: old_read,
            page: Err("Late table failure".into()),
        });
        assert!(state.table_read_error.is_none());
        assert!(!state.grid.has_page());

        assert!(state.select_tab(table));
        assert!(state.grid.has_page());
        assert_eq!(state.grid.table_label(), "customers");
    }

    #[test]
    fn bound_tab_reload_and_structure_never_fall_back_to_bare_jobs() {
        use datazen_ui_api::{
            ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
        };
        use std::{cell::RefCell, rc::Rc};

        struct Capture(Rc<RefCell<Vec<AdapterJob>>>);
        impl DesktopAdapter for Capture {
            fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
                Ok(vec![])
            }
            fn read_table_page(
                &mut self,
                _: &str,
                _: u32,
                _: u32,
                _: Option<&ColumnSort>,
                _: Option<&ColumnFilter>,
            ) -> Result<TablePage, String> {
                panic!("bound tab attempted bare synchronous read")
            }
            fn commit_cells(
                &mut self,
                _: &str,
                _: &[(u32, String, String)],
            ) -> Result<u32, String> {
                panic!("fixture is read only")
            }
            fn begin_job(&mut self, job: AdapterJob) -> bool {
                assert!(matches!(
                    &job,
                    AdapterJob::ReadBoundTable { .. } | AdapterJob::ReadBoundStructure { .. }
                ));
                self.0.borrow_mut().push(job);
                true
            }
        }

        let mut state = AppState::default();
        let capture = Rc::new(RefCell::new(Vec::new()));
        state.desktop = Box::new(Capture(capture.clone()));
        state.active = Section::Workspace;
        state.desktop_connection = Some("real".into());
        state.navigator_value_search_session_generation = Some(11);
        state.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "fixture".into(),
                schemas: vec![SchemaNode {
                    name: "fixture".into(),
                    tables: vec!["shared".into()],
                    views: vec![],
                }],
            }],
        });
        let target = NativeStructureTarget {
            connection: "real".into(),
            session: 11,
            database: "fixture".into(),
            schema: "fixture".into(),
            table: "shared".into(),
        };
        let id = state.open_bound_table_tab(target.clone()).unwrap();
        assert_eq!(state.tabs.selected().unwrap().id, id);
        state.table_page = 2;
        state.filter = Some(ColumnFilter {
            column: "note".into(),
            contains: "synthetic".into(),
        });
        state.reload_table_page();
        let jobs = capture.borrow();
        assert!(
            matches!(&jobs[0], AdapterJob::ReadBoundStructure { target: owner, .. } if owner == &target)
        );
        assert!(
            matches!(&jobs[1], AdapterJob::ReadBoundTable { target: owner, page: 0, .. } if owner == &target)
        );
        assert!(
            matches!(&jobs[2], AdapterJob::ReadBoundTable { target: owner, page: 2, filter: Some(filter), .. }
            if owner == &target && filter.contains == "synthetic")
        );
        drop(jobs);
        state.navigator_value_search_session_generation = Some(12);
        state.reload_table_page();
        assert_eq!(capture.borrow().len(), 3);
        assert!(!state.grid.is_editable());
        assert!(state.table_read_error.is_some());
    }

    #[test]
    fn bound_delivery_keeps_only_the_latest_selected_session() {
        let mut state = AppState::default();
        state.active = Section::Workspace;
        state.desktop_connection = Some("second".into());
        state.navigator_value_search_session_generation = Some(2);
        state.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "fixture".into(),
                schemas: vec![SchemaNode {
                    name: "fixture".into(),
                    tables: vec!["shared".into()],
                    views: vec![],
                }],
            }],
        });
        let tab = state.tabs.open(TabKind::Table, "shared").unwrap();
        let target = NativeStructureTarget {
            connection: "second".into(),
            session: 2,
            database: "fixture".into(),
            schema: "fixture".into(),
            table: "shared".into(),
        };
        let old = NativeStructureTarget {
            connection: "first".into(),
            session: 1,
            ..target.clone()
        };
        state.bound_table_tabs.insert(tab, target.clone());
        state.bound_structure = Some((8, target.clone(), None));
        let delivery = |generation, target, sql: &str| AdapterDelivery::BoundStructure {
            generation,
            target,
            result: Ok(TableStructure {
                ddl: sql.into(),
                ..Default::default()
            }),
        };
        state.deliver_host_job(delivery(8, old, "wrong connection"));
        state.deliver_host_job(delivery(7, target.clone(), "wrong generation"));
        assert!(state.bound_structure.as_ref().unwrap().2.is_none());
        state.deliver_host_job(delivery(8, target.clone(), "exact"));
        state.deliver_host_job(delivery(8, target, "duplicate"));
        assert_eq!(
            state.bound_structure.unwrap().2.unwrap().unwrap().ddl,
            "exact"
        );
        assert!(state.structures.is_empty());
    }
}

#[cfg(test)]
mod ordinary_data_page_size_tests {
    use super::*;
    use datazen_ui_api::{DatabaseNode, SchemaNode};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn owns_only_exact_tab_session_and_drops_old_a_delivery_when_b_opens() {
        struct Capture(Rc<RefCell<Vec<AdapterJob>>>);
        impl DesktopAdapter for Capture {
            fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
                Ok(vec![])
            }
            fn read_table_page(
                &mut self,
                _: &str,
                _: u32,
                _: u32,
                _: Option<&ColumnSort>,
                _: Option<&ColumnFilter>,
            ) -> Result<TablePage, String> {
                panic!("expected queued read")
            }
            fn commit_cells(
                &mut self,
                _: &str,
                _: &[(u32, String, String)],
            ) -> Result<u32, String> {
                panic!("no mutations")
            }
            fn begin_job(&mut self, job: AdapterJob) -> bool {
                self.0.borrow_mut().push(job);
                true
            }
        }
        let mut state = AppState::default();
        let jobs = Rc::new(RefCell::new(Vec::new()));
        state.desktop = Box::new(Capture(jobs.clone()));
        state.active = Section::Workspace;
        state.desktop_connection = Some("test".into());
        state.navigator_value_search_session_generation = Some(7);
        state.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "main".into(),
                schemas: vec![SchemaNode {
                    name: "main".into(),
                    tables: vec!["a".into(), "b".into()],
                    views: vec![],
                }],
            }],
        });
        let a = state.tabs.open(TabKind::Table, "a").unwrap();
        state.table_view = TableView::Data;
        let default = state.table_page_size();
        let size = if default == 50 { 100 } else { 50 };
        state.table_page = 1;
        state.grid.load_page(&TablePage {
            table: "a".into(),
            columns: vec!["id".into()],
            rows: vec![vec!["42".into()]],
            page: 1,
            page_size: default,
            total_rows: 200,
            sort: None,
            filter: None,
            primary_key: vec![],
            read_only: Some("fixture".into()),
        });
        state.filter = Some(ColumnFilter {
            column: "id".into(),
            contains: "4".into(),
        });
        let read = state.read_generation;
        state.choose_table_page_size(a, 6, read, size);
        assert!(jobs.borrow().is_empty());
        state.choose_table_page_size(a, 7, read, size);
        let old = state.read_generation;
        assert_eq!(state.table_page, 0);
        assert_eq!(state.table_page_size(), default);
        assert!(
            matches!(&jobs.borrow()[0], AdapterJob::ReadTable { table, page: 0, page_size,
            filter: Some(filter), .. } if table == "a" && *page_size == size && filter.contains == "4")
        );
        assert!(!state.grid.is_editable());
        assert!(state.table_page_size_retry_owner().is_none());
        state.deliver_table_page(old, Err("temporary fixture read failure".into()));
        let (retry, retry_read) = state.table_page_size_retry_owner().unwrap();
        state.retry_table_page_size(&retry, retry_read);
        let retry_in_flight = state.read_generation;
        assert!(
            matches!(&jobs.borrow()[1], AdapterJob::ReadTable { table, page: 0, page_size,
            filter: Some(filter), .. } if table == "a" && *page_size == size && filter.contains == "4")
        );
        state.tabs.open(TabKind::Table, "b").unwrap();
        state.sync_grid_to_selected_tab();
        assert!(matches!(&jobs.borrow()[2],
            AdapterJob::ReadTable { table, page_size, .. } if table == "b" && *page_size == default));
        state.deliver_table_page(retry_in_flight, Err("late a".into()));
        state.retry_table_page_size(&retry, retry_read);
        assert!(state.table_read_error.is_none());
        assert!(state.select_tab(a));
        assert_eq!(state.effective_table_page_size("a"), size);
        state.desktop_catalog.as_mut().unwrap().databases[0].schemas[0].name = "renamed".into();
        assert_eq!(state.effective_table_page_size("a"), default);
        state.desktop_catalog.as_mut().unwrap().databases[0].schemas[0].name = "main".into();
        state.navigator_value_search_session_generation = Some(8);
        assert_eq!(state.effective_table_page_size("a"), default);
    }
}

#[cfg(test)]
mod connected_fk_actions_tests {
    use super::*;
    use datazen_ui_api::{
        native_navigator_objects::Attachment, Catalog, ColumnFilter, ColumnSort, ConnectionProfile,
        DatabaseNode, DesktopAdapter, ForeignKeySpec, NativeForeignKeyActions,
        NativeForeignKeyActionsRequest, SchemaNode, TablePage, TableStructure,
    };
    use std::{cell::RefCell, rc::Rc};

    type Receipt =
        Rc<RefCell<Option<(NativeForeignKeyActionsRequest, Vec<NativeForeignKeyActions>)>>>;

    struct Port {
        attachment: Rc<RefCell<Attachment>>,
        receipt: Receipt,
    }

    impl DesktopAdapter for Port {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("unexpected read")
        }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("FK actions are read only")
        }
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            assert!(matches!(job, AdapterJob::ReadStructure { .. }));
            true
        }
        fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
            Some(self.attachment.borrow().clone())
        }
        fn take_native_foreign_key_actions(
            &mut self,
            expected: &NativeForeignKeyActionsRequest,
        ) -> Option<Vec<NativeForeignKeyActions>> {
            let (scope, actions) = self.receipt.borrow_mut().take()?;
            (scope == *expected).then_some(actions)
        }
    }

    #[test]
    fn ordinary_generation_delivery_pairs_only_real_same_attachment_fk_actions() {
        let attachment = Rc::new(RefCell::new(Attachment {
            connection: "fixture".into(),
            generation: 4,
            attachment_token: "old".into(),
            engine: "sqlite".into(),
            quote_char: '"',
            default_database: Some("main".into()),
            object_kinds: vec![],
            object_databases: vec![],
            database_counts: false,
            relation_reads: true,
            batch_export: false,
            sqlite_csv_import: false,
            server_status: false,
            process_list: false,
            terminate_process: false,
            privileges: false,
            grant_options: Vec::new(),
            revoke_table_privilege: false,
            drop_privilege_role: false,
            document_reads: false,
            document_writes: false,
        }));
        let receipt = Receipt::default();
        let mut state = AppState::default();
        state.desktop = Box::new(Port {
            attachment: attachment.clone(),
            receipt: receipt.clone(),
        });
        state.active = Section::Workspace;
        state.table_view = crate::types::TableView::ForeignKeys;
        state.desktop_connection = Some("fixture".into());
        state.navigator_value_search_session_generation = Some(4);
        state.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "main".into(),
                schemas: vec![SchemaNode {
                    name: "main".into(),
                    tables: vec!["child".into()],
                    views: vec![],
                }],
            }],
        });
        state.tabs.open(TabKind::Table, "child").unwrap();
        state.grid.load_page(&TablePage {
            table: "child".into(),
            columns: vec!["foo".into()],
            rows: vec![],
            page: 0,
            page_size: 25,
            total_rows: 0,
            sort: None,
            filter: None,
            primary_key: vec![],
            read_only: None,
        });
        let key = ForeignKeySpec {
            name: "relation".into(),
            columns: vec!["z".into(), "a".into()],
            target_table: "parent".into(),
            target_columns: vec!["b".into(), "c".into()],
        };
        let action = NativeForeignKeyActions {
            key: key.clone(),
            on_update: Some("CASCADE".into()),
            on_delete: Some("SET NULL".into()),
        };
        let deliver = |state: &mut AppState, generation| {
            state.deliver_host_job(AdapterDelivery::StructureRead {
                generation,
                table: "child".into(),
                structure: Ok(TableStructure {
                    foreign_keys: vec![key.clone()],
                    ..Default::default()
                }),
            })
        };
        state.begin_structure_read("child");
        let old = state.connected_fk_actions.as_ref().unwrap().request.clone();
        state.begin_structure_read("child");
        let current = state.connected_fk_actions.as_ref().unwrap().request.clone();
        assert_ne!(old.generation, current.generation);
        *receipt.borrow_mut() = Some((current.clone(), vec![action.clone()]));
        deliver(&mut state, current.generation);
        deliver(&mut state, old.generation);
        assert_eq!(
            state.connected_fk_actions_for("child").unwrap(),
            [action.clone()]
        );
        state.begin_structure_read("child");
        let missing = state
            .connected_fk_actions
            .as_ref()
            .unwrap()
            .request
            .generation;
        deliver(&mut state, missing);
        assert!(state.connected_fk_actions_for("child").is_none());
        state.begin_structure_read("child");
        let old_token = state.connected_fk_actions.as_ref().unwrap().request.clone();
        attachment.borrow_mut().attachment_token = "new".into();
        *receipt.borrow_mut() = Some((old_token.clone(), vec![action.clone()]));
        deliver(&mut state, old_token.generation);
        assert!(state.connected_fk_actions_for("child").is_none());
        let mut wrong = action.clone();
        wrong.key.target_columns.reverse();
        assert!(!paired_fk_actions(std::slice::from_ref(&key), &[wrong]));
        assert!(!paired_fk_actions(
            &[key.clone(), key],
            &[action.clone(), action]
        ));
        state.desktop_catalog.as_mut().unwrap().databases[0]
            .schemas
            .push(SchemaNode {
                name: "conflicting".into(),
                tables: vec!["child".into()],
                views: vec![],
            });
        state.begin_structure_read("child");
        assert!(state.connected_fk_actions.is_none());
    }
}
