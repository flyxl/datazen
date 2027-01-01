//! Page loading, sorting, filters and staged cell edits for the selected table.
use super::{TableNextProbe, TablePageSizeOwner};
use crate::data_grid::DataGrid;
use crate::state_def::AppState;
use crate::support::catalog::TableMatch;
use crate::types::{Section, TableView};
use datazen_ui_api::WorkspaceApi;
use datazen_ui_api::{
    AdapterJob, ColumnFilter, ColumnSort, NativeTablePage, NativeTableRowCount,
    DESKTOP_NOT_IMPLEMENTED,
};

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
        let Some(tab) = self.tabs.selected_table() else {
            return false;
        };
        if (self.grid.has_page() && self.grid.table_label() != tab.title)
            || (!self.grid.has_page() && self.table_read_error.is_none())
        {
            return false;
        }
        self.current_desktop_profile().is_some()
    }

    /// Resolve an ordinary table in the live catalog, not in retained grid rows.
    pub(super) fn table_page_size_owner(&self, title: &str) -> Option<TablePageSizeOwner> {
        if self.connect_loading.is_some() || self.native_kv.is_some() {
            return None;
        }
        let tab = self.tabs.selected_table()?;
        if tab.title != title {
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
        let (database, schema) =
            TableMatch::OneSchema.locate(self.desktop_catalog.as_ref()?, title)?;
        Some(TablePageSizeOwner {
            tab: tab.id,
            connection: self.desktop_connection.clone()?,
            session: self.navigator_value_search_session_generation?,
            database: database.into(),
            schema: schema.into(),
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

    /// Keep the rendered control, its toggle, and late selection events in sync.
    pub(crate) fn table_page_size_editable(&self) -> bool {
        self.table_loading.is_none()
            && self.commit_loading.is_none()
            && !self.grid.is_editing()
            && self.grid.dirty_cells() == 0
    }

    pub(crate) fn choose_table_page_size(&mut self, tab: u32, session: u32, read: u32, size: u32) {
        if !crate::constants::PAGE_SIZE_OPTIONS.contains(&size)
            || self.active != Section::Workspace
            || self.table_view != TableView::Data
            || self.read_generation != read
            || self.table_read_error.is_some()
            || !self.table_page_size_editable()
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
            if title == owner.table && self.begin_catalog_for_unbound_tab(&owner) {
                return true;
            }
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
            self.table_read_error =
                Some(crate::i18n::with_language(self.builtin_language(), || {
                    crate::i18n::t("dataTable.filtersNeedLiveTable").into()
                }));
            return false;
        }
        // A real synchronous adapter remains supported. Only explicit demo
        // state may read from the in-memory tables if that adapter declines.
        let demo = self.demo_fallback_allowed();
        let page = self.table_page;
        let filter = self.filter.as_ref();
        let read = self
            .desktop
            .read_table_page(title, page, page_size, sort.as_ref(), filter)
            .or_else(|error| {
                if demo {
                    self.workspace.open_table(title, page, page_size, sort.as_ref(), filter)
                } else {
                    Err(error)
                }
            });
        match read {
            Ok(page) => {
                self.table_loading = None;
                self.table_read_error = None;
                self.table_page = page.page;
                let editable = page.read_only.is_none();
                self.grid.load_page_owned(page);
                self.grid.set_editable(editable);
                self.apply_table_column_widths();
                crate::data_grid::field_filter::restore_after_read(self);
                self.active = Section::Workspace;
                true
            }
            Err(error) => {
                if !demo {
                    self.table_loading = None;
                    if self.grid.table_label() != title {
                        self.table_commit_error = None;
                        self.grid = DataGrid::new();
                    }
                    self.grid.set_editable(false);
                    self.table_read_error = Some(if error == DESKTOP_NOT_IMPLEMENTED {
                        "The table page could not be loaded.".into()
                    } else {
                        error
                    });
                }
                false
            }
        }
    }

    pub(super) fn deliver_table_page(
        &mut self,
        generation: u32,
        page: Result<NativeTablePage, String>,
    ) {
        self.install_table_page(generation, page, false);
    }

    pub(super) fn install_table_page(
        &mut self,
        generation: u32,
        page: Result<NativeTablePage, String>,
        capture_time_display_seed: bool,
    ) {
        if let Some((owner, read, size)) = self
            .table_page_size_read
            .take_if(|(_, read, _)| *read == generation)
        {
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
                let editable = read.page.read_only.is_none();
                self.invalidate_time_display_seed();
                if capture_time_display_seed {
                    self.capture_accepted_time_display_raw(generation, &read);
                }
                self.grid.load_table_page_with_column_sizing_owned(read);
                crate::data_grid::filter_sql::bind_delivery(self);
                self.grid.set_editable(editable);
                if editable {
                    let table = self.grid.table_label().to_owned();
                    self.request_native_table_transaction(
                        &table,
                        datazen_ui_api::native_table_transaction::Operation::Refresh,
                    );
                }
                self.apply_table_column_widths();
                crate::data_grid::field_filter::restore_after_read(self);
            }
            Err(error) => {
                if let Some(probe) = self.table_next_probe.take() {
                    if !probe.exhausted && probe.still_scoped(self) {
                        self.table_page = probe.from;
                    }
                }
                self.grid.set_editable(false);
                self.table_read_error = Some(error);
                if let Some(table) = self.tabs.selected_table().map(|tab| tab.title.clone()) {
                    self.request_native_table_transaction(
                        &table,
                        datazen_ui_api::native_table_transaction::Operation::Refresh,
                    );
                }
            }
        }
    }

    /// Reopen the selected table tab at the current page, sort and filter.
    /// A retained tab may request its database once, but never its table rows
    /// before the current catalog verifies that exact relation again.
    fn begin_catalog_for_unbound_tab(
        &mut self,
        owner: &datazen_ui_api::NativeStructureTarget,
    ) -> bool {
        use super::catalog_deferred::DeferredDatabase;
        if self.navigator_value_search_session_generation == Some(owner.session)
            || self.connect_loading.is_some()
        {
            return false;
        }
        let waiting = match self.database_catalog_status(&owner.connection, &owner.database) {
            Some(DeferredDatabase::Loading) => true,
            Some(DeferredDatabase::Unloaded | DeferredDatabase::Failed(_)) => {
                self.begin_database_catalog_view(&owner.connection, &owner.database)
            }
            None => false,
        };
        if waiting {
            self.grid = DataGrid::new();
            self.grid.set_editable(false);
            self.table_read_error = None;
            self.table_loading = Some(self.next_read_generation());
        }
        waiting
    }

    pub fn reload_table_page(&mut self) {
        if let Some(tab) = self.tabs.selected_table() {
            self.show_table(&tab.title.clone());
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
                    && self
                        .tabs
                        .selected_table()
                        .is_some_and(|tab| tab.title == self.grid.table_label())))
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
    pub(crate) fn can_prev_table_page(&self) -> bool {
        !self.table_page_size_change_in_flight() && self.grid.has_page() && self.grid.page() > 0
    }

    pub fn prev_table_page(&mut self) {
        if !self.can_prev_table_page() {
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
            .selected_table()
            .filter(|tab| tab.title == title)
            .and_then(|tab| self.manual_table_sorts.get(&tab.id))
    }

    pub(crate) fn set_selected_table_manual_sort(&mut self, sort: Option<ColumnSort>) {
        let Some(id) = self.tabs.selected_table().map(|tab| tab.id) else {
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
            && self
                .tabs
                .selected_table()
                .is_some_and(|tab| tab.title == self.grid.table_label())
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
        if self.grid.has_typed_page_edits() {
            self.table_commit_error = Some("The copied changes require the current typed table page. Could not start that commit.".into());
            return;
        }
        // The synchronous port gets one real batch. A missing port may
        // use staged memory edits only in demo; any hosted failure stays dirty.
        if self.grid.has_nullable_edits() || self.grid.has_binary_edits() {
            return;
        }
        let table = self.grid.table_label().to_owned();
        let edits = self.grid.staged_edits();
        let committed = match self.desktop.commit_cells(&table, &edits) {
            Err(error) if error == DESKTOP_NOT_IMPLEMENTED => {
                if self.demo_fallback_allowed() {
                    self.workspace.commit_staged()
                } else {
                    Err("The table write could not be started.".into())
                }
            }
            committed => committed,
        };
        match committed {
            Ok(_) => {
                self.table_commit_error = None;
                self.reload_settled_table();
            }
            Err(error) => self.table_commit_error = Some(error),
        }
    }

    /// Drop every staged edit and reload the page back to the stored values.
    pub fn rollback_staged_edits(&mut self) {
        self.table_commit_error = None;
        if self.demo_fallback_allowed() {
            self.workspace.rollback_staged();
        }
        self.reload_settled_table();
    }

    pub fn commit_grid_edit(&mut self) {
        if !self.grid.is_editable() {
            return;
        }
        let (row, col) = self.grid.focus();
        self.grid.commit_edit();
        if self.demo_fallback_allowed() {
            if let Some(column) = self.grid.column_name(col) {
                let _ = self.workspace.stage_cell(row, column, self.grid.cell(row, col));
            }
        }
    }
}

#[cfg(test)]
mod tests;
