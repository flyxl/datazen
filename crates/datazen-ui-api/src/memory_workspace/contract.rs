
use crate::{
    Catalog, ColumnFilter, ColumnSort, ColumnSpec, ConnectionDraft, ConnectionProfile,
    DashboardWidget, ForeignKeySpec, IndexSpec, ProgressSnapshot, Session, Snippet, TablePage,
    Workflow, WorkflowStepResult,
};

pub trait QueryApi {
    fn execute(&mut self, sql: &str) -> Result<TablePage, String>;
}

pub trait WorkspaceApi {
    fn connections(&self) -> &[ConnectionProfile];
    fn session(&self) -> Option<&Session>;
    fn catalog(&self) -> Catalog;
    fn table_ddl(&self, table: &str) -> Result<String, String>;
    fn table_columns(&self, table: &str) -> Result<Vec<ColumnSpec>, String>;
    fn table_indexes(&self, table: &str) -> Result<Vec<IndexSpec>, String>;
    fn table_foreign_keys(&self, table: &str) -> Result<Vec<ForeignKeySpec>, String>;
    fn save_connection(&mut self, draft: &ConnectionDraft) -> Result<(), String>;
    fn snippets(&self) -> Vec<Snippet>;
    fn save_snippet(&mut self, name: &str, sql: &str) -> Result<(), String>;
    fn update_snippet(&mut self, name: &str, sql: &str) -> Result<(), String>;
    fn delete_snippet(&mut self, name: &str) -> Result<(), String>;
    fn start_export(&mut self, format: &str, range: &str) -> Result<u64, String>;
    fn job_progress(&mut self, job: u64) -> Option<ProgressSnapshot>;
    fn dashboard_widgets(&self) -> Vec<DashboardWidget>;
    fn save_dashboard_widget(&mut self, title: &str, query: &str) -> Result<u64, String>;
    fn widget_bars(&self, id: u64) -> Result<Vec<(String, u32)>, String>;
    fn workflows(&self) -> Vec<Workflow>;
    fn save_workflow(&mut self, name: &str, steps: &[String]) -> Result<(), String>;
    fn run_workflow(&mut self, name: &str) -> Result<Vec<WorkflowStepResult>, String>;
    fn apply_ddl(&mut self, table: &str, sql: &str) -> Result<(), String>;
    fn applied_ddl(&self) -> Vec<String>;
    fn connect(&mut self, id: &str) -> Result<(), String>;
    fn disconnect(&mut self);
    fn open_table(
        &mut self,
        table: &str,
        page: u32,
        page_size: u32,
        sort: Option<&ColumnSort>,
        filter: Option<&ColumnFilter>,
    ) -> Result<TablePage, String>;
    fn stage_cell(&mut self, row: u32, column: &str, value: String) -> Result<(), String>;
    fn open_result(&mut self, columns: Vec<String>, rows: Vec<Vec<String>>) -> TablePage;
    fn commit_staged(&mut self) -> Result<u32, String>;
    fn rollback_staged(&mut self);
}
