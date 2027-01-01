//! Data Transfer pairing: SQL Direct + IR; cross-category forbidden.

use crate::migration::data_transfer::transfer::pairing::{resolve_sync_pairing, SyncPairing};
use datazen_driver_api::normalize_driver_id;

use super::error::TransferError;
use super::model::TransferPairingView;

pub fn classify_transfer_pair(source: &str, target: &str) -> TransferPairingView {
    match resolve_transfer_pairing(source, target) {
        SyncPairing::Direct { family } => TransferPairingView {
            path: "direct".into(),
            supported: true,
            family: Some(family),
            reason: None,
        },
        SyncPairing::Ir => TransferPairingView {
            path: "ir".into(),
            supported: true,
            family: None,
            reason: None,
        },
        SyncPairing::Unsupported { reason } => TransferPairingView {
            path: "unsupported".into(),
            supported: false,
            family: None,
            reason: Some(reason),
        },
    }
}

pub fn enforce_transfer_pairing(source: &str, target: &str) -> Result<SyncPairing, TransferError> {
    match resolve_transfer_pairing(source, target) {
        SyncPairing::Unsupported { reason } => Err(TransferError::unsupported(reason)),
        ok @ (SyncPairing::Direct { .. } | SyncPairing::Ir) => Ok(ok),
    }
}

fn resolve_transfer_pairing(source: &str, target: &str) -> SyncPairing {
    let pairing = resolve_sync_pairing(source, target);
    if !matches!(pairing, SyncPairing::Unsupported { .. })
        && (normalize_driver_id(source) == "redis" || normalize_driver_id(target) == "redis")
    {
        return SyncPairing::Unsupported {
            reason: "Data Transfer has no Redis source and target adapters".into(),
        };
    }
    pairing
}

pub fn is_same_family(pairing: &SyncPairing) -> bool {
    matches!(pairing, SyncPairing::Direct { .. })
}

#[cfg(test)]
mod tests;
