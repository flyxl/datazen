use crate::postgres::PostgresDriver;
use datazen_driver_api::{
    session::TransactionState, verified_table_read::VerifiedTableRead, ConnectionHandle,
    DriverError, QueryStreamCallback, QueryStreamEvent,
};
use sqlx::Connection;
use std::time::Instant;

fn unavailable() -> DriverError {
    DriverError::InvalidConfig(
        "The verified physical PostgreSQL table or immediate primary key is unavailable.".into(),
    )
}

impl PostgresDriver {
    pub(crate) async fn stream_verified_table_read_impl(
        &self,
        handle: &ConnectionHandle,
        read: VerifiedTableRead<'_>,
        callback: QueryStreamCallback,
    ) -> Result<(), DriverError> {
        read.check_cancel()?;
        let exact = read.exact_relation(self)?;
        let database = read.target.database().ok_or_else(unavailable)?;
        let schema = read.target.schema().ok_or_else(unavailable)?;
        let table = read.expected_schema.table_name.as_str();
        let mut connection = crate::session_connection::for_session(self, handle, database).await?;
        let (actual_database, pid): (String, i32) =
            sqlx::query_as("SELECT current_database()::text, pg_catalog.pg_backend_pid()")
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
        if actual_database != database
            || connection.is_in_transaction()
            || self
                .read_fixed_transaction_state(handle, pid, &mut connection)
                .await?
                != TransactionState::Idle
        {
            return Err(unavailable());
        }
        read.check_cancel()?;
        let start = Instant::now();
        let mut transaction = connection
            .begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY")
            .await
            .map_err(|_| unavailable())?;
        sqlx::query(&format!("LOCK TABLE {exact} IN ACCESS SHARE MODE"))
            .execute(&mut *transaction)
            .await
            .map_err(|_| unavailable())?;
        let key_proven: bool = sqlx::query_scalar(
            r#"SELECT EXISTS (
                SELECT 1 FROM pg_catalog.pg_class c
                JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                JOIN pg_catalog.pg_index i ON i.indrelid = c.oid
                JOIN pg_catalog.pg_constraint k ON k.conrelid = c.oid AND k.conindid = i.indexrelid
                WHERE n.nspname = $1 AND c.relname = $2 AND c.relkind = 'r'
                  AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_inherits inh WHERE inh.inhparent = c.oid OR inh.inhrelid = c.oid)
                  AND c.relpersistence <> 't'
                  AND i.indisprimary AND i.indisunique AND i.indisvalid AND i.indisready AND i.indimmediate
                  AND k.contype = 'p' AND NOT k.condeferrable AND k.convalidated
            )"#,
        )
        .bind(schema)
        .bind(table)
        .fetch_one(&mut *transaction)
        .await
        .map_err(|_| unavailable())?;
        if !key_proven {
            return Err(unavailable());
        }
        let before = self
            .table_schema_exact_on_connection(&mut transaction, table, Some(schema))
            .await?;
        read.require_schema(&before)?;
        if let Err(error) = Self::stream_statement_with_null_provenance(
            &mut transaction,
            read.sql,
            None,
            0,
            &callback,
            true,
            Some(read.cancelled),
        )
        .await
        {
            transaction.rollback().await.map_err(|_| unavailable())?;
            return Err(error);
        }
        if read.check_cancel().is_err() {
            transaction.rollback().await.map_err(|_| unavailable())?;
            return Err(DriverError::QueryCancelled);
        }
        let after = self
            .table_schema_exact_on_connection(&mut transaction, table, Some(schema))
            .await?;
        read.require_schema(&after)?;
        transaction.rollback().await.map_err(|_| unavailable())?;
        callback(QueryStreamEvent::Done {
            total_time_ms: start.elapsed().as_millis() as u64,
        });
        Ok(())
    }
}
