//! Dormant Unix Native-only storage. No UI/request wiring or default opt-in.
use super::{disk::ExistingChange, ConnectionRepositoryError, FileConnectionRepository, StoreFile, StoredConnection};
use serde::{Deserialize, Serialize};
use std::{os::unix::fs::MetadataExt, path::Path};
use uuid::Uuid;

pub(super) const FIELD: &str = "_nativeRedisRecentV1";
const LIMIT: usize = 10;
const MAX_KEY_BYTES: usize = 4096;
const MAX_PAYLOAD_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RecentKind { String, Hash, List, Set, Zset, Stream, Unknown }

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RecentKey {
    pub db: u32,
    pub key: String,
    pub kind: RecentKind,
    pub visited_ms: u64,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Bucket {
    incarnation: String,
    entries: Vec<RecentKey>,
}

/// A host-internal capability. Acquire only for a newly validated persistent
/// profile attachment; never reacquire from a stale deferred event.
pub(crate) struct RecentRowRevision {
    id: String,
    file: std::fs::File,
}

pub(crate) struct RecentGrant {
    id: String,
    incarnation: String,
}

fn denied() -> ConnectionRepositoryError {
    ConnectionRepositoryError::BackendUnavailable("saved Redis Recent storage unavailable".into())
}

fn private_root(path: &Path) -> bool {
    let Some(parent) = path.parent() else { return false };
    if !parent.is_absolute() || path.file_name() != Some(std::ffi::OsStr::new("connections.json"))
        || parent.canonicalize().ok().as_deref() != Some(parent)
    {
        return false;
    }
    parent.metadata().ok().is_some_and(|md| {
        md.is_dir() && md.uid() == rustix::process::geteuid().as_raw() && (md.mode() & 0o077) == 0
    })
}

fn valid_key(entry: &RecentKey) -> bool {
    entry.key.len() <= MAX_KEY_BYTES && entry.visited_ms > 0
}

fn read(row: &StoredConnection) -> Result<Option<Bucket>, ConnectionRepositoryError> {
    row.redis_recent().map(|raw| {
        let bytes = serde_json::to_vec(raw).map_err(|_| denied())?;
        if bytes.len() > MAX_PAYLOAD_BYTES { return Err(denied()); }
        let bucket: Bucket = serde_json::from_slice(&bytes).map_err(|_| denied())?;
        if bucket.entries.len() > LIMIT || !bucket.entries.iter().all(valid_key)
            || Uuid::parse_str(&bucket.incarnation).is_err()
        {
            return Err(denied());
        }
        Ok(bucket)
    }).transpose()
}

fn row<'a>(store: &'a mut StoreFile, id: &str) -> Option<&'a mut StoredConnection> {
    let mut candidates = store.connections.iter_mut().filter(|row| row.config().id == id);
    let selected = candidates.next()?;
    if candidates.next().is_some() { return None; }
    Some(selected)
}

fn write(row: &mut StoredConnection, bucket: &Bucket) -> Result<(), ConnectionRepositoryError> {
    row.set_redis_recent(serde_json::to_value(bucket).map_err(|_| denied())?);
    Ok(())
}

impl FileConnectionRepository {
    /// Read only under the stable repository lock. The caller must associate
    /// this witness with the same saved-profile read used to validate the
    /// live attachment before granting access; never use a UI-supplied ID alone.
    pub(crate) fn read_redis_recent_revision(&self, id: &str)
        -> Result<RecentRowRevision, ConnectionRepositoryError>
    {
        if !private_root(&self.path) { return Err(denied()); }
        self.transaction_existing(|file, store| {
            let Some(row) = row(store, id) else { return Ok(ExistingChange::Reject) };
            if row.config().database_type != "redis" { return Ok(ExistingChange::Reject); }
            Ok(ExistingChange::Keep(RecentRowRevision {
                id: id.into(),
                file: file.try_clone().map_err(|_| denied())?,
            }))
        })?.map(|(answer, _)| answer).ok_or_else(denied)
    }

    pub(crate) fn acquire_redis_recent(&self, expected: RecentRowRevision)
        -> Result<(RecentGrant, Vec<RecentKey>), ConnectionRepositoryError>
    {
        if !private_root(&self.path) { return Err(denied()); }
        self.transaction_existing(|file, store| {
            let old = expected.file.metadata().map_err(|_| denied())?;
            let current = file.metadata().map_err(|_| denied())?;
            if (old.dev(), old.ino()) != (current.dev(), current.ino()) {
                return Ok(ExistingChange::Reject);
            }
            let id = expected.id.as_str();
            let Some(row) = row(store, id) else { return Ok(ExistingChange::Reject) };
            if row.config().database_type != "redis" { return Ok(ExistingChange::Reject); }
            let change = match read(row)? {
                Some(bucket) => ExistingChange::Keep((RecentGrant { id: id.into(), incarnation: bucket.incarnation }, bucket.entries)),
                None => {
                    let bucket = Bucket { incarnation: Uuid::new_v4().to_string(), entries: Vec::new() };
                    write(row, &bucket)?;
                    ExistingChange::Write((RecentGrant { id: id.into(), incarnation: bucket.incarnation }, Vec::new()))
                }
            };
            Ok(change)
        })?.map(|(answer, _)| answer).ok_or_else(denied)
    }

    /// Atomically discard bounded metadata and invalidate every old grant.
    /// Reject malformed storage or lost ownership; never overwrite it.
    pub(crate) fn clear_redis_recent(&self, grant: &RecentGrant)
        -> Result<RecentGrant, ConnectionRepositoryError>
    {
        if !private_root(&self.path) { return Err(denied()); }
        self.transaction_existing(|_, store| {
            let Some(row) = row(store, &grant.id) else { return Ok(ExistingChange::Reject) };
            let Some(mut bucket) = read(row)? else { return Ok(ExistingChange::Reject) };
            if row.config().database_type != "redis" || bucket.incarnation != grant.incarnation {
                return Ok(ExistingChange::Reject);
            }
            bucket.incarnation = Uuid::new_v4().to_string();
            bucket.entries.clear();
            write(row, &bucket)?;
            Ok(ExistingChange::Write(RecentGrant {
                id: grant.id.clone(), incarnation: bucket.incarnation,
            }))
        })?.map(|(answer, _)| answer).ok_or_else(denied)
    }

    pub(crate) fn record_redis_recent(&self, grant: &RecentGrant, entry: RecentKey)
        -> Result<Vec<RecentKey>, ConnectionRepositoryError>
    {
        if !private_root(&self.path) || !valid_key(&entry) { return Err(denied()); }
        self.transaction_existing(|_, store| {
            let Some(row) = row(store, &grant.id) else { return Ok(ExistingChange::Reject) };
            let Some(mut bucket) = read(row)? else { return Ok(ExistingChange::Reject) };
            if row.config().database_type != "redis" || bucket.incarnation != grant.incarnation {
                return Ok(ExistingChange::Reject);
            }
            bucket.entries.retain(|old| old.db != entry.db || old.key != entry.key);
            bucket.entries.insert(0, entry);
            bucket.entries.truncate(LIMIT);
            write(row, &bucket)?;
            Ok(ExistingChange::Write(bucket.entries))
        })?.map(|(answer, _)| answer).ok_or_else(denied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen::connection::domain::ConnectionRepository;
    use datazen::connection_import::{ImportFormat, ParsedImport};
    use serde_json::json;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn independent_writers_cap_entries_and_old_grants_never_return() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = temp.path().canonicalize().unwrap().join("connections.json");
        let mut profile: super::super::ConnectionConfig = serde_json::from_value(json!({
            "id": "same", "name": "Redis", "databaseType": "redis", "host": "a"
        })).unwrap();
        let scope = crate::host_connection_scope();
        let repo = FileConnectionRepository::open(&path).unwrap();
        let other = FileConnectionRepository::open(&path).unwrap();
        repo.save_config(profile.clone()).unwrap();
        let (old, empty) = repo.acquire_redis_recent(repo.read_redis_recent_revision("same").unwrap()).unwrap();
        assert!(empty.is_empty());
        let entry = |i: u64| RecentKey { db: 0, key: format!("k{i}"), kind: RecentKind::String, visited_ms: i + 1 };
        for i in 0..12 {
            (if i % 2 == 0 { &repo } else { &other }).record_redis_recent(&old, entry(i)).unwrap();
        }
        let (_, latest) = repo.acquire_redis_recent(repo.read_redis_recent_revision("same").unwrap()).unwrap();
        assert_eq!(latest.len(), 10);
        assert_eq!(latest[9].key, "k2");
        let (_, stamp) = repo.begin_connection_rename("same").unwrap();
        assert!(repo.rename_connection("same", stamp, "Renamed").unwrap());
        assert_eq!(repo.record_redis_recent(&old, entry(11)).unwrap().len(), 10);

        // Target round-trip cannot resurrect A's previous incarnation.
        profile.host = Some("b".into());
        repo.save_config(profile.clone()).unwrap();
        profile.host = Some("a".into());
        repo.save_config(profile.clone()).unwrap();
        assert!(repo.record_redis_recent(&old, entry(0)).is_err());
        let (pre_import, empty) = repo.acquire_redis_recent(repo.read_redis_recent_revision("same").unwrap()).unwrap();
        assert!(empty.is_empty());
        repo.record_redis_recent(&pre_import, entry(0)).unwrap();
        // An import is replacement even if its portable fields are identical.
        repo.import_shared_connections(&scope, ParsedImport {
            format: ImportFormat::DataZen, connections: vec![profile.clone()], groups: vec![], skipped: vec![],
        }).unwrap();
        assert!(repo.record_redis_recent(&pre_import, entry(0)).is_err());
        let (pre_delete, empty) = repo.acquire_redis_recent(repo.read_redis_recent_revision("same").unwrap()).unwrap();
        assert!(empty.is_empty());
        repo.record_redis_recent(&pre_delete, entry(0)).unwrap();
        let public = futures_executor::block_on(repo.get(&scope, "same")).unwrap().unwrap();
        assert!(serde_json::to_value(public).unwrap().get(FIELD).is_none());
        futures_executor::block_on(repo.delete(&scope, "same")).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains(FIELD));
        repo.save_config(profile).unwrap();
        assert!(repo.record_redis_recent(&pre_delete, entry(1)).is_err());
        assert!(repo.acquire_redis_recent(repo.read_redis_recent_revision("same").unwrap()).unwrap().1.is_empty());
    }

    #[test]
    fn clear_rotates_grant_and_saved_revision_is_single_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = temp.path().canonicalize().unwrap().join("connections.json");
        let mut profile: super::super::ConnectionConfig = serde_json::from_value(json!({
            "id": "same", "name": "Redis", "databaseType": "redis", "host": "a"
        })).unwrap();
        let repo = FileConnectionRepository::open(&path).unwrap();
        repo.save_config(profile.clone()).unwrap();
        let stale = repo.read_redis_recent_revision("same").unwrap();
        profile.host = Some("b".into());
        repo.save_config(profile.clone()).unwrap();
        profile.host = Some("a".into());
        repo.save_config(profile).unwrap();
        assert!(repo.acquire_redis_recent(stale).is_err());
        let before_acquire = repo.read_redis_recent_revision("same").unwrap();
        let (grant, _) = repo.acquire_redis_recent(repo.read_redis_recent_revision("same").unwrap()).unwrap();
        assert!(repo.acquire_redis_recent(before_acquire).is_err());
        let entry = || RecentKey { db: 0, key: "old".into(), kind: RecentKind::String, visited_ms: 1 };
        repo.record_redis_recent(&grant, entry()).unwrap();
        let after = repo.clear_redis_recent(&grant).unwrap();
        assert!(repo.record_redis_recent(&grant, entry()).is_err());
        assert!(repo.clear_redis_recent(&grant).is_err());
        assert!(repo.acquire_redis_recent(repo.read_redis_recent_revision("same").unwrap()).unwrap().1.is_empty());
        assert_eq!(repo.record_redis_recent(&after, entry()).unwrap().len(), 1);
    }

    #[test]
    fn malformed_bucket_is_an_error_without_replacement() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = temp.path().canonicalize().unwrap().join("connections.json");
        let contents = r#"{"connections":[{"id":"same","name":"Redis","databaseType":"redis","_nativeRedisRecentV1":"bad"}]}"#;
        std::fs::write(&path, contents).unwrap();
        let repo = FileConnectionRepository::open(&path).unwrap();
        assert!(repo.acquire_redis_recent(repo.read_redis_recent_revision("same").unwrap()).is_err());
        assert_eq!(std::fs::read_to_string(path).unwrap(), contents);
    }
}
