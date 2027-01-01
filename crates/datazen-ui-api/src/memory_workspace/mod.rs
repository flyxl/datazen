//! In-memory workspace state, seed data, and settings and query ports.
use super::*;

mod contract;
mod operations;
mod table_draft;
#[cfg(test)]
mod tests;
pub use contract::{QueryApi, WorkspaceApi};
pub use table_draft::MemoryTableDraft;

/// One export job the fallback port runs. The memory port advances a job
/// on every progress read; real drivers advance by themselves.
#[derive(Clone, Debug)]
struct MemoryJob {
    job: u64,
    format: String,
    range: String,
    reads: u32,
    log: Vec<String>,
}

#[derive(Clone, Debug)]
struct StoredTable {
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
    /// Staged cell edits keyed by (stored row, column index); open_table overlays
    /// them, commit_staged applies them, rollback_staged drops them.
    staged: HashMap<(u32, usize), String>,
    /// Why the table cannot be edited; None means writable.
    read_only: Option<String>,
    /// The schema the table lives in.
    schema: String,
    /// Per-column SQL types, parallel to `columns`; missing entries read "text".
    column_types: Vec<String>,
}

/// The table the workspace last opened, with the page window it asked for.
#[derive(Clone, Debug)]
struct OpenTable {
    name: String,
    stored_rows: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct MemoryWorkspace {
    demo_fallback: bool,
    connections: Vec<ConnectionProfile>,
    session: Option<Session>,
    tables: Vec<(String, StoredTable)>,
    open: Option<OpenTable>,
    /// A query result is showing: the port rejects staging until a table reopens.
    result_open: bool,
    /// DDL scripts the port has applied, in order.
    applied_ddl: Vec<String>,
    /// The settings store, one entry per kind.
    settings: Vec<Setting>,
    /// The saved SQL snippets.
    snippets: Vec<Snippet>,
    /// Export jobs the memory port runs.
    jobs: Vec<MemoryJob>,
    /// The dashboard's widgets.
    widgets: Vec<DashboardWidget>,
    /// The workflows, stored unordered; reads sort by name.
    workflows: Vec<Workflow>,
}

impl Default for MemoryWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryWorkspace {
    /// Host-backed state can use local UI defaults without seeing demo
    /// profiles, relations, workflows or other business data.
    pub fn empty() -> Self {
        Self {
            demo_fallback: false,
            connections: Vec::new(),
            session: None,
            tables: Vec::new(),
            open: None,
            result_open: false,
            applied_ddl: Vec::new(),
            settings: vec![
                Setting::Theme { dark: true },
                Setting::TablePageSize { rows: 25 },
                Setting::QueryMaxRows { rows: 100 },
            ],
            snippets: Vec::new(),
            jobs: Vec::new(),
            widgets: Vec::new(),
            workflows: Vec::new(),
        }
    }

    /// A migration fallback is confined to the explicit demo constructor.
    /// An empty inventory from a real host never implies demo mode.
    pub fn allows_demo_fallback(&self) -> bool {
        self.demo_fallback
    }

    fn queue_job(&mut self, format: String, range: String, detail: String) -> u64 {
        let job = self.jobs.last().map(|job| job.job + 1).unwrap_or(1);
        self.jobs.push(MemoryJob {
            job,
            format,
            range,
            reads: 0,
            log: vec!["queued".to_owned(), detail],
        });
        job
    }

    /// Whether any staged cells are still held by this fallback workspace.
    /// A parked table's staged values may not be reflected in the active grid.
    pub fn has_staged_cells(&self) -> bool {
        self.tables
            .iter()
            .any(|(_, table)| !table.staged.is_empty())
    }

    /// The intentional demo workspace with browsable sample data.
    pub fn new() -> Self {
        let columns = vec![
            "id", "name", "city", "status", "note", "orders", "email", "country",
        ];
        let mut rows = Vec::new();
        for index in 0..40 {
            rows.push(vec![
                index.to_string(),
                format!("customer-{index}"),
                "Hangzhou".to_owned(),
                if index % 2 == 0 {
                    "active".to_owned()
                } else {
                    "paused".to_owned()
                },
                "seed".to_owned(),
                (index * 3).to_string(),
                format!("c{index}@example.com"),
                "CN".to_owned(),
            ]);
        }
        // A wide demo table for the analytics schema: 30 columns x 60 rows.
        let wide_columns: Vec<String> = (0..30).map(|i| format!("c{i}")).collect();
        let wide_rows: Vec<Vec<String>> = (0..60)
            .map(|row| {
                wide_columns
                    .iter()
                    .map(|col| format!("{col}-{row}"))
                    .collect()
            })
            .collect();
        let tables = vec![
            (
                "customers".to_owned(),
                StoredTable {
                    columns: columns.into_iter().map(str::to_owned).collect(),
                    rows,
                    staged: HashMap::new(),
                    read_only: None,
                    schema: "public".into(),
                    column_types: Vec::new(),
                },
            ),
            (
                "orders".to_owned(),
                StoredTable {
                    columns: vec!["id".into(), "name".into()],
                    rows: vec![vec!["1".into(), "order-0".into()]],
                    staged: HashMap::new(),
                    read_only: Some("no primary key".into()),
                    schema: "public".into(),
                    column_types: Vec::new(),
                },
            ),
            (
                "catalog".to_owned(),
                StoredTable {
                    columns: wide_columns,
                    rows: wide_rows,
                    staged: HashMap::new(),
                    read_only: None,
                    schema: "analytics".into(),
                    column_types: Vec::new(),
                },
            ),
        ];
        Self {
            demo_fallback: true,
            connections: vec![
                ConnectionProfile {
                    id: "local".into(),
                    name: "Local Postgres".into(),
                    engine: "postgres".into(),
                    host: None,
                },
                ConnectionProfile {
                    id: "replica".into(),
                    name: "Read Replica".into(),
                    engine: "postgres".into(),
                    host: None,
                },
            ],
            tables,
            workflows: vec![
                Workflow {
                    name: "weekly-report".into(),
                    steps: vec!["run query".into(), "export csv".into()],
                },
                Workflow {
                    name: "audit".into(),
                    steps: vec!["compare structures".into(), "apply plan".into()],
                },
                Workflow {
                    name: "nightly-backup".into(),
                    steps: vec!["backup".into(), "verify".into()],
                },
            ],
            ..Self::empty()
        }
    }
}

impl SettingsApi for MemoryWorkspace {
    fn read_settings(&self) -> Vec<Setting> {
        self.settings.clone()
    }

    fn write_setting(&mut self, setting: Setting) -> Result<(), String> {
        setting.validate()?;
        self.settings
            .retain(|existing| !replaces_slot(existing, &setting));
        self.settings.push(setting);
        Ok(())
    }
}

fn setting_kind(setting: &Setting) -> u8 {
    match setting {
        Setting::Theme { .. } | Setting::ThemeMode { .. } => 0,
        Setting::ThemePack { .. } => 10,
        Setting::TablePageSize { .. } => 1,
        Setting::QueryMaxRows { .. } => 2,
        Setting::Layout { .. } => 3,
        Setting::BuiltinLanguage { .. } => 4,
        Setting::EditorFontSize { .. } => 5,
        Setting::SqlSyntaxTheme { .. } => 6,
        Setting::EditorFontFamily { .. } => 7,
        Setting::EditorCompletionQuotePolicy { .. } => 8,
        Setting::EditorCompletionIncludeTablePrefix { .. } => 9,
        Setting::ContextDir { .. } => 11,
    }
}

/// Whether `existing` holds the slot `incoming` writes: the same entry for
/// the scalar settings, the same region key for layout sizes — one size per
/// region, every region coexists.
fn replaces_slot(existing: &Setting, incoming: &Setting) -> bool {
    match (existing, incoming) {
        (Setting::Layout { key: a, .. }, Setting::Layout { key: b, .. }) => a == b,
        _ => setting_kind(existing) == setting_kind(incoming),
    }
}

impl MemoryWorkspace {
    /// A read-only result page. No flags touched: callers decide what shows.
    pub fn result_page(columns: Vec<String>, rows: Vec<Vec<String>>) -> TablePage {
        let total = rows.len() as u32;
        TablePage {
            table: "result".into(),
            columns,
            rows,
            page: 0,
            page_size: total.max(1),
            total_rows: total,
            sort: None,
            filter: None,
            primary_key: Vec::new(),
            read_only: Some("query result".into()),
        }
    }
}

impl QueryApi for MemoryWorkspace {
    fn execute(&mut self, sql: &str) -> Result<TablePage, String> {
        if self.session.is_none() {
            return Err("not connected".into());
        }
        let normalized = sql
            .trim()
            .trim_end_matches(';')
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_uppercase();
        match normalized.as_str() {
            "SELECT 1" => Ok(Self::result_page(
                vec!["1".to_owned()],
                vec![vec!["1".to_owned()]],
            )),
            "SELECT * FROM CUSTOMERS" => {
                let Some((_, stored)) = self.tables.iter().find(|(name, _)| name == "customers")
                else {
                    return Err("unknown table customers".into());
                };
                let max_rows = self
                    .settings
                    .iter()
                    .find_map(|setting| match setting {
                        Setting::QueryMaxRows { rows } => Some(*rows),
                        _ => None,
                    })
                    .unwrap_or(100) as usize;
                let rows = stored.rows.iter().take(max_rows).cloned().collect();
                Ok(Self::result_page(stored.columns.clone(), rows))
            }
            _ => Err(format!("cannot execute: {sql}")),
        }
    }
}
