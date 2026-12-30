//! Driver opt-in for read scripts and catalog-backed editor completion.
//! Statement boundaries must match those of the driver's resource stream.

/// Validation in addition to the host's SELECT-only and session checks.
pub enum ScriptValidation {
    Select,
    ReadOnlySelect,
}

pub struct QueryEditor {
    /// Catalog name used by this driver when an open connection omits a database.
    pub implicit_database: Option<&'static str>,
    pub split: fn(&str) -> Result<Vec<String>, &'static str>,
    pub validation: ScriptValidation,
    pub count_error: &'static str,
    pub statement_error: &'static str,
    /// Whether get_columns accepts the exact catalog identity without reparsing it.
    pub accepts_column_target: fn(Option<&str>, &str) -> bool,
    /// Enables direct completion against an already bound physical table.
    pub bound_columns: bool,
}
