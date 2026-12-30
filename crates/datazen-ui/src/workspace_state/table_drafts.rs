//! Transfer ownership of dirty pages between the mounted grid and their tabs.
//! Clean pages still use the normal read path on selection.
use crate::data_grid::DataGrid;
use crate::state_def::AppState;
use datazen_ui_api::WorkspaceApi;
use datazen_ui_api::{ColumnFilter, NativeTablePage, TabKind};
use datazen_ui_api::{FilterCondition, FilterConnector, NativeStructureTarget};
use rune::TextEdit;
use std::collections::HashMap;

#[derive(PartialEq)]
struct Owner {
    tab: u32,
    connection: Option<String>,
    session: Option<u32>,
    target: Option<NativeStructureTarget>,
}

struct Draft {
    owner: Owner,
    grid: DataGrid,
    memory: Option<datazen_ui_api::MemoryTableDraft>,
    page: u32,
    filter: Option<ColumnFilter>,
    logic: FilterConnector,
    conditions: Vec<FilterCondition>,
    column: u32,
    editor: TextEdit,
    bound: Option<(
        u32,
        NativeStructureTarget,
        Option<Result<NativeTablePage, String>>,
    )>,
    error: Option<String>,
    committing: Option<u32>,
}

#[derive(Default)]
pub(crate) struct TableDrafts {
    active: Option<Owner>,
    parked: HashMap<u32, Draft>,
    restored_commit: Option<u32>,
    settled_reload: Option<u32>,
}

impl TableDrafts {
    pub(crate) fn contains(&self, id: u32) -> bool {
        self.parked.contains_key(&id)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.parked.is_empty()
    }

    pub(super) fn forget(&mut self, id: u32) {
        self.parked.remove(&id);
    }
}

impl AppState {
    fn table_draft_owner(&self, id: u32) -> Option<Owner> {
        let tab = self.tabs.get(id).filter(|t| t.kind == TabKind::Table)?;
        Some(Owner {
            tab: tab.id,
            connection: self
                .desktop_connection
                .clone()
                .or_else(|| self.workspace.session().map(|s| s.connection_id.clone())),
            session: self.navigator_value_search_session_generation,
            target: self.bound_table_tabs.get(&id).cloned(),
        })
    }

    pub(super) fn park_table_draft(&mut self) {
        let Some(owner) = self.table_drafts.active.take() else {
            return;
        };
        let committing = self
            .table_drafts
            .restored_commit
            .take()
            .or(self.commit_loading.filter(|g| *g == self.read_generation));
        // The asynchronous reread still paints the previous page. A commit
        // or rollback has already settled it, so never resurrect those edits.
        if self.table_drafts.settled_reload.take() == Some(self.read_generation)
            && self.table_loading == Some(self.read_generation)
        {
            return;
        }
        if !self.grid.is_editing() && self.grid.dirty_cells() == 0 {
            return;
        }
        // MemoryWorkspace has one global staging area. It must never commit
        // another tab's cells or leak them into a second view of this table.
        let memory = self.workspace.take_table_draft();
        if self.table_draft_owner(owner.tab).as_ref() != Some(&owner) {
            return;
        }
        self.table_drafts.parked.insert(
            owner.tab,
            Draft {
                owner,
                memory,
                grid: std::mem::replace(&mut self.grid, DataGrid::new()),
                page: self.table_page,
                filter: self.filter.take(),
                logic: self.structured_logic,
                conditions: std::mem::take(&mut self.structured_filter),
                column: self.filter_column,
                editor: std::mem::replace(&mut self.filter_editor, TextEdit::new(String::new())),
                bound: self.bound_table.take(),
                error: self.table_commit_error.take(),
                committing,
            },
        );
        // Invalidate deliveries for the displaced page, even on a Query tab.
        self.next_read_generation();
    }

    pub(super) fn restore_table_draft(&mut self) -> bool {
        let Some(id) = self.tabs.selected().map(|t| t.id) else {
            return false;
        };
        self.table_drafts.active = self.table_draft_owner(id);
        let Some(draft) = self.table_drafts.parked.remove(&id) else {
            return false;
        };
        if self.table_drafts.active.as_ref() != Some(&draft.owner) {
            return false;
        }
        self.next_read_generation();
        self.grid = draft.grid;
        self.table_page = draft.page;
        self.filter = draft.filter;
        self.structured_logic = draft.logic;
        self.structured_filter = draft.conditions;
        self.filter_column = draft.column;
        self.filter_editor = draft.editor;
        self.bound_table = draft.bound;
        self.table_commit_error = draft.error;
        self.table_drafts.restored_commit = draft.committing;
        if let Some(memory) = draft.memory {
            self.workspace.restore_table_draft(memory);
        }
        true
    }

    pub(super) fn reload_settled_table(&mut self) {
        self.reload_table_page();
        self.table_drafts.settled_reload = self.table_loading;
    }

    // A background success retires the page so the next visit reads the
    // committed rows. A failure must leave the original edits retryable.
    pub(super) fn settle_draft_commit(
        &mut self,
        generation: u32,
        result: &Result<u32, String>,
    ) -> bool {
        if self.table_drafts.restored_commit == Some(generation) {
            self.table_drafts.restored_commit = None;
            self.table_commit_error = result.as_ref().err().cloned();
            if result.is_ok() {
                self.reload_settled_table();
            }
            return true;
        }
        let Some((&id, draft)) = self
            .table_drafts
            .parked
            .iter_mut()
            .find(|(_, d)| d.committing == Some(generation))
        else {
            return false;
        };
        if let Err(error) = result {
            draft.committing = None;
            draft.error = Some(error.clone());
        } else {
            self.table_drafts.forget(id);
        }
        true
    }
}
