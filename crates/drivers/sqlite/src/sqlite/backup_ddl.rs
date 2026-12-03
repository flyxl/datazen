//! Read portable secondary DDL from the exact SQLite catalog; never execute it.
use super::{SqliteDriver, sqlite_statement_ranges};
use datazen_driver_api::{
    ConnectionHandle, DriverError,
    sql_dump::{VerifiedBackupDdl, VerifiedBackupSecondaryDdl},
};
use sqlx::Row;

#[derive(Clone, Copy)]
enum Kind {
    Index,
    View,
}

impl SqliteDriver {
    pub(super) async fn read_backup_secondary_ddl(
        &self,
        handle: &ConnectionHandle,
        database: &str,
    ) -> Result<VerifiedBackupSecondaryDdl, DriverError> {
        let catalog = Self::quote_schema(Self::effective_database(database));
        let pools = self.pools.read().await;
        let pool = Self::get_pool(&pools, handle)?;
        let query = format!(
            "SELECT type, name, sql FROM {catalog}.sqlite_schema
             WHERE (type = 'view' OR (type = 'index' AND sql IS NOT NULL))
               AND substr(name, 1, 7) COLLATE NOCASE <> 'sqlite_'
               AND substr(tbl_name, 1, 7) COLLATE NOCASE <> 'sqlite_'
             ORDER BY type, name COLLATE BINARY"
        );
        let rows = sqlx::query(&query)
            .fetch_all(pool)
            .await
            .map_err(|error| DriverError::QueryFailed(error.to_string()))?;
        let mut result = VerifiedBackupSecondaryDdl {
            indexes: Vec::new(),
            views: Vec::new(),
        };
        for row in rows {
            let kind: String = row.get(0);
            let name: String = row.get(1);
            let sql: Option<String> = row.get(2);
            let kind = match kind.as_str() {
                "index" => Kind::Index,
                "view" => Kind::View,
                _ => return invalid_ddl(),
            };
            let sql = checked_definition(kind, sql.as_deref().unwrap_or_default())?;
            let definition = VerifiedBackupDdl { name, sql };
            match kind {
                Kind::Index => result.indexes.push(definition),
                Kind::View => result.views.push(definition),
            }
        }
        Ok(result)
    }
}

fn invalid_ddl<T>() -> Result<T, DriverError> {
    Err(DriverError::QueryFailed(
        "SQLite backup encountered unsupported or malformed index/view DDL.".into(),
    ))
}

fn checked_definition(kind: Kind, sql: &str) -> Result<String, DriverError> {
    // SQLite normalizes the leading CREATE and object-kind tokens when it
    // persists schema SQL. Do not treat arbitrary catalog text as export DDL.
    let spans = sqlite_statement_ranges(sql).map_err(|_| {
        DriverError::QueryFailed("SQLite backup cannot frame index/view DDL.".into())
    })?;
    let [span] = spans.as_slice() else {
        return invalid_ddl();
    };
    let statement = sql[span.clone()].trim();
    let mut words = statement.split_ascii_whitespace();
    if !words.next().is_some_and(|word| word.eq_ignore_ascii_case("CREATE")) {
        return invalid_ddl();
    }
    let core = words.next();
    let valid = match kind {
        Kind::Index if core.is_some_and(|word| word.eq_ignore_ascii_case("UNIQUE")) => {
            words.next().is_some_and(|word| word.eq_ignore_ascii_case("INDEX"))
        }
        Kind::Index => core.is_some_and(|word| word.eq_ignore_ascii_case("INDEX")),
        Kind::View => core.is_some_and(|word| word.eq_ignore_ascii_case("VIEW")),
    };
    if !valid || words.next().is_none() {
        return invalid_ddl();
    }
    Ok(statement.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_driver_api::{BackupDumpOptions, ConnectionConfig, DatabaseDriver};
    use sqlx::{Connection, SqliteConnection};

    #[test]
    fn sqlite_backup_definition_frames_literals_and_rejects_non_ddl() {
        let view = r#"CREATE VIEW "视;图" AS SELECT 'a;b' /* ; */"#;
        assert_eq!(checked_definition(Kind::View, view).unwrap(), view);
        let index = r#"CREATE UNIQUE INDEX "索;引" ON t(c)"#;
        assert_eq!(checked_definition(Kind::Index, index).unwrap(), index);
        assert!(checked_definition(Kind::View, index).is_err());
        assert!(checked_definition(Kind::View, "CREATE VIEW a AS SELECT 1; SELECT 2").is_err());
        assert!(checked_definition(Kind::Index, "CREATE TRIGGER r AFTER INSERT ON x BEGIN SELECT 1; END").is_err());
        assert!(checked_definition(Kind::View, "CREATE VIEW a AS SELECT 'unterminated").is_err());
        assert!(checked_definition(Kind::Index, "").is_err());
    }

    #[tokio::test]
    async fn sqlite_backup_replays_index_and_view_without_executing_source_schema() {
        let dir = std::env::temp_dir().join(format!("sqlite-backup-ddl-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let source = dir.join("source.sqlite");
        std::fs::File::create(&source).unwrap();
        let mut config: ConnectionConfig = serde_json::from_value(serde_json::json!({
            "id": "backup-test",
            "name": "backup-test",
            "databaseType": "sqlite",
            "database": source,
        })).unwrap();
        let driver = SqliteDriver::new();
        let writable = driver.connect(&config).await.unwrap();
        for sql in [
            r#"CREATE TABLE fixture(id INTEGER PRIMARY KEY, label TEXT)"#,
            r#"INSERT INTO fixture VALUES (1, 'synthetic-only-canary')"#,
            r#"CREATE UNIQUE INDEX "索;引" ON fixture(label)"#,
            r#"CREATE VIEW "视;图" AS SELECT 'a;b' AS tag, id FROM fixture /* ; */"#,
        ] {
            driver.execute(&writable, sql).await.unwrap();
        }
        driver.disconnect(writable).await.unwrap();
        let unchanged = std::fs::read(&source).unwrap();
        config.read_only = true;
        let handle = driver.connect(&config).await.unwrap();
        for (schema_only, expected_rows) in [(true, 0_i64), (false, 1)] {
            let options = BackupDumpOptions { schema_only, ..Default::default() };
            let script = driver.dump_database(&handle, "main", &options).await.unwrap();
            assert!(!script.contains("skipped DDL"));
            assert_eq!(script.contains("INSERT INTO"), !schema_only);
            assert!(script.find("CREATE TABLE").unwrap() < script.find("CREATE UNIQUE INDEX").unwrap());
            assert!(script.find("CREATE UNIQUE INDEX").unwrap() < script.find("CREATE VIEW").unwrap());
            let mut target = SqliteConnection::connect("sqlite::memory:").await.unwrap();
            for span in sqlite_statement_ranges(&script).unwrap() {
                sqlx::query(&script[span]).execute(&mut target).await.unwrap();
            }
            let count: i64 = sqlx::query_scalar(r#"SELECT count(*) FROM "视;图" WHERE tag = 'a;b'"#)
                .fetch_one(&mut target).await.unwrap();
            assert_eq!(count, expected_rows);
            let restored_label: Option<String> =
                sqlx::query_scalar("SELECT label FROM fixture WHERE id = 1")
                    .fetch_optional(&mut target).await.unwrap();
            assert_eq!(
                restored_label.as_deref(),
                if schema_only { None } else { Some("synthetic-only-canary") },
            );
            let index: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM sqlite_schema WHERE type = 'index' AND name = ?")
                .bind("索;引").fetch_one(&mut target).await.unwrap();
            assert_eq!(index, 1);
        }
        driver.disconnect(handle).await.unwrap();
        assert_eq!(std::fs::read(source).unwrap(), unchanged);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
