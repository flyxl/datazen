//! Explicit opt-ins for verified operations in the bundled driver set.
//! Sharing a wire protocol alone does not authorize another engine.
use super::file;

pub const UNSUPPORTED_SERVER_PAIR: &str =
    "Server transfer currently supports PostgreSQL and MySQL in either direction.";
pub const TRANSFER_TARGETS: &[&str] = &[file::ENGINE, "postgresql", "mysql"];

#[derive(Clone, Copy)]
pub struct Server {
    pub label: &'static str,
    pub default_schema: Option<&'static str>,
    pub verify_column_modifiers: bool,
}

impl Server {
    pub fn schema<'a>(&self, configured: Option<&'a str>) -> Option<&'a str> {
        self.default_schema.map(|default| {
            configured
                .filter(|v| !v.trim().is_empty())
                .unwrap_or(default)
        })
    }

    pub fn selected_schema<'a>(
        &self,
        configured: Option<&'a str>,
        database: &str,
        requested: Option<&'a str>,
    ) -> Result<Option<&'a str>, &'static str> {
        match (self.default_schema, requested) {
            (_, None) => Ok(self.schema(configured)),
            (Some(_), Some(name)) if !name.trim().is_empty() => Ok(Some(name)),
            (None, Some(name)) if name == database => Ok(None),
            _ => Err("The selected database scope is unavailable."),
        }
    }
}

pub fn server(id: &str) -> Option<Server> {
    match id {
        "postgresql" => Some(Server {
            label: "PostgreSQL",
            default_schema: Some("public"),
            verify_column_modifiers: true,
        }),
        "mysql" => Some(Server {
            label: "MySQL",
            default_schema: None,
            verify_column_modifiers: false,
        }),
        _ => None,
    }
}

/// Workspace apps must name their own scope. A server default is not
/// an explicit schema choice by the caller.
pub fn validate_workspace_session(id: &str, schema: Option<&str>) -> Result<(), &'static str> {
    let server = server(id).ok_or("Wapp sessions support PostgreSQL and MySQL only")?;
    if server.default_schema.is_some() && schema.is_none_or(|name| name.trim().is_empty()) {
        return Err("PostgreSQL Wapp sessions require an explicit schema");
    }
    Ok(())
}

/// Transfer preambles require a real TRUNCATE operation. A driver's
/// single-table DELETE fallback is not equivalent for this plan.
pub fn validate_transfer_truncate(engine: &str) -> Result<(), &'static str> {
    if server(engine).is_some() {
        Ok(())
    } else if file::supports(engine) {
        Err("SQLite does not support Truncate + Insert. Choose Insert or Drop + Create + Insert.")
    } else {
        Err("The selected database drivers have no transfer adapter.")
    }
}

pub fn server_transfer(from: &str, to: &str) -> bool {
    matches!(
        (from, to),
        ("postgresql", "mysql") | ("mysql", "postgresql")
    )
}

pub fn requires_reverse_validation(from: &str, to: &str) -> bool {
    (from, to) == ("mysql", "postgresql")
}

pub fn index_changes(id: &str) -> bool {
    TRANSFER_TARGETS.contains(&id) || id == "mariadb"
}

/// Always qualify the file catalog so a same-name temporary table cannot
/// shadow the table under inspection.
pub fn table_qualifier<'a>(
    dialect: Option<datazen_driver_api::SqlLiteralDialect>,
    database: &'a str,
    schema: Option<&'a str>,
) -> Option<&'a str> {
    match dialect {
        Some(datazen_driver_api::SqlLiteralDialect::Sqlite) => Some(database),
        _ => schema,
    }
}

pub fn key_value(id: &str) -> bool {
    id == datazen_driver_redis::SETTINGS_KEY
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admission_is_explicit_even_for_registered_aliases() {
        for unknown in ["", "new-engine", "questdb", "mariadb", "MYSQL"] {
            assert!(server(unknown).is_none());
            assert!(!file::supports(unknown));
            assert!(!key_value(unknown));
            assert!(!server_transfer("postgresql", unknown));
        }
        assert!(validate_transfer_truncate(file::ENGINE).is_err());
        assert!(validate_transfer_truncate("unregistered").is_err());
        assert!(validate_transfer_truncate("mysql").is_ok());
        assert!(validate_transfer_truncate("postgresql").is_ok());
        assert!(index_changes("mariadb"));
        assert!(!index_changes("unknown"));
        assert!(!server_transfer("mysql", "mysql"));
        assert!(server_transfer("mysql", "postgresql"));
        assert!(server_transfer("postgresql", "mysql"));
        assert!(requires_reverse_validation("mysql", "postgresql"));
        assert!(!requires_reverse_validation("postgresql", "mysql"));
    }

    #[test]
    fn workspace_admission_never_inherits_a_default_schema() {
        for name in [None, Some(""), Some("   ")] {
            assert_eq!(
                validate_workspace_session("postgresql", name),
                Err("PostgreSQL Wapp sessions require an explicit schema")
            );
        }
        assert!(validate_workspace_session("postgresql", Some("sales")).is_ok());
        assert!(validate_workspace_session("mysql", None).is_ok());
        assert!(validate_workspace_session("mysql", Some("sales")).is_ok());
        for other in ["sqlite", "redis", "mariadb", "unknown"] {
            assert_eq!(
                validate_workspace_session(other, Some("sales")),
                Err("Wapp sessions support PostgreSQL and MySQL only")
            );
        }
    }

    #[test]
    fn scope_never_redirects_to_a_different_database() {
        let pg = server("postgresql").unwrap();
        assert_eq!(pg.schema(Some(" ")), Some("public"));
        assert_eq!(
            pg.selected_schema(Some("public"), "db", Some("sales")),
            Ok(Some("sales"))
        );
        assert!(pg.selected_schema(None, "db", Some(" ")).is_err());
        let flat = server("mysql").unwrap();
        assert_eq!(flat.selected_schema(None, "db", Some("db")), Ok(None));
        assert!(flat.selected_schema(None, "db", Some("other")).is_err());
    }
}
