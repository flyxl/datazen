//! Awaitable backup reads against the main database of the acquired resource.

use std::collections::BTreeMap;

use datazen_driver_api::{
    resource::{ResourceError, ResultChunk, ResultSink},
    sql_dump::stream::{self, RetainedBackupSource},
    BackupDumpOptions, ConnectionHandle, DatabaseDriver, DriverError, TableInfo, TableType,
};
use futures_util::TryStreamExt;

use super::SqliteDriver;

struct Source<'a> {
    driver: &'a SqliteDriver,
    handle: &'a ConnectionHandle,
    views: BTreeMap<String, String>,
}

#[async_trait::async_trait]
impl RetainedBackupSource for Source<'_> {
    fn driver(&self) -> &dyn DatabaseDriver {
        self.driver
    }

    async fn objects(&self) -> Result<Vec<TableInfo>, ResourceError> {
        Ok(self.driver.get_tables(self.handle, "main", None).await?)
    }

    async fn ddl(&self, object: &TableInfo) -> Result<String, ResourceError> {
        if matches!(object.table_type, TableType::View) {
            let sql = self.views.get(&object.name).ok_or_else(|| {
                DriverError::QueryFailed("SQLite backup view definition unavailable".into())
            })?;
            return Ok(format!("{sql};\n"));
        }
        Ok(self
            .driver
            .dump_table_ddl(self.handle, &object.name, "main", None)
            .await?)
    }

    async fn columns(&self, object: &TableInfo) -> Result<Vec<String>, ResourceError> {
        let schema = self
            .driver
            .get_table_schema(self.handle, &object.name, "main", None)
            .await?;
        Ok(schema
            .columns
            .into_iter()
            .map(|column| column.name)
            .collect())
    }

    async fn rows(&self, sql: &str, sink: &dyn ResultSink) -> Result<(), ResourceError> {
        let pool = {
            let pools = self.driver.pools.read().await;
            SqliteDriver::get_pool(&pools, self.handle)?.clone()
        };
        let mut rows = sqlx::query(sql).fetch(&pool);
        while let Some(row) = rows
            .try_next()
            .await
            .map_err(|_| DriverError::QueryFailed("SQLite backup row read failed".into()))?
        {
            let (_, values) = SqliteDriver::decode_rows(std::slice::from_ref(&row));
            sink.write(ResultChunk {
                statement_index: 0,
                sql: String::new(),
                rows: values,
                rows_affected: None,
            })
            .await?;
        }
        Ok(())
    }

    async fn extras(&self, _: bool, _: &dyn ResultSink) -> Result<(), ResourceError> {
        Err(
            DriverError::NotSupported("SQLite backup does not export routines or triggers".into())
                .into(),
        )
    }
}

impl SqliteDriver {
    pub(crate) async fn backup_to_sink(
        &self,
        handle: &ConnectionHandle,
        input: &serde_json::Value,
        sink: &dyn ResultSink,
    ) -> Result<(), ResourceError> {
        if input["database"].as_str() != Some("main") {
            return Err(DriverError::InvalidConfig(
                "SQLite backup requires the main database".into(),
            )
            .into());
        }
        let options: BackupDumpOptions = serde_json::from_value(input["options"].clone())
            .map_err(|_| DriverError::InvalidConfig("invalid backup options".into()))?;
        if options.create_database || options.routines || options.triggers {
            return Err(
                DriverError::NotSupported("unsupported SQLite backup option".into()).into(),
            );
        }
        let (views, indexes) = if options.data_only {
            (BTreeMap::new(), Vec::new())
        } else {
            let secondary = self.read_backup_secondary_ddl(handle, "main").await?;
            (
                secondary
                    .views
                    .into_iter()
                    .map(|ddl| (ddl.name, ddl.sql))
                    .collect(),
                secondary.indexes,
            )
        };
        let source = Source {
            driver: self,
            handle,
            views,
        };
        stream::dump(&source, "main", &options, sink).await?;
        for index in indexes {
            stream::text(sink, &format!("{};\n", index.sql)).await?;
        }
        Ok(())
    }
}
