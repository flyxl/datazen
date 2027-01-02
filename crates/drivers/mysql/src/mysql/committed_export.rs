use super::MysqlDriver;
use datazen_driver_api::{
    verified_table_read::{CommittedExportIdentity, VerifiedSqlUpdateSource, VerifiedTableRead},
    ConnectionHandle, DriverError, QueryStreamCallback, QueryStreamEvent, SqlTarget, Value,
};
use sqlx::{Connection, Row, ValueRef};
use std::time::Instant;

fn unavailable() -> DriverError {
    DriverError::InvalidConfig(
        "The committed physical MySQL table or complete key could not be verified.".into(),
    )
}

#[derive(Clone, Copy)]
pub(super) enum ExactCell {
    Signed,
    Unsigned,
    Text,
    Bytes,
}

fn cell_codec(declaration: &str) -> Option<ExactCell> {
    let lower = declaration.to_ascii_lowercase();
    match lower.split(['(', ' ']).next()? {
        "tinyint" | "smallint" | "mediumint" | "int" | "integer" | "bigint" => {
            Some(if lower.contains("unsigned") {
                ExactCell::Unsigned
            } else {
                ExactCell::Signed
            })
        }
        "char" | "varchar" | "tinytext" | "text" | "mediumtext" | "longtext" => {
            Some(ExactCell::Text)
        }
        "binary" | "varbinary" | "tinyblob" | "blob" | "mediumblob" | "longblob" => {
            Some(ExactCell::Bytes)
        }
        _ => None,
    }
}

pub(super) fn decode_row(row: &sqlx::mysql::MySqlRow, codecs: &[ExactCell]) -> Vec<Option<Value>> {
    codecs
        .iter()
        .enumerate()
        .map(|(index, codec)| {
            let raw = row.try_get_raw(index).ok()?;
            if raw.is_null() {
                return Some(Value::Null);
            }
            match codec {
                ExactCell::Signed => row.try_get::<i64, _>(index).ok().map(Value::Integer),
                ExactCell::Unsigned => row
                    .try_get::<u64, _>(index)
                    .ok()
                    .and_then(|value| i64::try_from(value).ok())
                    .map(Value::Integer),
                ExactCell::Text => row.try_get::<String, _>(index).ok().map(Value::String),
                ExactCell::Bytes => row.try_get::<Vec<u8>, _>(index).ok().map(Value::Bytes),
            }
        })
        .collect()
}

fn literal_database(target: SqlTarget<'_>) -> Result<&str, DriverError> {
    if target.schema.is_some() {
        return Err(unavailable());
    }
    target
        .database()
        .filter(|name| Some(*name) == target.database)
        .ok_or_else(unavailable)
}

impl MysqlDriver {
    pub(crate) async fn committed_export_identity_on(
        connection: &mut sqlx::MySqlConnection,
    ) -> Result<CommittedExportIdentity, DriverError> {
        let (server, user, role): (String, String, String) =
            sqlx::query_as("SELECT CAST(@@server_uuid AS CHAR), CURRENT_USER(), CURRENT_ROLE()")
                .fetch_one(connection)
                .await
                .map_err(|_| unavailable())?;
        if server.is_empty() || user.is_empty() || role.is_empty() {
            return Err(unavailable());
        }
        Ok(CommittedExportIdentity::from_observed(
            "mysql".into(),
            vec![server, user, role],
        ))
    }

    pub(crate) async fn committed_export_schema_owned(
        &self,
        handle: &ConnectionHandle,
        identity: &CommittedExportIdentity,
        table: &str,
        target: SqlTarget<'_>,
    ) -> Result<VerifiedSqlUpdateSource, DriverError> {
        let database = literal_database(target)?;
        if table.is_empty() || self.is_mariadb {
            return Err(unavailable());
        }
        let mut connection = crate::session_connection::for_session(self, handle).await?;
        if !connection.is_pinned()
            || &Self::committed_export_identity_on(&mut connection).await? != identity
        {
            return Err(unavailable());
        }
        let schema = self
            .table_schema_exact_on_connection(&mut connection, table, database)
            .await?;
        if schema.table_name != table {
            return Err(unavailable());
        }
        Ok(VerifiedSqlUpdateSource {
            schema,
            relation_sql: Self::exact_table_ref(database, table),
        })
    }

    pub(crate) fn committed_full_select(
        &self,
        read: VerifiedTableRead<'_>,
    ) -> Result<String, DriverError> {
        let database = literal_database(read.target)?;
        let exact = Self::exact_table_ref(database, &read.expected_schema.table_name);
        read.require_exact_projection(self, &exact)?;
        let keys = &read.expected_schema.primary_keys;
        let columns = read.projected_columns;
        if read.require_complete_key_domain
            || keys.is_empty()
            || keys.iter().any(|key| !columns.contains(key))
            || !columns.iter().any(|column| !keys.contains(column))
            || columns
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len()
                != columns.len()
        {
            return Err(unavailable());
        }
        let quoted = columns
            .iter()
            .map(|column| Self::quote_identifier(column))
            .collect::<Vec<_>>()
            .join(", ");
        let canonical = format!("SELECT {quoted} FROM {exact}");
        if read.sql != canonical {
            return Err(unavailable());
        }
        Ok(canonical)
    }

    pub(crate) async fn stream_committed_export_owned(
        &self,
        handle: &ConnectionHandle,
        identity: &CommittedExportIdentity,
        read: VerifiedTableRead<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), DriverError> {
        read.check_cancel()?;
        let database = literal_database(read.target)?;
        let table = read.expected_schema.table_name.as_str();
        let exact = Self::exact_table_ref(database, table);
        let canonical = self.committed_full_select(read)?;
        let mut connection = crate::session_connection::for_session(self, handle).await?;
        if self.is_mariadb
            || !connection.is_pinned()
            || &Self::committed_export_identity_on(&mut connection).await? != identity
        {
            return Err(unavailable());
        }
        read.check_cancel()?;
        Self::execute_text_on_conn(&mut connection, "SET SESSION lock_wait_timeout = 5")
            .await
            .map_err(|_| unavailable())?;
        Self::execute_text_on_conn(
            &mut connection,
            "SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY",
        )
        .await
        .map_err(|_| unavailable())?;
        let started = Instant::now();
        let mut transaction = connection
            .begin_with("START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY")
            .await
            .map_err(|_| unavailable())?;
        let result = async {
            if !sqlx::query("SHOW WARNINGS").fetch_all(&mut *transaction).await.map_err(|_| unavailable())?.is_empty() {
                return Err(unavailable());
            }
            sqlx::query(&format!("{canonical} LIMIT 0")).fetch_all(&mut *transaction).await.map_err(|_| unavailable())?;
            let create = sqlx::query(&format!("SHOW CREATE TABLE {exact}")).fetch_one(&mut *transaction).await.map_err(|_| unavailable())?;
            let definition: String = create.try_get(1).map_err(|_| unavailable())?;
            if !definition.starts_with("CREATE TABLE ") {
                return Err(unavailable());
            }
            let base: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM information_schema.tables WHERE BINARY TABLE_SCHEMA = BINARY ? AND BINARY TABLE_NAME = BINARY ? AND TABLE_TYPE = 'BASE TABLE' AND ENGINE = 'InnoDB'")
                .bind(database).bind(table).fetch_one(&mut *transaction).await.map_err(|_| unavailable())?;
            if base != 1 {
                return Err(unavailable());
            }
            let actual_keys = sqlx::query("SELECT CAST(SEQ_IN_INDEX AS UNSIGNED) AS SEQ_IN_INDEX, COLUMN_NAME, CAST(SUB_PART AS UNSIGNED) AS SUB_PART, CAST(NON_UNIQUE AS UNSIGNED) AS NON_UNIQUE FROM information_schema.statistics WHERE BINARY TABLE_SCHEMA = BINARY ? AND BINARY TABLE_NAME = BINARY ? AND INDEX_NAME = 'PRIMARY' ORDER BY SEQ_IN_INDEX")
                .bind(database).bind(table).fetch_all(&mut *transaction).await.map_err(|_| unavailable())?;
            let before = self.table_schema_exact_on_connection(&mut transaction, table, database).await?;
            read.require_schema(&before)?;
            if actual_keys.len() != before.primary_keys.len() || actual_keys.is_empty() {
                return Err(unavailable());
            }
            for (index, (key, name)) in actual_keys.iter().zip(&before.primary_keys).enumerate() {
                let ordinal: u64 = key.try_get("SEQ_IN_INDEX").map_err(|_| unavailable())?;
                let actual: Option<String> = key.try_get("COLUMN_NAME").map_err(|_| unavailable())?;
                let prefix: Option<u64> = key.try_get("SUB_PART").map_err(|_| unavailable())?;
                let non_unique: u64 = key.try_get("NON_UNIQUE").map_err(|_| unavailable())?;
                if ordinal != index as u64 + 1 || actual.as_deref() != Some(name.as_str()) || prefix.is_some() || non_unique != 0 {
                    return Err(unavailable());
                }
            }
            let codecs = read.projected_columns.iter().map(|name| {
                let column = before.columns.iter().find(|column| &column.name == name).ok_or_else(unavailable)?;
                cell_codec(&column.data_type).ok_or_else(unavailable)
            }).collect::<Result<Vec<_>,_>>()?;
            let character_columns = sqlx::query("SELECT COLUMN_NAME, CHARACTER_SET_NAME FROM information_schema.columns WHERE BINARY TABLE_SCHEMA = BINARY ? AND BINARY TABLE_NAME = BINARY ?")
                .bind(database).bind(table).fetch_all(&mut *transaction).await.map_err(|_| unavailable())?;
            for (name, codec) in read.projected_columns.iter().zip(&codecs) {
                if matches!(codec, ExactCell::Text) {
                    if !character_columns.iter().any(|column| column.try_get::<String,_>("COLUMN_NAME").ok().as_deref() == Some(name.as_str())
                        && column.try_get::<Option<String>,_>("CHARACTER_SET_NAME").ok().flatten().as_deref() == Some("utf8mb4")) {
                        return Err(unavailable());
                    }
                }
            }
            Self::stream_statement_with_export_codec(&mut transaction, &canonical, None, 0, &callback, Some(&codecs), Some(read.cancelled)).await?;
            read.check_cancel()?;
            let after = self.table_schema_exact_on_connection(&mut transaction, table, database).await?;
            read.require_schema(&after)?;
            Ok::<(), DriverError>(())
        }.await;
        transaction.rollback().await.map_err(|_| unavailable())?;
        result?;
        callback(QueryStreamEvent::Done {
            total_time_ms: started.elapsed().as_millis() as u64,
        });
        Ok(())
    }
}
