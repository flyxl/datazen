//! Errors for the Data Synchronization domain (not Transfer / Schema Diff).

use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DataSyncError {
    #[error("{0}")]
    Validation(String),
    #[error("{0}")]
    Conflict(String),
    #[error("illegal phase transition: {from:?} → {to:?}")]
    IllegalTransition { from: String, to: String },
    #[error("{0}")]
    Incompatible(String),
    #[error("{0}")]
    Cancelled(String),
    /// The database rejected a target statement while the batch transaction
    /// was still open. The caller must confirm rollback before reporting it.
    #[error("{0}")]
    StatementFailed(String),
    /// The request failed before a transaction could issue any target writes.
    #[error("{0}")]
    NotStarted(String),
    /// A write or transaction-finalization request may have reached the target,
    /// but no confirmed commit or rollback result is available.
    #[error("{0}")]
    OutcomeUnknown(String),
}

impl DataSyncError {
    pub fn validation(msg: impl Into<String>) -> Self {
        Self::Validation(msg.into())
    }

    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::Conflict(msg.into())
    }

    pub fn incompatible(msg: impl Into<String>) -> Self {
        Self::Incompatible(msg.into())
    }

    pub fn cancelled(msg: impl Into<String>) -> Self {
        Self::Cancelled(msg.into())
    }

    pub fn statement_failed(msg: impl Into<String>) -> Self {
        Self::StatementFailed(msg.into())
    }

    pub fn not_started(msg: impl Into<String>) -> Self {
        Self::NotStarted(msg.into())
    }

    pub fn outcome_unknown(msg: impl Into<String>) -> Self {
        Self::OutcomeUnknown(msg.into())
    }
}

#[cfg(test)]
mod tests;
