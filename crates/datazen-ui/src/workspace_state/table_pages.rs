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
            || self.connection.native_kv.is_some()
            || self.schema.er_schema.is_some()
            || self.ai.ai_chat_open
            || self.connection.desktop_catalog.is_none()
        {
            return false;
        }
        let Some(tab) = self.tabs.selected_table() else {
            return false;
        };
        if (self.table.active.grid.has_page() && self.table.active.grid.table_label() != tab.title)
            || (!self.table.active.grid.has_page() && self.table.table_read_error.is_none())
        {
            return false;
        }
        self.current_desktop_profile().is_some()
    }

    pub(super) fn table_page_size_owner(&self, title: &str) -> Option<TablePageSizeOwner> {
        if self.connection.connect_loading.is_some() || self.connection.native_kv.is_some() {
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
            TableMatch::OneSchema.locate(self.connection.desktop_catalog.as_ref()?, title)?;
        Some(TablePageSizeOwner {
            tab: tab.id,
            connection: self.connection.desktop_connection.clone()?,
            session: self.connection.navigator_value_search_session_generation?,
            database: database.into(),
            schema: schema.into(),
            table: title.to_owned(),
        })
    }

    fn table_page_size_override(&self, title: &str) -> Option<u32> {
        self.table_page_size_owner(title).and_then(|owner| {
            self.table.table_page_sizes
                .get(&owner.tab)
                .filter(|(stored, _)| *stored == owner)
                .map(|(_, size)| *size)
        })
    }

    pub(crate) fn effective_table_page_size(&self, title: &str) -> u32 {
        self.table_page_size_override(title)
            .unwrap_or_else(|| self.table_page_size())
    }

    pub(crate) fn table_page_size_control_owner(&self) -> Option<(u32, u32, u32)> {
        let (owner, read) = self.table.table_page_size_offer.as_ref()?;
        if self.active != Section::Workspace
            || self.table.table_view != TableView::Data
            || self.table.read_generation != *read
            || self.table.table_read_error.is_some()
            || !self.table.active.grid.has_page()
            || self.table.active.grid.table_label() != owner.table
            || self.table_page_size_owner(&owner.table).as_ref() != Some(owner)
        {
            return None;
        }
        Some((owner.tab, owner.session, *read))
    }

    pub(crate) fn table_page_size_editable(&self) -> bool {
        self.table.table_loading.is_none()
            && self.table.commit_loading.is_none()
            && !self.table.active.grid.is_editing()
            && self.table.active.grid.dirty_cells() == 0
    }

    pub(crate) fn choose_table_page_size(&mut self, tab: u32, session: u32, read: u32, size: u32) {
        if !crate::constants::PAGE_SIZE_OPTIONS.contains(&size)
            || self.active != Section::Workspace
            || self.table.table_view != TableView::Data
            || self.table.read_generation != read
            || self.table.table_read_error.is_some()
            || !self.table_page_size_editable()
            || !self.table.active.grid.has_page()
        {
            return;
        }
        let title = self.table.active.grid.table_label().to_owned();
        let Some(owner) = self.table_page_size_owner(&title) else {
            return;
        };
        if (owner.tab, owner.session) != (tab, session)
            || self.effective_table_page_size(&title) == size
        {
            return;
        }
        self.table.table_page_sizes.insert(tab, (owner.clone(), size));
        self.read_first_page_after_resize(owner);
    }

    fn read_first_page_after_resize(&mut self, owner: TablePageSizeOwner) {
        self.table.active.table_page = 0;
        self.table.active.grid.set_editable(false);
        self.show_table(&owner.table);
        self.table.table_page_size_retry = Some((owner, self.table.read_generation));
    }

    pub(crate) fn table_page_size_retry_owner(&self) -> Option<(TablePageSizeOwner, u32)> {
        let (owner, read) = self.table.table_page_size_retry.as_ref()?;
        if self.active != Section::Workspace
            || self.table.table_view != TableView::Data
            || self.table.read_generation != *read
            || self.table.table_loading.is_some()
            || self.table.table_read_error.is_none()
            || self.table.commit_loading.is_some()
            || self.table.active.grid.is_editing()
            || self.table.active.grid.dirty_cells() != 0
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
            if title != owner.table || !self.request_bound_table(owner, self.table.active.table_page) {
                self.table.active.grid = DataGrid::new();
                self.table.active.grid.set_editable(false);
                self.table.table_loading = None;
                self.table.table_read_error =
                    Some("The selected table session changed. Reopen the table.".into());
                return false;
            }
            return true;
        }

        let generation = self.next_read_generation();
        let read_owner = self.table_page_size_owner(title);
        let has_override = self.table_page_size_override(title).is_some();
        let sort = self.manual_sort_for_table(title).cloned();
        let page_size = self.effective_table_page_size(title);
        let job = AdapterJob::ReadTable {
            generation,
            table: title.to_owned(),
            page: self.table.active.table_page,
            page_size,
            sort: sort.clone(),
            filter: self.table.active.filter.clone(),
            structured: self.effective_structured_filter(),
        };
        if self.desktop.begin_job(job) {
            self.table.table_read_error = None;
            if self.table.active.grid.table_label() != title {
                self.table.active.table_commit_error = None;
                self.table.active.grid = DataGrid::new();
                self.table.active.grid.set_editable(false);
            }
            self.table.table_loading = Some(generation);
            self.table.table_page_size_read = read_owner
                .clone()
                .map(|owner| (owner, generation, page_size));
            if has_override {
                self.table.active.grid.set_editable(false);
            }
            self.active = Section::Workspace;
            if let Some(owner) = read_owner.as_ref() {
                self.capture_time_display_raw(owner, generation, page_size);
            }
            crate::data_grid::field_filter::restore_after_read(self);
            return true;
        }
        if has_override {
            self.table.table_loading = None;
            self.table.active.grid.set_editable(false);
            self.table.table_read_error = Some("The table page could not be loaded.".into());
            return false;
        }
        if !self.table.active.structured_filter.is_empty() {
            self.table.table_read_error =
                Some(crate::i18n::with_language(self.builtin_language(), || {
                    crate::i18n::t("dataTable.filtersNeedLiveTable").into()
                }));
            return false;
        }
        let demo = self.demo_fallback_allowed();
        let page = self.table.active.table_page;
        let filter = self.table.active.filter.as_ref();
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
                self.table.table_loading = None;
                self.table.table_read_error = None;
                self.table.active.table_page = page.page;
                let editable = page.read_only.is_none();
                self.table.active.grid.load_page_owned(page);
                self.table.active.grid.set_editable(editable);
                self.apply_table_column_widths();
                crate::data_grid::field_filter::restore_after_read(self);
                self.active = Section::Workspace;
                true
            }
            Err(error) => {
                if !demo {
                    self.table.table_loading = None;
                    if self.table.active.grid.table_label() != title {
                        self.table.active.table_commit_error = None;
                        self.table.active.grid = DataGrid::new();
                    }
                    self.table.active.grid.set_editable(false);
                    self.table.table_read_error = Some(if error == DESKTOP_NOT_IMPLEMENTED {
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
            .table.table_page_size_read
            .take_if(|(_, read, _)| *read == generation)
        {
            if self.table_page_size_owner(&owner.table).as_ref() != Some(&owner) {
                if self.table.table_loading == Some(read) {
                    self.table.table_loading = None;
                }
                return;
            }
            if let Some(delivery) = page
                .as_ref()
                .ok()
                .filter(|_| generation == self.table.read_generation)
            {
                if delivery.page.table != owner.table || delivery.page.page_size != size {
                    if self.table.table_loading == Some(read) {
                        self.table.table_loading = None;
                    }
                    self.table.table_read_error =
                        Some("The table page no longer matches this tab.".into());
                    return;
                }
                self.table.table_page_size_offer = Some((owner, read));
            }
        }
        if self.table.table_loading == Some(generation) {
            self.table.table_loading = None;
        }
        if generation != self.table.read_generation {
            return;
        }
        match page {
            Ok(read) => {
                self.table.table_read_error = None;
                if let Some(mut probe) = self.table.table_next_probe.take() {
                    if !probe.exhausted
                        && probe.still_scoped(self)
                        && self.table.active.table_page == probe.from + 1
                        && read.bounded_offset
                        && !matches!(read.row_count, NativeTableRowCount::Exact(_))
                        && read.page.page == probe.from + 1
                        && read.page.page_size == probe.page_size
                        && read.page.table == probe.table
                        && read.page.sort == probe.sort
                        && read.page.filter == probe.filter
                        && read.page.rows.is_empty()
                    {
                        self.table.active.table_page = probe.from;
                        probe.exhausted = true;
                        self.table.table_next_probe = Some(probe);
                        crate::data_grid::filter_sql::bind_delivery(self);
                        return;
                    }
                }
                self.table.active.table_page = read.page.page;
                let editable = read.page.read_only.is_none();
                self.invalidate_time_display_seed();
                if capture_time_display_seed {
                    self.capture_accepted_time_display_raw(generation, &read);
                }
                self.table.active.grid.load_table_page_with_column_sizing_owned(read);
                crate::data_grid::filter_sql::bind_delivery(self);
                self.table.active.grid.set_editable(editable);
                if editable {
                    let table = self.table.active.grid.table_label().to_owned();
                    self.request_native_table_transaction(
                        &table,
                        datazen_ui_api::native_table_transaction::Operation::Refresh,
                    );
                }
                self.apply_table_column_widths();
                crate::data_grid::field_filter::restore_after_read(self);
            }
            Err(error) => {
                if let Some(probe) = self.table.table_next_probe.take() {
                    if !probe.exhausted && probe.still_scoped(self) {
                        self.table.active.table_page = probe.from;
                    }
                }
                self.table.active.grid.set_editable(false);
                self.table.table_read_error = Some(error);
                if let Some(table) = self.tabs.selected_table().map(|tab| tab.title.clone()) {
                    self.request_native_table_transaction(
                        &table,
                        datazen_ui_api::native_table_transaction::Operation::Refresh,
                    );
                }
            }
        }
    }

    fn begin_catalog_for_unbound_tab(
        &mut self,
        owner: &datazen_ui_api::NativeStructureTarget,
    ) -> bool {
        use super::catalog_deferred::DeferredDatabase;
        if self.connection.navigator_value_search_session_generation == Some(owner.session)
            || self.connection.connect_loading.is_some()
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
            self.table.active.grid = DataGrid::new();
            self.table.active.grid.set_editable(false);
            self.table.table_read_error = None;
            self.table.table_loading = Some(self.next_read_generation());
        }
        waiting
    }

    pub fn reload_table_page(&mut self) {
        if let Some(tab) = self.tabs.selected_table() {
            self.show_table(&tab.title.clone());
        }
    }
    pub(crate) fn table_page_size_change_in_flight(&self) -> bool {
        self.table.table_page_size_read
            .as_ref()
            .is_some_and(|(owner, _, _)| {
                self.table.table_page_sizes
                    .get(&owner.tab)
                    .is_some_and(|(stored, _)| stored == owner)
            })
    }

    pub(crate) fn can_next_table_page(&self) -> bool {
        !self.table_page_size_change_in_flight()
            && self.table.active.grid.can_next_page()
            && (matches!(self.table.active.grid.row_count(), NativeTableRowCount::Exact(_))
                || (!self
                    .table.table_next_probe
                    .as_ref()
                    .is_some_and(|probe| probe.exhausted && probe.still_scoped(self))
                    && self.table.table_loading.is_none()
                    && self.table.table_read_error.is_none()
                    && self.connection.connect_loading.is_none()
                    && self.effective_table_page_size(self.table.active.grid.table_label())
                        == self.table.active.grid.page_size()
                    && self
                        .tabs
                        .selected_table()
                        .is_some_and(|tab| tab.title == self.table.active.grid.table_label())))
    }

    pub fn next_table_page(&mut self) {
        if !self.can_next_table_page() {
            return;
        }
        if matches!(self.table.active.grid.row_count(), NativeTableRowCount::Exact(_)) {
            self.table.active.table_page = self.table.active.table_page.saturating_add(1);
            self.reload_table_page();
            return;
        }
        let Some(tab) = self.tabs.selected() else {
            return;
        };
        let mut probe = TableNextProbe {
            generation: self.table.read_generation,
            tab_id: tab.id,
            connection: self.connection.desktop_connection.clone(),
            table: tab.title.clone(),
            from: self.table.active.grid.page(),
            page_size: self.table.active.grid.page_size(),
            sort: self.manual_sort_for_table(&tab.title).cloned(),
            filter: self.table.active.filter.clone(),
            exhausted: false,
        };
        self.table.active.table_page = probe.from + 1;
        self.reload_table_page();
        if self.table.read_generation != probe.generation
            && self.table.table_loading == Some(self.table.read_generation)
        {
            probe.generation = self.table.read_generation;
            self.table.table_next_probe = Some(probe);
        }
    }
    pub(crate) fn can_prev_table_page(&self) -> bool {
        !self.table_page_size_change_in_flight() && self.table.active.grid.has_page() && self.table.active.grid.page() > 0
    }

    pub fn prev_table_page(&mut self) {
        if !self.can_prev_table_page() {
            return;
        }
        self.table.active.table_page = self.table.active.table_page.saturating_sub(1);
        self.reload_table_page();
    }

    pub(crate) fn manual_sort_for_table(&self, title: &str) -> Option<&ColumnSort> {
        if self.connection.connect_loading.is_some() {
            return None;
        }
        self.tabs
            .selected_table()
            .filter(|tab| tab.title == title)
            .and_then(|tab| self.table.manual_table_sorts.get(&tab.id))
    }

    pub(crate) fn set_selected_table_manual_sort(&mut self, sort: Option<ColumnSort>) {
        let Some(id) = self.tabs.selected_table().map(|tab| tab.id) else {
            return;
        };
        if let Some(sort) = sort {
            self.table.manual_table_sorts.insert(id, sort);
        } else {
            self.table.manual_table_sorts.remove(&id);
        }
    }

    pub(crate) fn can_cycle_table_sort(&self) -> bool {
        self.active == Section::Workspace
            && self.connection.connect_loading.is_none()
            && self.table.active.grid.has_page()
            && self
                .tabs
                .selected_table()
                .is_some_and(|tab| tab.title == self.table.active.grid.table_label())
    }

    pub fn cycle_sort(&mut self, column: u32) {
        if !self.can_cycle_table_sort() {
            return;
        }
        let Some(name) = self.table.active.grid.column_name(column).map(str::to_owned) else {
            return;
        };
        let next = match self.manual_sort_for_table(self.table.active.grid.table_label()) {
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
        self.table.active.table_page = 0;
        self.reload_table_page();
    }

    pub fn apply_filter(&mut self) {
        self.clear_structured_filters();
        if let Some(tab) = self.tabs.selected() {
            self.table.bound_value_filters.remove(&tab.id);
        }
        let column = self.table.active.grid.column_name(self.table.active.filter_column).map(str::to_owned);
        let text = self.table.active.filter_editor.text.trim().to_owned();
        self.table.active.filter = match (column, text.is_empty()) {
            (Some(column), false) => Some(ColumnFilter {
                column,
                contains: text,
            }),
            _ => None,
        };
        self.table.active.table_page = 0;
        self.reload_table_page();
    }
    pub fn cycle_filter_column(&mut self) {
        if self.table.active.grid.cols == 0 {
            return;
        }
        self.table.active.filter_column = (self.table.active.filter_column + 1) % self.table.active.grid.cols;
        if self.table.active.filter.is_some() {
            self.apply_filter();
        }
    }

    pub fn commit_staged_edits(&mut self) {
        if self.table.table_loading.is_some()
            || self.connection.connect_loading.is_some()
            || self.table.active.grid.read_only_reason().is_some()
            || self.try_commit_reviewed_cells()
        {
            return;
        }
        if self.table.active.grid.has_any_staged_row_deletion() {
            return;
        }
        if let Some(batch) = self.table.active.grid.commit_batch() {
            let generation = self.table.read_generation;
            if self
                .desktop
                .begin_job(AdapterJob::CommitCells { generation, batch })
            {
                self.table.commit_loading = Some(generation);
                self.table.active.table_commit_error = None;
                return;
            }
        }
        if self.table.active.grid.has_typed_page_edits() {
            self.table.active.table_commit_error = Some("The copied changes require the current typed table page. Could not start that commit.".into());
            return;
        }
        if self.table.active.grid.has_nullable_edits() || self.table.active.grid.has_binary_edits() {
            return;
        }
        let table = self.table.active.grid.table_label().to_owned();
        let edits = self.table.active.grid.staged_edits();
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
                self.table.active.table_commit_error = None;
                self.reload_settled_table();
            }
            Err(error) => self.table.active.table_commit_error = Some(error),
        }
    }

    pub fn rollback_staged_edits(&mut self) {
        self.table.active.table_commit_error = None;
        if self.demo_fallback_allowed() {
            self.workspace.rollback_staged();
        }
        self.reload_settled_table();
    }

    pub fn commit_grid_edit(&mut self) {
        if !self.table.active.grid.is_editable() {
            return;
        }
        let (row, col) = self.table.active.grid.focus();
        self.table.active.grid.commit_edit();
        if self.demo_fallback_allowed() {
            if let Some(column) = self.table.active.grid.column_name(col) {
                let _ = self.workspace.stage_cell(row, column, self.table.active.grid.cell(row, col));
            }
        }
    }
}

#[cfg(test)]
mod tests;
