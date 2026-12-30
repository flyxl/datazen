//! SQL highlighting, table drop and navigation contracts.

// ---------------------------------------------------------------------------
// The drop payload (SchemaTree → editor drag-and-drop)
// ---------------------------------------------------------------------------

/// One dropped table reference (`{ tableName, schema? }`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DroppedTableRef {
    pub table_name: String,
    pub schema: Option<String>,
}

/// React `DroppedTablePayload` — the `onDropTable` payload.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DroppedTablePayload {
    pub tables: Vec<DroppedTableRef>,
    /// Cross-connection drop validation.
    pub connection_id: Option<String>,
    pub db_session_id: Option<String>,
    pub database_type: Option<String>,
}

// ---------------------------------------------------------------------------
// Execution + completion preferences (moved from sql_editor.rs, T011's inline)
// ---------------------------------------------------------------------------

/// `executionStatus` from `contracts.ts`: `'idle' | 'running' | 'cancelling'`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExecutionStatus {
    #[default]
    Idle,
    Running,
    Cancelling,
}

/// `'unquoted' | 'always' | 'both'` from `contracts.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompletionQuotePolicy {
    #[default]
    Unquoted,
    Always,
    Both,
}

// ---------------------------------------------------------------------------
// The navigation targets (Mod+Click / hover-action payloads)
// ---------------------------------------------------------------------------

/// `onNavigateToTable`'s target (Mod+Click on a table name).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TableNavTarget {
    pub database: Option<String>,
    pub schema: Option<String>,
    pub name: String,
}

/// `onNavigateToStructure`'s target (Mod+Click on a column name).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StructureNavTarget {
    pub database: Option<String>,
    pub schema: Option<String>,
    pub name: String,
    pub column_name: Option<String>,
}

/// `onNavigateToDdl`'s target (the hover action): the relation kind rides
/// with the name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DdlNavTarget {
    pub database: Option<String>,
    pub schema: Option<String>,
    pub name: String,
    /// `'table' | 'view'`.
    pub is_view: bool,
}

// ---------------------------------------------------------------------------
// The dialect mapping (`CM_DIALECT_MAP` + `resolveCmDialect`)
// ---------------------------------------------------------------------------

/// CodeMirror's `SQLDialect` objects, as the engine's wiring enum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CmSqlDialect {
    PostgreSql,
    MySql,
    MariaSql,
    Sqlite,
    MsSql,
    StandardSql,
}

impl CmSqlDialect {
    /// The React import each arm maps to (`@codemirror/lang-sql`).
    pub fn react_name(self) -> &'static str {
        match self {
            Self::PostgreSql => "PostgreSQL",
            Self::MySql => "MySQL",
            Self::MariaSql => "MariaSQL",
            Self::Sqlite => "SQLite",
            Self::MsSql => "MSSQL",
            Self::StandardSql => "StandardSQL",
        }
    }
}

/// React `CM_DIALECT_MAP`'s keys (`postgresql`, `mysql`, `mariadb`,
/// `sqlite`, `sqlserver`).
fn cm_dialect_for(key: &str) -> Option<CmSqlDialect> {
    match key {
        "postgresql" => Some(CmSqlDialect::PostgreSql),
        "mysql" => Some(CmSqlDialect::MySql),
        "mariadb" => Some(CmSqlDialect::MariaSql),
        "sqlite" => Some(CmSqlDialect::Sqlite),
        "sqlserver" => Some(CmSqlDialect::MsSql),
        _ => None,
    }
}

/// React `resolveCmDialect`: the db type's own key first, then the
/// registry-resolved family (the host seam — plugins map via
/// `sqlDialect`, e.g. kiwi → mysql), then StandardSQL. An absent db type
/// is StandardSQL too.
pub fn resolve_cm_dialect(db_type: Option<&str>, registry_family: Option<&str>) -> CmSqlDialect {
    if let Some(db_type) = db_type {
        if let Some(dialect) = cm_dialect_for(db_type) {
            return dialect;
        }
        if let Some(family) = registry_family {
            if let Some(dialect) = cm_dialect_for(family) {
                return dialect;
            }
        }
    }
    CmSqlDialect::StandardSql
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn dialect_map_covers_the_react_keys() {
        assert_eq!(cm_dialect_for("postgresql"), Some(CmSqlDialect::PostgreSql));
        assert_eq!(cm_dialect_for("mysql"), Some(CmSqlDialect::MySql));
        assert_eq!(cm_dialect_for("mariadb"), Some(CmSqlDialect::MariaSql));
        assert_eq!(cm_dialect_for("sqlite"), Some(CmSqlDialect::Sqlite));
        assert_eq!(cm_dialect_for("sqlserver"), Some(CmSqlDialect::MsSql));
        // Everything else — including the family aliases the profile
        // table knows but CM_DIALECT_MAP does not — is absent.
        assert_eq!(cm_dialect_for("duckdb"), None);
        assert_eq!(cm_dialect_for("postgres"), None);
        assert_eq!(cm_dialect_for("mssql"), None);
        assert_eq!(cm_dialect_for("generic"), None);
        assert_eq!(cm_dialect_for(""), None);
    }

    #[test]
    fn resolve_follows_the_react_order() {
        // No db type: StandardSQL.
        assert_eq!(resolve_cm_dialect(None, None), CmSqlDialect::StandardSql);
        assert_eq!(
            resolve_cm_dialect(None, Some("mysql")),
            CmSqlDialect::StandardSql
        );
        // The db type's own key wins over the family.
        assert_eq!(
            resolve_cm_dialect(Some("sqlite"), Some("mysql")),
            CmSqlDialect::Sqlite
        );
        // An unmapped db type falls to the registry family (kiwi → mysql).
        assert_eq!(
            resolve_cm_dialect(Some("kiwi"), Some("mysql")),
            CmSqlDialect::MySql
        );
        // Both unmapped: StandardSQL.
        assert_eq!(
            resolve_cm_dialect(Some("duckdb"), None),
            CmSqlDialect::StandardSql
        );
        assert_eq!(
            resolve_cm_dialect(Some("duckdb"), Some("oracle")),
            CmSqlDialect::StandardSql
        );
        // The arm names are the React imports (the wiring pin).
        assert_eq!(CmSqlDialect::StandardSql.react_name(), "StandardSQL");
        assert_eq!(CmSqlDialect::MariaSql.react_name(), "MariaSQL");
    }
}
