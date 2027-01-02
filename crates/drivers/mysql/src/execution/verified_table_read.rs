use crate::MysqlDriver;
use datazen_driver_api::{
    session::TransactionState, verified_table_read::VerifiedTableRead, ConnectionHandle,
    DriverError, QueryStreamCallback, QueryStreamEvent,
};
use sqlx::{Connection, Row};
use std::time::Instant;

fn unavailable() -> DriverError {
    DriverError::InvalidConfig(
        "The verified physical MySQL table or idle session is unavailable.".into(),
    )
}

impl MysqlDriver {
    pub(crate) async fn stream_verified_table_read_impl(
        &self,
        handle: &ConnectionHandle,
        read: VerifiedTableRead<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), DriverError> {
        let exact = read.exact_relation(self)?;
        let database = read.target.database().ok_or_else(unavailable)?;
        let table = read.expected_schema.table_name.as_str();
        let mut connection = crate::session_connection::for_session(self, handle).await?;
        let (id, autocommit): (u64, i64) =
            sqlx::query_as("SELECT CONNECTION_ID(), @@session.autocommit")
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
        if connection.is_pinned()
            && self.fixed_sessions.read().await.get(&handle.id).copied() != Some(id)
        {
            return Err(DriverError::SessionLost);
        }
        if autocommit != 1
            || connection.is_in_transaction()
            || self
                .observed_transaction_state(handle, id, &mut connection)
                .await?
                != Some(TransactionState::Idle)
        {
            return Err(unavailable());
        }
        let isolation: String = sqlx::query_scalar(if self.is_mariadb {
            "SELECT @@session.tx_isolation"
        } else {
            "SELECT @@session.transaction_isolation"
        })
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
        if !isolation.eq_ignore_ascii_case("REPEATABLE-READ") {
            return Err(unavailable());
        }
        let start = Instant::now();
        let mut transaction = connection
            .begin_with("START TRANSACTION WITH CONSISTENT SNAPSHOT, READ ONLY")
            .await
            .map_err(|_| unavailable())?;
        let columns = read
            .projected_columns
            .iter()
            .map(|column| Self::quote_identifier(column))
            .collect::<Vec<_>>()
            .join(", ");
        sqlx::query(&format!("SELECT {columns} FROM {exact} LIMIT 0"))
            .fetch_all(&mut *transaction)
            .await
            .map_err(|_| unavailable())?;
        let create = sqlx::query(&format!("SHOW CREATE TABLE {exact}"))
            .fetch_one(&mut *transaction)
            .await
            .map_err(|_| unavailable())?;
        let create: String = create.try_get(1).map_err(|_| unavailable())?;
        if !create.starts_with("CREATE TABLE ") {
            return Err(unavailable());
        }
        let base: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM information_schema.tables WHERE BINARY TABLE_SCHEMA = BINARY ? AND BINARY TABLE_NAME = BINARY ? AND TABLE_TYPE = 'BASE TABLE' AND ENGINE = 'InnoDB'",
        )
        .bind(database)
        .bind(table)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|_| unavailable())?;
        if base != 1 {
            return Err(unavailable());
        }
        let keys = sqlx::query(
            "SELECT CAST(SEQ_IN_INDEX AS UNSIGNED) AS SEQ_IN_INDEX, COLUMN_NAME, CAST(SUB_PART AS UNSIGNED) AS SUB_PART, CAST(NON_UNIQUE AS UNSIGNED) AS NON_UNIQUE FROM information_schema.statistics WHERE BINARY TABLE_SCHEMA = BINARY ? AND BINARY TABLE_NAME = BINARY ? AND INDEX_NAME = 'PRIMARY' ORDER BY SEQ_IN_INDEX",
        )
        .bind(database)
        .bind(table)
        .fetch_all(&mut *transaction)
        .await
        .map_err(|_| unavailable())?;
        if keys.len() != read.expected_schema.primary_keys.len() || keys.is_empty() {
            return Err(unavailable());
        }
        for (index, (key, expected)) in keys
            .iter()
            .zip(&read.expected_schema.primary_keys)
            .enumerate()
        {
            let ordinal: u64 = key.try_get("SEQ_IN_INDEX").map_err(|_| unavailable())?;
            let column: Option<String> = key.try_get("COLUMN_NAME").map_err(|_| unavailable())?;
            let prefix: Option<u64> = key.try_get("SUB_PART").map_err(|_| unavailable())?;
            let non_unique: u64 = key.try_get("NON_UNIQUE").map_err(|_| unavailable())?;
            if ordinal != index as u64 + 1
                || column.as_deref() != Some(expected.as_str())
                || prefix.is_some()
                || non_unique != 0
            {
                return Err(unavailable());
            }
        }
        let before = self
            .table_schema_exact_on_connection(&mut transaction, table, database)
            .await?;
        read.require_schema(&before)?;
        Self::stream_one_statement(&mut transaction, read.sql, None, 0, &callback).await?;
        let after = self
            .table_schema_exact_on_connection(&mut transaction, table, database)
            .await?;
        read.require_schema(&after)?;
        transaction.rollback().await.map_err(|_| unavailable())?;
        callback(QueryStreamEvent::Done {
            total_time_ms: start.elapsed().as_millis() as u64,
        });
        Ok(())
    }
}
