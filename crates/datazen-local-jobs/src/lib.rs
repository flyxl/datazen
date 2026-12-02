//! SQLite durability for the local desktop job hosts.

mod access;
mod admission;
mod codec;
mod owner;
mod restore_projection;
mod results;
mod runtime_ops;
mod schema;
mod writes;

use std::path::Path;
use std::sync::{Arc, Mutex};

use datazen::jobs::JobClock;
use datazen::shared::error::PortError;
use rusqlite::{Connection, Transaction, TransactionBehavior};

pub use schema::{JOB_CLAIM_CLIENT_V4, JOB_SCHEMA_V2};

/// Local policy: job references remain queryable for 30 days; referenced attachment bytes
/// stay outside SQLite under their owning export destination and are never copied here.
pub const JOB_ARTIFACT_REFERENCE_TTL_SECS: i64 = 30 * 24 * 60 * 60;
pub const MAX_DURABLE_JOB_PLAN_BYTES: usize = 1024 * 1024;

pub struct SqliteJobRepository {
    conn: Arc<Mutex<Connection>>,
    clock: Arc<dyn JobClock>,
    claim_ttl_secs: i64,
}

impl SqliteJobRepository {
    pub fn new(
        conn: Arc<Mutex<Connection>>,
        clock: Arc<dyn JobClock>,
        claim_ttl_secs: i64,
    ) -> Self {
        Self {
            conn,
            clock,
            claim_ttl_secs: claim_ttl_secs.max(1),
        }
    }

    /// Open a dedicated local jobs database. The caller owns process-level
    /// startup/recovery coordination for this path.
    pub fn open(
        path: &Path,
        clock: Arc<dyn JobClock>,
        claim_ttl_secs: i64,
    ) -> Result<Self, PortError> {
        let unavailable =
            |_| PortError::BackendUnavailable("local job database is unavailable".into());
        let mut conn = Connection::open(path).map_err(unavailable)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(unavailable)?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")
            .map_err(unavailable)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(unavailable)?;
        let version: i32 = tx
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .map_err(unavailable)?;
        match version {
            0 => {
                tx.execute_batch(JOB_SCHEMA_V2).map_err(unavailable)?;
                tx.execute_batch(JOB_CLAIM_CLIENT_V4).map_err(unavailable)?;
                tx.pragma_update(None, "user_version", 1)
                    .map_err(unavailable)?;
            }
            1 => {}
            _ => {
                return Err(PortError::BackendUnavailable(
                    "unsupported local job database schema".into(),
                ))
            }
        }
        tx.commit().map_err(unavailable)?;
        Ok(Self::new(Arc::new(Mutex::new(conn)), clock, claim_ttl_secs))
    }

    pub(crate) fn with_tx<T>(
        &self,
        f: impl FnOnce(&Transaction<'_>) -> Result<T, PortError>,
    ) -> Result<T, PortError> {
        let mut conn = self.conn.lock().map_err(|_| {
            PortError::BackendUnavailable("local job database lock unavailable".into())
        })?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|_| {
                PortError::BackendUnavailable("local job database is unavailable".into())
            })?;
        let value = f(&tx)?;
        tx.commit().map_err(|_| {
            PortError::BackendUnavailable("local job database commit failed".into())
        })?;
        Ok(value)
    }

    pub(crate) fn with_read<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, PortError>,
    ) -> Result<T, PortError> {
        let conn = self.conn.lock().map_err(|_| {
            PortError::BackendUnavailable("local job database lock unavailable".into())
        })?;
        f(&conn)
    }
}
