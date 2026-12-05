//! Native connection-store dependency evidence for a saved tunnel.
//! This is a read-only snapshot, never a deletion authorization.

use std::collections::HashSet;

use super::{disk::ExistingChange, FileConnectionRepository, StoreFile};

/// Deliberately no connection IDs, names, endpoints or credentials in evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TunnelDependencies {
    Referenced,
    NoReferencesInNativeStore,
    Unverified,
}

fn canonical_id(id: &str) -> bool {
    !id.is_empty() && id.trim() == id && !id.chars().any(char::is_control)
}

fn evaluate(store: &StoreFile, tunnel: &str) -> TunnelDependencies {
    let mut ids = HashSet::new();
    let mut referenced = false;
    for row in &store.connections {
        let config = row.config();
        if !canonical_id(&config.id) || !ids.insert(config.id.as_str()) {
            return TunnelDependencies::Unverified;
        }
        if let Some(reference) = config.tunnel_id.as_deref() {
            if reference == tunnel {
                referenced = true;
            } else if !canonical_id(reference) {
                return TunnelDependencies::Unverified;
            }
        }
    }
    if referenced {
        TunnelDependencies::Referenced
    } else {
        TunnelDependencies::NoReferencesInNativeStore
    }
}

impl FileConnectionRepository {
    /// Uses the existing sidecar and rechecks the path of the exact observed
    /// descriptor. Missing/unreadable/replaced stores are not an empty catalog.
    /// Uses only in-memory typed profile references, never credential recovery.
    #[allow(dead_code)] // No authority to expose Delete from this snapshot.
    pub(crate) fn native_tunnel_dependencies(&self, tunnel: &str) -> TunnelDependencies {
        if !canonical_id(tunnel) {
            return TunnelDependencies::Unverified;
        }
        self.transaction_existing(|_, store| {
            Ok(ExistingChange::Keep(evaluate(store, tunnel)))
        })
        .ok()
        .flatten()
        .map(|(evidence, _)| evidence)
        .unwrap_or(TunnelDependencies::Unverified)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn profile(id: &str, tunnel: Value) -> Value {
        json!({"id": id, "name": "synthetic", "databaseType": "sqlite",
               "tunnelId": tunnel, "password": "not-a-real-secret",
               "passwordFormat": "invalid-encrypted-fixture"})
    }

    #[test]
    fn reads_latest_exact_reference_without_unlocking_or_rewriting_connection_store() {
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().join("connections.json");
        let write = |value| {
            let data = serde_json::to_vec_pretty(&value).unwrap();
            std::fs::write(&path, &data).unwrap();
            data
        };
        let repo = FileConnectionRepository::open(&path).unwrap();
        assert_eq!(repo.native_tunnel_dependencies("fixture-tunnel"), TunnelDependencies::Unverified);

        let bytes = write(json!({"connections": [profile("row", json!("other-id"))], "preserve": true}));
        assert_eq!(repo.native_tunnel_dependencies("fixture-tunnel"), TunnelDependencies::NoReferencesInNativeStore);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        let bytes = write(json!({"connections": [profile("row", json!("fixture-tunnel"))]}));
        assert_eq!(repo.native_tunnel_dependencies("fixture-tunnel"), TunnelDependencies::Referenced);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        for data in [
            json!({"connections": [profile("row", Value::Null), profile("row", Value::Null)]}),
            json!({"connections": [profile("row", json!(" fixture-tunnel "))]}),
            json!({"connections": [profile("row", json!(5))]}),
        ] {
            let bytes = write(data);
            assert_eq!(repo.native_tunnel_dependencies("fixture-tunnel"), TunnelDependencies::Unverified);
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
        assert_eq!(repo.native_tunnel_dependencies(""), TunnelDependencies::Unverified);
    }
}
