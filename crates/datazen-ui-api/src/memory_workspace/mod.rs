use super::*;

mod contract;
mod operations;
mod table_draft;
#[cfg(test)]
mod tests;
pub use contract::{QueryApi, WorkspaceApi};
pub use table_draft::MemoryTableDraft;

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
    staged: HashMap<(u32, usize), String>,
    read_only: Option<String>,
    schema: String,
    column_types: Vec<String>,
}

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
    result_open: bool,
    applied_ddl: Vec<String>,
    settings: Vec<Setting>,
    snippets: Vec<Snippet>,
    jobs: Vec<MemoryJob>,
    widgets: Vec<DashboardWidget>,
    workflows: Vec<Workflow>,
}

impl Default for MemoryWorkspace {
    fn default() -> Self {
        Self::new()
    }
}

impl MemoryWorkspace {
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

    pub fn has_staged_cells(&self) -> bool {
        self.tables
            .iter()
            .any(|(_, table)| !table.staged.is_empty())
    }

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

fn replaces_slot(existing: &Setting, incoming: &Setting) -> bool {
    match (existing, incoming) {
        (Setting::Layout { key: a, .. }, Setting::Layout { key: b, .. }) => a == b,
        _ => setting_kind(existing) == setting_kind(incoming),
    }
}

impl MemoryWorkspace {
    pub fn result_page(columns: Vec<String>, rows: Vec<Vec<String>>) -> TablePage {
        TablePage::read_only_query_result(columns, rows)
    }

    pub fn mark_result_open(&mut self) {
        self.result_open = true;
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
