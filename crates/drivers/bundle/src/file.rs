//! Services bound to the bundled local database format. Identity proofs and
//! reviewed imports always use the same provider as the registered factory.
use datazen_driver_api::{ConnectionConfig, DatabaseDriver, Value};
use datazen_driver_sqlite::{ImportOutcome, SqliteDriver};
use std::sync::Arc;

pub mod backup;

#[cfg(all(target_os = "linux", feature = "projection"))]
pub use datazen_driver_sqlite::{
    preflight_retained_main_integer_projection, read_retained_main_integer_projection,
    ProjectionMainProof,
};
pub use datazen_driver_sqlite::{
    probe_existing_read_only, seed_sample_file, sqlite_existing_file_identity as identity,
    sqlite_statement_ranges as statement_ranges, CsvImportTarget,
    ExistingSqliteReadOnlyProbe as ReadOnlyProbe, ImportExecution, ImportFailure,
};
#[cfg(feature = "retained-page")]
pub use datazen_driver_sqlite::{
    SqliteRetainedMainPage as RetainedPage, SqliteRetainedMainRead as RetainedRead,
    SqliteRetainedTemporalCell as TemporalCell,
    SqliteRetainedTemporalDeclaration as TemporalDeclaration,
};

pub fn driver() -> Arc<dyn DatabaseDriver> {
    datazen_driver_sqlite::factory().create()
}

pub fn sync_source() -> Arc<dyn datazen_driver_api::SyncSourceAdapter> {
    Arc::new(datazen_driver_sqlite::SqliteSyncAdapter)
}

pub const NAME: &str = "SQLite";
pub const ENGINE: &str = "sqlite";
pub const SCHEMA_CHANGED: &str =
    "A selected SQLite schema changed. Compare again and review a new plan.";
pub const TRANSFER_FAILED: &str = "SQLite Data Transfer failed before reporting a commit.";
pub const WRONG_CATALOG: &str = "Select the main database of the SQLite connection.";

pub const CATALOG: &str = "main";

/// File sources have a single, bounded comparison read and no write phase.
pub const SYNC_READ_ONLY: &str = "SQLite Data Sync is read-only.";
pub fn sync_row_limit_message(limit: u32) -> String {
    format!("SQLite Data Sync supports at most {limit} rows in each table.")
}

pub fn supports(engine: &str) -> bool {
    engine == ENGINE
}

pub fn validate_transfer_profile(config: ConnectionConfig) -> Result<ConnectionConfig, String> {
    if !supports(&config.database_type) {
        return Err("These native tools currently support SQLite files only.".into());
    }
    let existing = config.database.as_deref().is_some_and(|path| {
        !path.chars().any(|ch| matches!(ch, '?' | '#' | '%'))
            && std::path::Path::new(path).is_file()
    });
    if !existing {
        return Err("Choose an existing local SQLite file without URI options.".into());
    }
    Ok(config)
}

pub const NAMED_FILE_CHANGED: &str =
    "The selected SQLite file changed. Select the connection again.";

pub fn configured_file_identity(config: &ConnectionConfig) -> Result<String, String> {
    let path = config.database.as_deref().ok_or(NAMED_FILE_CHANGED)?;
    identity(std::path::Path::new(path)).map_err(|_| NAMED_FILE_CHANGED.into())
}

pub fn validate_named_file(config: &ConnectionConfig, expected: &str) -> Result<(), String> {
    let actual = configured_file_identity(config)?;
    if actual != expected {
        return Err(NAMED_FILE_CHANGED.into());
    }
    Ok(())
}

pub const DRIVER_UNAVAILABLE: &str = "The SQLite driver is unavailable.";
pub const IDENTITY_UNAVAILABLE: &str = "Could not verify the SQLite file identity.";
pub const OPEN_FAILED: &str = "Could not open the selected SQLite database.";

pub fn transferable_index(name: &str) -> bool {
    !name.starts_with("sqlite_autoindex_")
}

/// The driver creates synthetic names for anonymous CHECK constraints. A user
/// name in this namespace is indistinguishable in a comparison snapshot.
pub fn ambiguous_check_name(lowercase_name: &str) -> bool {
    lowercase_name
        .strip_prefix("sqlite_check_")
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Admission only. The execution handle still verifies the primary key and
/// the table shape before reading any rows.
pub fn supports_ordered_projection(catalog: &str, table: &str, key: &str) -> bool {
    catalog.eq_ignore_ascii_case(CATALOG)
        && !table
            .as_bytes()
            .get(..7)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"sqlite_"))
        && !["rowid", "_rowid_", "oid"]
            .iter()
            .any(|alias| key.eq_ignore_ascii_case(alias))
}

pub const REBUILD_OPERATION: &str = "sqlite-table-rebuild";
pub const REBUILD_LIMIT: &str =
    "This window cannot verify every object that depends on a rebuilt SQLite table.";

/// Keep the reviewed target together with its connection and table. Neither
/// write path accepts a replacement destination after inspection.
pub struct CsvImport {
    config: ConnectionConfig,
    table: String,
    target: CsvImportTarget,
}

impl CsvImport {
    pub async fn inspect(config: ConnectionConfig, table: &str) -> Result<Self, String> {
        let target = SqliteDriver::inspect_csv_import_target(&config, table).await?;
        Ok(Self {
            config,
            table: table.to_owned(),
            target,
        })
    }

    pub fn target(&self) -> &CsvImportTarget {
        &self.target
    }

    pub async fn append(self, columns: &[String], rows: &[Vec<Value>]) -> Result<usize, String> {
        SqliteDriver::append_reviewed_csv(&self.config, &self.table, &self.target, columns, rows)
            .await
    }

    pub async fn execute(
        self,
        columns: &[String],
        rows: &[Vec<Value>],
        execution: ImportExecution,
        cancelled: impl Fn() -> bool,
        progress: impl Fn(usize, &ImportOutcome),
    ) -> Result<ImportOutcome, String> {
        SqliteDriver::import_reviewed_rows(
            &self.config,
            &self.table,
            &self.target,
            columns,
            rows,
            execution,
            cancelled,
            progress,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_check_names_require_a_nonempty_decimal_suffix() {
        for name in ["sqlite_check_0", "sqlite_check_012"] {
            assert!(ambiguous_check_name(name));
        }
        for name in [
            "sqlite_check_",
            "sqlite_check_-1",
            "sqlite_check_3a",
            "check_1",
        ] {
            assert!(!ambiguous_check_name(name));
        }
    }

    #[test]
    fn ordered_projection_rejects_internal_tables_and_implicit_row_keys() {
        assert!(supports_ordered_projection("MAIN", "Sales", "id"));
        assert!(supports_ordered_projection("main", "sqlite", "order_id"));
        assert!(!supports_ordered_projection("other", "Sales", "id"));
        assert!(!supports_ordered_projection("main", "SQLite_Schema", "id"));
        for key in ["ROWID", "_rowId_", "oid"] {
            assert!(!supports_ordered_projection("main", "Sales", key));
        }
    }
}
