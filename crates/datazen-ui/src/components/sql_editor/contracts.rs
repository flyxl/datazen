//! Dialect marker retained by the stateful SQL code-block API.

/// Keep the former editor path as an alias of the actual shared preference.
pub use datazen_ui_api::NativeEditorCompletionQuotePolicy as CompletionQuotePolicy;

// ---------------------------------------------------------------------------
// The dialect mapping (`CM_DIALECT_MAP` + `resolveCmDialect`)
// ---------------------------------------------------------------------------

crate::state_macros::named_enum! {
    /// CodeMirror's `SQLDialect` objects, as the engine's wiring enum.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum CmSqlDialect {
        PostgreSql => "PostgreSQL",
        MySql => "MySQL",
        MariaSql => "MariaSQL",
        Sqlite => "SQLite",
        MsSql => "MSSQL",
        StandardSql => "StandardSQL",
    }
    /// The React import each arm maps to (`@codemirror/lang-sql`).
    pub fn react_name;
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
