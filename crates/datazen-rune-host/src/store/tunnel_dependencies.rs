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
mod tests;
