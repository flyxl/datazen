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

pub(super) fn same_profile_snapshot(left: &std::fs::Metadata, right: &std::fs::Metadata) -> bool {
    (
        left.dev(),
        left.ino(),
        left.len(),
        left.mtime(),
        left.mtime_nsec(),
        left.ctime(),
        left.ctime_nsec(),
    ) == (
        right.dev(),
        right.ino(),
        right.len(),
        right.mtime(),
        right.mtime_nsec(),
        right.ctime(),
        right.ctime_nsec(),
    )
}

/// Strict local inspection parser only. A bounded buffer and serde_json's
/// default nesting limit bound work. A duplicate field anywhere invalidates
/// the inspection, even if a normal Value parse would erase the first value.
pub(crate) fn read_unique_inspection_json(reader: impl std::io::Read) -> Option<serde_json::Value> {
    use std::io::Read as _;
    const MAX_INSPECTION_BYTES: u64 = 4 * 1024 * 1024;
    let mut bytes = Vec::new();
    reader
        .take(MAX_INSPECTION_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if u64::try_from(bytes.len()).ok()? > MAX_INSPECTION_BYTES {
        return None;
    }
    serde_json::from_slice::<UniqueJson>(&bytes)
        .ok()
        .map(|parsed| parsed.0)
}

struct UniqueJson(serde_json::Value);

impl<'de> serde::Deserialize<'de> for UniqueJson {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{Error, MapAccess, SeqAccess, Visitor};
        use serde_json::Value;

        struct UniqueVisitor;
        impl<'de> Visitor<'de> for UniqueVisitor {
            type Value = UniqueJson;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON with unique object fields")
            }
            fn visit_unit<E: Error>(self) -> Result<UniqueJson, E> {
                Ok(UniqueJson(Value::Null))
            }
            fn visit_bool<E: Error>(self, value: bool) -> Result<UniqueJson, E> {
                Ok(UniqueJson(Value::Bool(value)))
            }
            fn visit_u64<E: Error>(self, value: u64) -> Result<UniqueJson, E> {
                Ok(UniqueJson(value.into()))
            }
            fn visit_i64<E: Error>(self, value: i64) -> Result<UniqueJson, E> {
                Ok(UniqueJson(value.into()))
            }
            fn visit_f64<E: Error>(self, value: f64) -> Result<UniqueJson, E> {
                serde_json::Number::from_f64(value)
                    .map(|n| UniqueJson(Value::Number(n)))
                    .ok_or_else(|| E::custom("invalid JSON number"))
            }
            fn visit_str<E: Error>(self, value: &str) -> Result<UniqueJson, E> {
                Ok(UniqueJson(Value::String(value.to_owned())))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<UniqueJson, A::Error> {
                let mut values = Vec::new();
                while let Some(UniqueJson(value)) = sequence.next_element()? {
                    values.push(value);
                }
                Ok(UniqueJson(Value::Array(values)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<UniqueJson, A::Error> {
                let mut values = serde_json::Map::new();
                while let Some(key) = object.next_key::<String>()? {
                    if values.contains_key(&key) {
                        return Err(A::Error::custom("duplicate JSON object field"));
                    }
                    let UniqueJson(value) = object.next_value()?;
                    values.insert(key, value);
                }
                Ok(UniqueJson(Value::Object(values)))
            }
        }
        d.deserialize_any(UniqueVisitor)
    }
}

/// Deliberately no connection IDs, names, endpoints or credentials in evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TunnelDependencies {
    Referenced,
    NoReferencesInNativeStore,
    Unverified,
}

pub(super) fn canonical_id(id: &str) -> bool {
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
            if !canonical_id(tunnel) {
                return None;
            }
            let _lock = existing_reference_read_lock(&repo.path)?;
            let file = open_delete_store_file(&repo.path).ok()??;
            let stamp = file.metadata().ok()?;
            let value = read_unique_inspection_json(&file)?;
            // Missing arrays or a legacy/ambiguous alternate reference field
            // cannot prove that the authenticated Native profile scope is empty.
            if value
                .get("connections")?
                .as_array()?
                .iter()
                .any(|row| row.get("tunnel_id").is_some())
            {
                return None;
            }
            let store = serde_json::from_value(value).ok()?;
            let current = open_delete_store_file(&repo.path).ok()??;
            if !same_profile_snapshot(&stamp, &current.metadata().ok()?) {
                return None;
            }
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
    fn duplicate_reference_fields_never_collapse_into_a_false_unused_snapshot() {
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().join("connections.json");
        let repo = FileConnectionRepository::open(&path).unwrap();
        let _lock = std::fs::File::create(path.with_added_extension("lock")).unwrap();
        for raw in [
            r#"{"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","tunnelId":"ticket"}],"connections":[]}"#,
            r#"{"connections":[],"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","tunnelId":"ticket"}]}"#,
            r#"{"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","tunnelId":"ticket","tunnelId":null}]}"#,
            r#"{"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","tunnelId":null,"tunnelId":"ticket"}]}"#,
            r#"{"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","id":"other"}]}"#,
            r#"{"connections":[{"id":"row","name":"Fixture","databaseType":"sqlite","options":{"tunnelId":"ticket","tunnelId":null}}]}"#,
            r#"{"connections":[],"connections":[]}"#,
        ] {
            std::fs::write(&path, raw).unwrap();
            assert_eq!(
                repo.native_tunnel_dependencies("ticket"),
                TunnelDependencies::Unverified
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), raw);
        }
    }

    #[test]
    fn private_inspection_parser_keeps_json_values_and_refuses_over_budget() {
        let raw = br#"{"fixtures":[null,true,0,-8,1.25,"string",{"unique":"yes"}]}"#;
        assert_eq!(
            read_unique_inspection_json(&raw[..]),
            serde_json::from_slice::<Value>(raw).ok()
        );
        assert!(read_unique_inspection_json(&vec![b' '; 4 * 1024 * 1024 + 1][..]).is_none());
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
        assert_eq!(
            repo.native_tunnel_dependencies("fixture-tunnel"),
            TunnelDependencies::Unverified
        );

        let bytes =
            write(json!({"connections": [profile("row", json!("other-id"))], "preserve": true}));
        let sidecar = path.with_added_extension("lock");
        assert_eq!(
            repo.native_tunnel_dependencies("fixture-tunnel"),
            TunnelDependencies::Unverified
        );
        assert!(!sidecar.exists());
        let writer = std::fs::File::create(&sidecar).unwrap();
        writer.lock().unwrap();
        assert_eq!(
            repo.native_tunnel_dependencies("fixture-tunnel"),
            TunnelDependencies::Unverified
        );
        writer.unlock().unwrap();

        assert_eq!(
            repo.native_tunnel_dependencies("fixture-tunnel"),
            TunnelDependencies::NoReferencesInNativeStore
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        let bytes = write(json!({"connections": [profile("row", json!("fixture-tunnel"))]}));
        assert_eq!(
            repo.native_tunnel_dependencies("fixture-tunnel"),
            TunnelDependencies::Referenced
        );
        assert_eq!(std::fs::read(&path).unwrap(), bytes);

        for data in [
            json!({"connections": [profile("row", Value::Null), profile("row", Value::Null)]}),
            json!({"connections": [profile("row", json!(" fixture-tunnel "))]}),
            json!({"connections": [profile("row", json!(5))]}),
            json!({"unexpectedStore": []}),
            json!({"connections":[{"id":"row","name":"Synthetic","databaseType":"sqlite","tunnel_id":"fixture-tunnel"}]}),
        ] {
            let bytes = write(data);
            assert_eq!(
                repo.native_tunnel_dependencies("fixture-tunnel"),
                TunnelDependencies::Unverified
            );
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
        }
        assert_eq!(
            repo.native_tunnel_dependencies(""),
            TunnelDependencies::Unverified
        );
    }
}
