//! Dialect-aware transaction scope for DDL and DML operations.

use datazen_driver_api::{
    ConnectionHandle, DatabaseDriver, DdlAtomicity, SchemaMigration, SqlTarget, TransactionHandle,
};

/// Dialect-aware transaction scope.
///
/// Manages BEGIN/COMMIT/ROLLBACK lifecycle based on the driver's DDL atomicity.
/// For transactional dialects (PG), wraps operations in a real transaction.
/// For auto-commit dialects (MySQL), operations execute without wrapping.
#[allow(dead_code)]
pub struct TransactionScope<'a> {
    driver: &'a dyn DatabaseDriver,
    handle: &'a ConnectionHandle,
    atomicity: DdlAtomicity,
    tx: Option<TransactionHandle>,
    /// The database this scope writes to. PostgreSQL binds a transaction to the
    /// one connection it holds, so a statement aimed at a different database
    /// must be refused rather than run against the wrong catalog.
    target: SqlTarget<'a>,
}

#[allow(dead_code)]
impl<'a> TransactionScope<'a> {
    /// Begin a transaction scope. For transactional drivers, calls BEGIN.
    pub async fn begin(
        driver: &'a dyn DatabaseDriver,
        handle: &'a ConnectionHandle,
    ) -> Result<Self, String> {
        Self::begin_at(driver, handle, SqlTarget::new(None, None)).await
    }

    /// Begin a scope bound to an explicit target.
    pub async fn begin_at(
        driver: &'a dyn DatabaseDriver,
        handle: &'a ConnectionHandle,
        target: SqlTarget<'a>,
    ) -> Result<Self, String> {
        // The atomicity decision is a structural-migration rule, read through
        // the narrow SchemaMigration contract; BEGIN/COMMIT stay on the
        // driver's resource lifecycle.
        let atomicity = datazen_driver_api::LegacySchemaMigration::new(driver).ddl_atomicity();
        let tx = if matches!(atomicity, DdlAtomicity::Transactional) {
            Some(
                driver
                    .begin_transaction(handle)
                    .await
                    .map_err(|e| e.to_string())?,
            )
        } else {
            None
        };
        Ok(Self {
            driver,
            handle,
            atomicity,
            tx,
            target,
        })
    }

    /// Commit the transaction. No-op for auto-commit dialects.
    pub async fn commit(mut self) -> Result<(), String> {
        if let Some(tx) = self.tx.take() {
            self.driver.commit(tx).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Rollback the transaction. No-op for auto-commit dialects.
    ///
    /// A driver that cannot confirm the rollback has left the transaction in
    /// an unknown state, so the caller is told — exactly as `commit` does.
    /// Swallowing it reported a clean rollback for a transaction that may still
    /// be open, and `schema_diff/deploy.rs` already treats the failure as
    /// `DeployStatus::Unknown` when it sees one.
    pub async fn rollback(mut self) -> Result<(), String> {
        if let Some(tx) = self.tx.take() {
            self.driver.rollback(tx).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Whether this scope is actually transactional.
    pub fn is_transactional(&self) -> bool {
        self.tx.is_some()
    }

    /// Get the atomicity mode.
    pub fn atomicity(&self) -> DdlAtomicity {
        self.atomicity
    }

    /// Execute a SQL statement within this transaction scope.
    pub async fn execute(&self, sql: &str) -> Result<u64, String> {
        self.driver
            .execute_at(self.handle, sql, self.target)
            .await
            .map_err(|e| e.to_string())
    }
}

impl Drop for TransactionScope<'_> {
    fn drop(&mut self) {
        if self.tx.is_some() {
            tracing::warn!("TransactionScope dropped without commit/rollback");
        }
    }
}

#[cfg(test)]
mod tests;
