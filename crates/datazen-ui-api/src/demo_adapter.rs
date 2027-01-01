//! The desktop demo's connection list and editable, paged tables.

use crate::{
    ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, MemoryWorkspace, TablePage,
    WorkspaceApi,
};

/// The in-memory adapter used by the demo launcher and UI tests.
#[derive(Default)]
pub struct DemoAdapter {
    workspace: MemoryWorkspace,
    connection_override: Option<Vec<ConnectionProfile>>,
}

impl DemoAdapter {
    /// Show these profiles while serving the demo workspace's tables.
    pub fn with_connections(connections: Vec<ConnectionProfile>) -> Self {
        Self {
            connection_override: Some(connections),
            ..Self::default()
        }
    }
}

crate::default_desktop_ports!(DemoAdapter);

impl crate::ports::ConnectionPort for DemoAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(self
            .connection_override
            .as_deref()
            .unwrap_or_else(|| self.workspace.connections())
            .to_vec())
    }
}

impl crate::ports::TablePort for DemoAdapter {
    fn read_table_page(
        &mut self,
        table: &str,
        page: u32,
        page_size: u32,
        sort: Option<&ColumnSort>,
        filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        if self.workspace.session().is_none() {
            self.workspace.connect("local")?;
        }
        self.workspace
            .open_table(table, page, page_size, sort, filter)
    }

    fn commit_cells(
        &mut self,
        _table: &str,
        edits: &[(u32, String, String)],
    ) -> Result<u32, String> {
        // Row numbers are relative to the last page read. If staging fails,
        // keep the already staged edits available for the next attempt.
        for (row, column, value) in edits {
            self.workspace.stage_cell(*row, column, value.clone())?;
        }
        self.workspace.commit_staged()
    }
}

impl DesktopAdapter for DemoAdapter {}

#[cfg(test)]
mod tests;
