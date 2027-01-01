//! Data Sync pairing: Direct same-family only. IR / heterogeneous → Transfer.

use crate::migration::data_sync::sync_pairing::{
    normalize_sync_family, resolve_sync_pairing, SyncPairing,
};

use super::error::DataSyncError;

/// Families implemented for Data Synchronization V1 (P0).
pub const V1_FAMILIES: &[&str] = &["mysql", "postgresql", "sqlserver"];

pub fn is_v1_family(family: &str) -> bool {
    V1_FAMILIES.contains(&family)
}

/// Require same dialect family and a V1-supported SQL family.
/// Cross-family SQL is Transfer, not Sync.
pub fn require_data_sync_family(
    source_db_type: &str,
    target_db_type: &str,
) -> Result<String, DataSyncError> {
    match resolve_sync_pairing(source_db_type, target_db_type) {
        SyncPairing::Direct { family } => {
            if is_v1_family(&family) {
                Ok(family)
            } else {
                Err(DataSyncError::incompatible(format!(
                    "Data Synchronization for family '{family}' is not available in V1"
                )))
            }
        }
        SyncPairing::Ir => Err(DataSyncError::incompatible(format!(
            "heterogeneous pair {} → {} is Data Transfer, not Data Synchronization",
            source_db_type, target_db_type
        ))),
        SyncPairing::Unsupported { reason } => Err(DataSyncError::incompatible(reason)),
    }
}

pub fn family_of(db_type: &str) -> String {
    normalize_sync_family(db_type)
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataSyncPairingView {
    pub path: String,
    pub supported: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// UI/IPC view: only V1 Direct families are selectable for Data Sync.
pub fn classify_data_sync_pair(source_db_type: &str, target_db_type: &str) -> DataSyncPairingView {
    match resolve_sync_pairing(source_db_type, target_db_type) {
        SyncPairing::Direct { family } if is_v1_family(&family) => DataSyncPairingView {
            path: "direct".into(),
            supported: true,
            family: Some(family),
            reason: None,
        },
        SyncPairing::Direct { family } => DataSyncPairingView {
            path: "direct".into(),
            supported: false,
            family: Some(family.clone()),
            reason: Some(format!(
                "Data Synchronization for family '{family}' is not available in V1"
            )),
        },
        SyncPairing::Ir => DataSyncPairingView {
            path: "ir".into(),
            supported: false,
            family: None,
            reason: Some(format!(
                "heterogeneous pair {source_db_type} → {target_db_type} is Data Transfer, not Data Synchronization"
            )),
        },
        SyncPairing::Unsupported { reason } => DataSyncPairingView {
            path: "unsupported".into(),
            supported: false,
            family: None,
            reason: Some(reason),
        },
    }
}

#[cfg(test)]
mod tests;
