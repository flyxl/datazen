//! PostgreSQL transaction status on the original database and WAL timeline.

use crate::PostgresDriver;
use datazen_driver_api::{
    ConnectionHandle, DriverError, TransactionHandle, TransactionReceiptStatus,
};

const IDENTITY: &str = "(SELECT system_identifier::text FROM pg_catalog.pg_control_system()), \
    (SELECT oid::text FROM pg_catalog.pg_database WHERE datname = pg_catalog.current_database()), \
    pg_catalog.left(pg_catalog.pg_walfile_name(pg_catalog.pg_current_wal_lsn()), 8)";

impl PostgresDriver {
    pub(crate) async fn capture_transfer_receipt(
        &self,
        tx: &TransactionHandle,
    ) -> Result<Option<String>, DriverError> {
        let pinned = self
            .transactions
            .lock()
            .await
            .get(&tx.connection_id)
            .cloned()
            .ok_or_else(|| DriverError::TransactionError("Transaction is unavailable".into()))?;
        let mut conn = pinned.lock().await;
        let map_error = |error: sqlx::Error| DriverError::TransactionError(error.to_string());
        // Probe failure (old version or missing permission) must not poison
        // the write transaction that the caller is about to commit.
        sqlx::query("SAVEPOINT datazen_transfer_receipt")
            .execute(&mut **conn)
            .await
            .map_err(map_error)?;
        let sql = format!("SELECT pg_catalog.txid_current_if_assigned(), {IDENTITY}");
        let observed = sqlx::query_as::<_, (Option<i64>, String, String, String)>(&sql)
            .fetch_one(&mut **conn)
            .await;
        if observed.is_err() {
            sqlx::query("ROLLBACK TO SAVEPOINT datazen_transfer_receipt")
                .execute(&mut **conn)
                .await
                .map_err(map_error)?;
        }
        sqlx::query("RELEASE SAVEPOINT datazen_transfer_receipt")
            .execute(&mut **conn)
            .await
            .map_err(map_error)?;
        Ok(observed
            .ok()
            .and_then(|(xid, cluster, database, timeline)| {
                xid.map(|xid| format!("{cluster}:{database}:{timeline}:{xid}"))
            }))
    }

    pub(crate) async fn inspect_transfer_receipt(
        &self,
        handle: &ConnectionHandle,
        receipt: &str,
    ) -> Result<TransactionReceiptStatus, DriverError> {
        use TransactionReceiptStatus::*;
        let mut fields = receipt.split(':');
        let (Some(cluster), Some(database), Some(timeline), Some(xid), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            return Ok(Unavailable);
        };
        let Ok(xid) = xid.parse::<i64>() else {
            return Ok(Unavailable);
        };
        if xid <= 0
            || cluster.parse::<u64>().is_err()
            || database.parse::<u32>().is_err()
            || timeline.len() != 8
            || !timeline.bytes().all(|byte| byte.is_ascii_hexdigit())
        {
            return Ok(Unavailable);
        }
        let pool = {
            let pools = self.pools.read().await;
            Self::get_pool(&pools, handle)?.clone()
        };
        let sql = format!(
            "SELECT CASE WHEN pg_catalog.pg_is_in_recovery() THEN NULL \
             WHEN ROW({IDENTITY}) = ROW($1::text, $2::text, $3::text) \
             THEN pg_catalog.txid_status($4) END"
        );
        let result = sqlx::query_scalar::<_, Option<String>>(&sql)
            .bind(cluster)
            .bind(database)
            .bind(timeline)
            .bind(xid)
            .fetch_one(&pool)
            .await;
        Ok(match result.ok().flatten().as_deref() {
            Some("committed") => Committed,
            Some("aborted") => Aborted,
            Some("in progress") => InProgress,
            _ => Unavailable,
        })
    }
}
