//! Opt-in SQLite first-page plan. The raw identifiers are not SQL; only the
//! SQLite driver renders them after confirming the retained main schema.

use std::{collections::HashSet, error::Error, fmt};

const MAX_IDENTIFIER_BYTES: usize = 1024;
const MAX_COLUMNS: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqliteRetainedPageSize {
    Rows25,
    Rows50,
    Rows100,
    Rows200,
    Rows500,
}

impl SqliteRetainedPageSize {
    pub const fn rows(self) -> usize {
        match self {
            Self::Rows25 => 25,
            Self::Rows50 => 50,
            Self::Rows100 => 100,
            Self::Rows200 => 200,
            Self::Rows500 => 500,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqliteRetainedCount {
    Exact,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SqliteRetainedPlanError {
    InvalidIdentifier,
    EmptyProjection,
    TooManyColumns,
    DuplicateColumn,
    PrimaryKeyNotProjected,
}

impl fmt::Display for SqliteRetainedPlanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidIdentifier => "Invalid SQLite raw identifier.",
            Self::EmptyProjection => "The retained projection is empty.",
            Self::TooManyColumns => "The retained projection exceeds its column limit.",
            Self::DuplicateColumn => "The retained projection contains a duplicate column.",
            Self::PrimaryKeyNotProjected => "The retained projection does not contain its primary key.",
        })
    }
}

impl Error for SqliteRetainedPlanError {}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqliteRetainedMainStatements {
    pub data_sql: String,
    pub count_sql: Option<String>,
    /// Available for preview even when this read does not issue a count.
    pub exact_count_sql: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SqliteRetainedMainPlan {
    table: String,
    columns: Vec<String>,
    primary_key_index: usize,
    page_size: SqliteRetainedPageSize,
    count: SqliteRetainedCount,
}

impl SqliteRetainedMainPlan {
    /// Validates shape only. The driver independently confirms identity,
    /// projection order, and actual single primary key in its own transaction.
    pub fn new(
        table: String,
        columns: Vec<String>,
        primary_key: String,
        page_size: SqliteRetainedPageSize,
        count: SqliteRetainedCount,
    ) -> Result<Self, SqliteRetainedPlanError> {
        use SqliteRetainedPlanError::*;
        if columns.is_empty() {
            return Err(EmptyProjection);
        }
        if columns.len() > MAX_COLUMNS {
            return Err(TooManyColumns);
        }
        if !valid_identifier(&table)
            || !valid_identifier(&primary_key)
            || columns.iter().any(|column| !valid_identifier(column))
        {
            return Err(InvalidIdentifier);
        }
        let mut names = HashSet::with_capacity(columns.len());
        if columns.iter().any(|column| !names.insert(column.to_ascii_lowercase())) {
            return Err(DuplicateColumn);
        }
        let primary_key_index = columns.iter()
            .position(|column| column.eq_ignore_ascii_case(&primary_key))
            .ok_or(PrimaryKeyNotProjected)?;
        Ok(Self { table, columns, primary_key_index, page_size, count })
    }

    pub fn table(&self) -> &str { &self.table }
    pub fn columns(&self) -> &[String] { &self.columns }
    pub fn primary_key(&self) -> &str { &self.columns[self.primary_key_index] }
    pub fn page_size(&self) -> SqliteRetainedPageSize { self.page_size }
    pub fn count(&self) -> SqliteRetainedCount { self.count }

    /// The only renderer for structured retained main SQL. Preview borrows
    /// these strings for display; execution still requires the typed plan.
    pub fn statements(&self) -> SqliteRetainedMainStatements {
        use crate::schema_objects::quote_ident;
        let quote = |name| quote_ident("sqlite", name);
        let table = format!("{}.{}", quote("main"), quote(self.table()));
        let columns = self.columns.iter().map(|column| quote(column))
            .collect::<Vec<_>>().join(", ");
        let order = quote(self.primary_key());
        let size = self.page_size.rows();
        let data_sql = format!(
            "SELECT {columns} FROM {table} ORDER BY {order} ASC LIMIT {size} OFFSET 0"
        );
        let exact_count_sql = format!("SELECT COUNT(*) FROM {table}");
        let count_sql = (self.count == SqliteRetainedCount::Exact).then(|| exact_count_sql.clone());
        SqliteRetainedMainStatements { data_sql, count_sql, exact_count_sql }
    }

}

fn valid_identifier(value: &str) -> bool {
    value.len() <= MAX_IDENTIFIER_BYTES && !value.trim().is_empty() && !value.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(table: &str, columns: &[&str], pk: &str) -> Result<SqliteRetainedMainPlan, SqliteRetainedPlanError> {
        SqliteRetainedMainPlan::new(table.into(), columns.iter().map(|&c| c.into()).collect(),
            pk.into(), SqliteRetainedPageSize::Rows25, SqliteRetainedCount::None)
    }

    #[test]
    fn exact_identifiers_are_data_and_ascii_case_is_only_for_identity() {
        use SqliteRetainedPlanError::*;
        let typed = plan("main.表\"key", &["ID\"src", "a.b", "Å", "å"], "id\"SRC").unwrap();
        assert_eq!(typed.table(), "main.表\"key");
        assert_eq!(typed.primary_key(), "ID\"src");
        let statements = typed.statements();
        assert_eq!(statements.data_sql, r#"SELECT "ID""src", "a.b", "Å", "å" FROM "main"."main.表""key" ORDER BY "ID""src" ASC LIMIT 25 OFFSET 0"#);
        assert_eq!(statements.count_sql, None);
        assert_eq!(statements.exact_count_sql, r#"SELECT COUNT(*) FROM "main"."main.表""key""#);
        assert_eq!(plan("t", &["x", "X"], "x"), Err(DuplicateColumn));
        assert_eq!(plan("t", &["x"], "missing"), Err(PrimaryKeyNotProjected));
        assert_eq!(plan("t", &[], "x"), Err(EmptyProjection));
        assert_eq!(plan("t", &["x"; 129], "x"), Err(TooManyColumns));
        assert_eq!(plan("t", &["x\0"], "x"), Err(InvalidIdentifier));
        assert_eq!(plan("  ", &["x"], "x"), Err(InvalidIdentifier));
        assert_eq!(plan(&"é".repeat(513), &["x"], "x"), Err(InvalidIdentifier));
    }
}
