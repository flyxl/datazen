//! Retired overwrite-copy path (DROP + CREATE + INSERT). Not Data Synchronization.

use super::error::DataSyncError;

pub const OVERWRITE_COPY_RETIRED: &str = "overwrite copy is no longer Data Synchronization; \
use Diff Sync (identical structure and primary key) or Data Transfer";

pub fn refuse_overwrite_copy() -> DataSyncError {
    DataSyncError::validation(OVERWRITE_COPY_RETIRED)
}

pub fn is_overwrite_copy_retired_message(msg: &str) -> bool {
    msg.contains("overwrite copy is no longer Data Synchronization")
}

#[cfg(test)]
mod tests;
