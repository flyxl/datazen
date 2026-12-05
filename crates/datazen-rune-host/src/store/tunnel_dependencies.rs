//! Native connection-store dependency evidence for a saved tunnel.
//! This is a read-only snapshot, never a deletion authorization.

use std::collections::HashSet;

use super::{disk::open_delete_store_file, FileConnectionRepository, StoreFile};
use std::{fs::File, os::unix::fs::MetadataExt, path::Path};

/// Inspect only a pre-existing stable lock; never create or wait on one.
pub(crate) fn existing_reference_read_lock(path: &Path) -> Option<File> {
    let lock = open_delete_store_file(&path.with_added_extension("lock")).ok()??;
    lock.try_lock_shared().ok()?;
    Some(lock)
}

fn same_profile_snapshot(left: &std::fs::Metadata, right: &std::fs::Metadata) -> bool {
    (left.dev(), left.ino(), left.len(), left.mtime(), left.mtime_nsec(), left.ctime(), left.ctime_nsec())
        == (right.dev(), right.ino(), right.len(), right.mtime(), right.mtime_nsec(), right.ctime(), right.ctime_nsec())
}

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
    /// Uses only the exact retained stored profile (no key recovery). Unavailable,
    /// contended, missing or replaced input is not an empty catalog.
    pub(crate) fn native_tunnel_dependencies(&self, tunnel: &str) -> TunnelDependencies {
        fn snapshot(repo: &FileConnectionRepository, tunnel: &str) -> Option<TunnelDependencies> {
            if !canonical_id(tunnel) { return None; }
            let _lock = existing_reference_read_lock(&repo.path)?;
            let file = open_delete_store_file(&repo.path).ok()??;
            let stamp = file.metadata().ok()?;
            let value: serde_json::Value = serde_json::from_reader(&file).ok()?;
            // Missing arrays or a legacy/ambiguous alternate reference field
            // cannot prove that the authenticated Native profile scope is empty.
            if value.get("connections")?.as_array()?.iter().any(|row| row.get("tunnel_id").is_some()) {
                return None;
            }
            let store = serde_json::from_value(value).ok()?;
            let current = open_delete_store_file(&repo.path).ok()??;
            if !same_profile_snapshot(&stamp, &current.metadata().ok()?) { return None; }
            Some(evaluate(&store, tunnel))
        }
        snapshot(self, tunnel).unwrap_or(TunnelDependencies::Unverified)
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
        let sidecar = path.with_added_extension("lock");
        assert_eq!(repo.native_tunnel_dependencies("fixture-tunnel"), TunnelDependencies::Unverified);
        assert!(!sidecar.exists());
        let writer = std::fs::File::create(&sidecar).unwrap();
        writer.lock().unwrap();
        assert_eq!(repo.native_tunnel_dependencies("fixture-tunnel"), TunnelDependencies::Unverified);
        writer.unlock().unwrap();

        assert_eq!(repo.native_tunnel_dependencies("fixture-tunnel"), TunnelDependencies::NoReferencesInNativeStore);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        let bytes = write(json!({"connections": [profile("row", json!("fixture-tunnel"))]}));
        assert_eq!(repo.native_tunnel_dependencies("fixture-tunnel"), TunnelDependencies::Referenced);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        for data in [
            json!({"connections": [profile("row", Value::Null), profile("row", Value::Null)]}),
            json!({"connections": [profile("row", json!(" fixture-tunnel "))]}),
            json!({"connections": [profile("row", json!(5))]}),
            json!({"unexpectedStore": []}),
            json!({"connections":[{"id":"row","name":"Synthetic","databaseType":"sqlite","tunnel_id":"fixture-tunnel"}]}),
        ] {
            let bytes = write(data);
            assert_eq!(repo.native_tunnel_dependencies("fixture-tunnel"), TunnelDependencies::Unverified);
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
        assert_eq!(repo.native_tunnel_dependencies(""), TunnelDependencies::Unverified);
    }
}
