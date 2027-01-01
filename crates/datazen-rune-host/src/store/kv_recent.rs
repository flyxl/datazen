//! Private Unix storage for confirmed foreground visits in the key-value overview.
use super::{
    disk::ExistingChange, saved_delete::SavedDeleteTicket, ConnectionRepositoryError,
    FileConnectionRepository, StoreFile, StoredConnection,
};
use datazen_ui_api::native_kv::KvOverviewRecentEntry as RecentKey;
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    ffi::OsString,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Arc,
};
use uuid::Uuid;

pub(crate) const MAX_KEY_BYTES: usize = 4096;
const MAX_PAYLOAD_BYTES: usize = 256 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Bucket {
    incarnation: String,
    entries: Vec<RecentKey>,
}

/// A host-internal capability. Acquire only for a newly validated persistent
/// profile attachment; never reacquire from a stale deferred event.
pub(crate) struct RecentRowRevision {
    path: PathBuf,
    id: String,
    delete_ticket: Arc<SavedDeleteTicket>,
}

pub(crate) struct RecentGrant {
    path: PathBuf,
    id: String,
    incarnation: String,
    delete_ticket: RefCell<Option<Arc<SavedDeleteTicket>>>,
}

impl RecentGrant {
    pub(crate) fn delete_ticket(&self) -> Option<Arc<SavedDeleteTicket>> {
        self.delete_ticket.borrow().clone()
    }
}

// Advance the deletion witness through our own metadata writes. An external
// replacement permanently breaks this chain even if its recent-key bucket is valid.
fn continued_ticket(
    grant: &RecentGrant,
    row: &StoredConnection,
    file: &std::fs::File,
) -> Result<bool, ConnectionRepositoryError> {
    grant
        .delete_ticket
        .borrow()
        .as_ref()
        .map(|ticket| ticket.matches_row(row, file))
        .transpose()
        .map(|same| same.unwrap_or(false))
}

fn capture_ticket(
    enabled: bool,
    row: &StoredConnection,
    file: &std::fs::File,
) -> Result<Option<SavedDeleteTicket>, ConnectionRepositoryError> {
    enabled
        .then(|| SavedDeleteTicket::from_row(row, file.try_clone().map_err(|_| denied())?))
        .transpose()
}

fn committed_ticket(
    ticket: Option<SavedDeleteTicket>,
    file: Option<std::fs::File>,
) -> Option<Arc<SavedDeleteTicket>> {
    ticket.map(|ticket| {
        Arc::new(match file {
            Some(file) => ticket.committed(file),
            None => ticket,
        })
    })
}

fn denied() -> ConnectionRepositoryError {
    ConnectionRepositoryError::BackendUnavailable(format!(
        "saved {} Recent storage unavailable",
        "key-value"
    ))
}

fn private_root(path: &Path) -> bool {
    let Some(parent) = path.parent() else {
        return false;
    };
    if !parent.is_absolute()
        || path.file_name() != Some(std::ffi::OsStr::new("connections.json"))
        || parent.canonicalize().ok().as_deref() != Some(parent)
    {
        return false;
    }
    parent.metadata().ok().is_some_and(|md| {
        md.is_dir() && md.uid() == rustix::process::geteuid().as_raw() && (md.mode() & 0o077) == 0
    })
}

fn eligible_default(
    actual: &Path,
    override_path: Option<OsString>,
    xdg: Option<OsString>,
    home: Option<OsString>,
) -> bool {
    if override_path.is_some() {
        return false;
    }
    let Some(base) = xdg
        .map(PathBuf::from)
        .or_else(|| home.map(|home| PathBuf::from(home).join(".local/share")))
    else {
        return false;
    };
    base.is_absolute()
        && actual == base.join("datazen-native/connections.json")
        && private_root(actual)
}

fn valid_key(entry: &RecentKey) -> bool {
    entry.key.len() <= MAX_KEY_BYTES && entry.visited_ms > 0
}

fn read(row: &StoredConnection) -> Result<Option<Bucket>, ConnectionRepositoryError> {
    row.kv_recent()
        .map(|raw| {
            let bytes = serde_json::to_vec(raw).map_err(|_| denied())?;
            if bytes.len() > MAX_PAYLOAD_BYTES {
                return Err(denied());
            }
            let bucket: Bucket = serde_json::from_slice(&bytes).map_err(|_| denied())?;
            if bucket.entries.len() > RecentKey::LIMIT
                || !bucket.entries.iter().all(valid_key)
                || Uuid::parse_str(&bucket.incarnation).is_err()
            {
                return Err(denied());
            }
            Ok(bucket)
        })
        .transpose()
}

fn row<'a>(store: &'a mut StoreFile, id: &str) -> Option<&'a mut StoredConnection> {
    let mut candidates = store
        .connections
        .iter_mut()
        .filter(|row| row.config().id == id);
    let selected = candidates.next()?;
    if candidates.next().is_some() {
        return None;
    }
    Some(selected)
}

fn write(row: &mut StoredConnection, bucket: &Bucket) -> Result<(), ConnectionRepositoryError> {
    row.set_kv_recent(serde_json::to_value(bucket).map_err(|_| denied())?);
    Ok(())
}

impl FileConnectionRepository {
    /// Both the credential-bearing config and witness come from one locked,
    /// checked saved row. Keep the config host-internal and out of diagnostics.
    pub(crate) fn read_kv_recent_profile(
        &self,
        id: &str,
    ) -> Result<
        (
            super::ConnectionConfig,
            RecentRowRevision,
            Arc<SavedDeleteTicket>,
        ),
        ConnectionRepositoryError,
    > {
        if !self.kv_recent_default_eligible() {
            return Err(denied());
        }
        self.read_kv_recent_snapshot_at(id)
    }

    pub(crate) fn kv_recent_default_eligible(&self) -> bool {
        eligible_default(
            &self.path,
            std::env::var_os("DATAZEN_NATIVE_CONNECTIONS"),
            std::env::var_os("XDG_DATA_HOME"),
            std::env::var_os("HOME"),
        )
    }

    fn read_kv_recent_snapshot_at(
        &self,
        id: &str,
    ) -> Result<
        (
            super::ConnectionConfig,
            RecentRowRevision,
            Arc<SavedDeleteTicket>,
        ),
        ConnectionRepositoryError,
    > {
        if !private_root(&self.path) {
            return Err(denied());
        }
        self.transaction_existing(|file, store| {
            let Some(row) = row(store, id) else {
                return Ok(ExistingChange::Reject);
            };
            if !datazen_driver_api::driver_is_key_value(&row.config().database_type) {
                return Ok(ExistingChange::Reject);
            }
            let config = self.reveal_snapshot(row)?;
            let ticket = Arc::new(SavedDeleteTicket::from_row(
                row,
                file.try_clone().map_err(|_| denied())?,
            )?);
            let revision = RecentRowRevision {
                path: self.path.clone(),
                id: id.into(),
                delete_ticket: ticket.clone(),
            };
            Ok(ExistingChange::Keep((config, revision, ticket)))
        })?
        .map(|(answer, _)| answer)
        .ok_or_else(denied)
    }

    #[cfg(test)]
    fn read_kv_recent_revision(
        &self,
        id: &str,
    ) -> Result<RecentRowRevision, ConnectionRepositoryError> {
        self.read_kv_recent_snapshot_at(id)
            .map(|(_, revision, _)| revision)
    }

    pub(crate) fn acquire_kv_recent(
        &self,
        expected: RecentRowRevision,
    ) -> Result<(RecentGrant, Vec<RecentKey>), ConnectionRepositoryError> {
        if expected.path != self.path || !private_root(&self.path) {
            return Err(denied());
        }
        let ((bucket, ticket), file) = self
            .transaction_existing(|file, store| {
                let id = expected.id.as_str();
                let Some(row) = row(store, id) else {
                    return Ok(ExistingChange::Reject);
                };
                if !datazen_driver_api::driver_is_key_value(&row.config().database_type)
                    || !expected.delete_ticket.matches_row(row, file)?
                {
                    return Ok(ExistingChange::Reject);
                }
                if let Some(bucket) = read(row)? {
                    return Ok(ExistingChange::Keep((bucket, None)));
                }
                let bucket = Bucket {
                    incarnation: Uuid::new_v4().to_string(),
                    entries: Vec::new(),
                };
                write(row, &bucket)?;
                Ok(ExistingChange::Write((
                    bucket,
                    capture_ticket(true, row, file)?,
                )))
            })?
            .ok_or_else(denied)?;
        let ticket = if file.is_some() {
            committed_ticket(ticket, file)
        } else {
            Some(expected.delete_ticket)
        };
        Ok((
            RecentGrant {
                path: self.path.clone(),
                id: expected.id,
                incarnation: bucket.incarnation,
                delete_ticket: RefCell::new(ticket),
            },
            bucket.entries,
        ))
    }

    /// All accesses through an existing grant check its owner and incarnation
    /// under the same file lock. Only writes advance the deletion witness.
    fn access_kv_recent(
        &self,
        grant: &RecentGrant,
        edit: Option<RecentEdit>,
    ) -> Result<(Bucket, Option<Arc<SavedDeleteTicket>>), ConnectionRepositoryError> {
        if grant.path != self.path || !private_root(&self.path) {
            return Err(denied());
        }
        let ((bucket, ticket), file) = self
            .transaction_existing(|file, store| {
                let Some(row) = row(store, &grant.id) else {
                    return Ok(ExistingChange::Reject);
                };
                let Some(mut bucket) = read(row)? else {
                    return Ok(ExistingChange::Reject);
                };
                if !datazen_driver_api::driver_is_key_value(&row.config().database_type)
                    || bucket.incarnation != grant.incarnation
                {
                    return Ok(ExistingChange::Reject);
                }
                let Some(edit) = edit else {
                    return Ok(ExistingChange::Keep((bucket, None)));
                };
                let anchored = continued_ticket(grant, row, file)?;
                match edit {
                    RecentEdit::Clear => {
                        bucket.incarnation = Uuid::new_v4().to_string();
                        bucket.entries.clear();
                    }
                    RecentEdit::Visit(entry) => {
                        bucket.entries.retain(|old| !old.same_key(&entry));
                        bucket.entries.insert(0, entry);
                        bucket.entries.truncate(RecentKey::LIMIT);
                    }
                }
                write(row, &bucket)?;
                Ok(ExistingChange::Write((
                    bucket,
                    capture_ticket(anchored, row, file)?,
                )))
            })?
            .ok_or_else(denied)?;
        Ok((bucket, committed_ticket(ticket, file)))
    }

    pub(crate) fn load_kv_recent(
        &self,
        grant: &RecentGrant,
    ) -> Result<Vec<RecentKey>, ConnectionRepositoryError> {
        self.access_kv_recent(grant, None)
            .map(|(bucket, _)| bucket.entries)
    }

    /// Atomically discard bounded metadata and invalidate every old grant.
    pub(crate) fn clear_kv_recent(
        &self,
        grant: &RecentGrant,
    ) -> Result<RecentGrant, ConnectionRepositoryError> {
        let (bucket, ticket) = self.access_kv_recent(grant, Some(RecentEdit::Clear))?;
        Ok(RecentGrant {
            path: self.path.clone(),
            id: grant.id.clone(),
            incarnation: bucket.incarnation,
            delete_ticket: RefCell::new(ticket),
        })
    }

    pub(crate) fn record_kv_recent(
        &self,
        grant: &RecentGrant,
        entry: RecentKey,
    ) -> Result<Vec<RecentKey>, ConnectionRepositoryError> {
        if !valid_key(&entry) {
            return Err(denied());
        }
        let (bucket, ticket) = self.access_kv_recent(grant, Some(RecentEdit::Visit(entry)))?;
        *grant.delete_ticket.borrow_mut() = ticket;
        Ok(bucket.entries)
    }
}

enum RecentEdit {
    Visit(RecentKey),
    Clear,
}

#[cfg(test)]
mod tests;
