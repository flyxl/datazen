use crate::data_grid::DataGrid;
use crate::state_def::{AppState, TableStore};
use datazen_ui_api::NativeStructureTarget;
use datazen_ui_api::WorkspaceApi;
use datazen_ui_api::{ColumnFilter, TabKind};
use rune::TextEdit;
use std::collections::HashMap;

#[derive(PartialEq)]
struct Owner {
    tab: u32,
    connection: Option<String>,
    session: Option<u32>,
    target: Option<NativeStructureTarget>,
}

pub struct ActiveTable {
    owner: Option<Owner>,
    pub grid: DataGrid,
    pub table_page: u32,
    pub filter: Option<ColumnFilter>,
    pub(crate) structured_logic: datazen_ui_api::FilterConnector,
    pub(crate) structured_filter: Vec<datazen_ui_api::FilterCondition>,
    pub filter_column: u32,
    pub filter_editor: TextEdit,
    pub(crate) bound_table: Option<(
        u32,
        datazen_ui_api::NativeStructureTarget,
        crate::workspace_state::bound_read::BoundRead,
    )>,
    pub(crate) table_commit_error: Option<String>,
}

impl Default for ActiveTable {
    fn default() -> Self {
        Self {
            owner: None,
            grid: DataGrid::new(),
            table_page: Default::default(),
            filter: Default::default(),
            structured_logic: datazen_ui_api::FilterConnector::And,
            structured_filter: Default::default(),
            filter_column: Default::default(),
            filter_editor: TextEdit::new(String::new()),
            bound_table: Default::default(),
            table_commit_error: Default::default(),
        }
    }
}

struct Draft {
    active: ActiveTable,
    memory: Option<datazen_ui_api::MemoryTableDraft>,
    committing: Option<u32>,
}

#[derive(Default)]
pub(crate) struct TableDrafts {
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

    pub(crate) fn forget(&mut self, id: u32) {
        self.parked.remove(&id);
    }
}

impl TableStore {
    pub(crate) fn reset_drafts(&mut self) {
        self.active.owner = None;
        self.table_drafts = Default::default();
    }
}

impl AppState {
    fn table_draft_owner(&self, id: u32) -> Option<Owner> {
        let tab = self.tabs.get(id).filter(|t| t.kind == TabKind::Table)?;
        Some(Owner {
            tab: tab.id,
            connection: self
                .connection.desktop_connection
                .clone()
                .or_else(|| self.workspace.session().map(|s| s.connection_id.clone())),
            session: self.connection.navigator_value_search_session_generation,
            target: self.table.bound_table_tabs.get(&id).cloned(),
        })
    }

    pub(super) fn park_table_draft(&mut self) {
        let Some(owner) = self.table.active.owner.take() else {
            return;
        };
        let committing = self.table.table_drafts.restored_commit.take().or(self
            .table
            .commit_loading
            .filter(|g| *g == self.table.read_generation));
        if self.table.table_drafts.settled_reload.take() == Some(self.table.read_generation)
            && self.table.table_loading == Some(self.table.read_generation)
        {
            return;
        }
        if !self.table.active.grid.is_editing() && self.table.active.grid.dirty_cells() == 0 {
            return;
        }
        let memory = self.workspace.take_table_draft();
        if self.table_draft_owner(owner.tab).as_ref() != Some(&owner) {
            return;
        }
        let tab = owner.tab;
        let mut active = std::mem::take(&mut self.table.active);
        active.owner = Some(owner);
        self.table.active.table_page = active.table_page;
        self.table.active.structured_logic = active.structured_logic;
        self.table.active.filter_column = active.filter_column;
        self.table.table_drafts.parked.insert(
            tab,
            Draft {
                active,
                memory,
                committing,
            },
        );
        self.next_read_generation();
    }

    pub(super) fn restore_table_draft(&mut self) -> bool {
        let Some(id) = self.tabs.selected().map(|t| t.id) else {
            return false;
        };
        self.table.active.owner = self.table_draft_owner(id);
        let Some(draft) = self.table.table_drafts.parked.remove(&id) else {
            return false;
        };
        if self.table.active.owner.as_ref() != draft.active.owner.as_ref() {
            return false;
        }
        self.next_read_generation();
        self.table.active = draft.active;
        self.table.table_drafts.restored_commit = draft.committing;
        if let Some(memory) = draft.memory {
            self.workspace.restore_table_draft(memory);
        }
        true
    }

    pub(super) fn reload_settled_table(&mut self) {
        self.reload_table_page();
        self.table.table_drafts.settled_reload = self.table.table_loading;
    }

    pub(super) fn settle_draft_commit(
        &mut self,
        generation: u32,
        result: &Result<u32, String>,
    ) -> bool {
        if self.table.table_drafts.restored_commit == Some(generation) {
            self.table.table_drafts.restored_commit = None;
            self.table.active.table_commit_error = result.as_ref().err().cloned();
            if result.is_ok() {
                self.reload_settled_table();
            }
            return true;
        }
        let Some((&id, draft)) = self
            .table
            .table_drafts
            .parked
            .iter_mut()
            .find(|(_, d)| d.committing == Some(generation))
        else {
            return false;
        };
        if let Err(error) = result {
            draft.committing = None;
            draft.active.table_commit_error = Some(error.clone());
        } else {
            self.table.table_drafts.forget(id);
        }
        true
    }
}

#[cfg(test)]
mod tests;
