
pub use datazen_ui_api::NativeEditorCompletionQuotePolicy as CompletionQuotePolicy;


crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum CmSqlDialect {
        PostgreSql => "PostgreSQL",
        MySql => "MySQL",
        MariaSql => "MariaSQL",
        Sqlite => "SQLite",
        MsSql => "MSSQL",
        StandardSql => "StandardSQL",
    }
    pub fn react_name;
}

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
        assert_eq!(cm_dialect_for("duckdb"), None);
        assert_eq!(cm_dialect_for("postgres"), None);
        assert_eq!(cm_dialect_for("mssql"), None);
        assert_eq!(cm_dialect_for("generic"), None);
        assert_eq!(cm_dialect_for(""), None);
    }

    #[test]
    fn resolve_follows_the_react_order() {
        assert_eq!(resolve_cm_dialect(None, None), CmSqlDialect::StandardSql);
        assert_eq!(
            resolve_cm_dialect(None, Some("mysql")),
            CmSqlDialect::StandardSql
        );
        assert_eq!(
            resolve_cm_dialect(Some("sqlite"), Some("mysql")),
            CmSqlDialect::Sqlite
        );
        assert_eq!(
            resolve_cm_dialect(Some("kiwi"), Some("mysql")),
            CmSqlDialect::MySql
        );
        assert_eq!(
            resolve_cm_dialect(Some("duckdb"), None),
            CmSqlDialect::StandardSql
        );
        assert_eq!(
            resolve_cm_dialect(Some("duckdb"), Some("oracle")),
            CmSqlDialect::StandardSql
        );
        assert_eq!(CmSqlDialect::StandardSql.react_name(), "StandardSQL");
        assert_eq!(CmSqlDialect::MariaSql.react_name(), "MariaSQL");
    }
}
