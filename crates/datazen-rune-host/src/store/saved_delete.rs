//! Atomic compare-and-remove for explicitly confirmed saved-profile deletion.
//! A host owner must retain this ticket privately and consume it only on the
//! matching confirmation; neither admission nor cancellation writes the store.
use super::{
    check_scope, ConnectionRepositoryError, ConnectionScope, FileConnectionRepository, StoreFile,
};

#[cfg(unix)]
mod object_filter;
#[cfg(unix)]
pub(crate) use object_filter::SavedObjectFilterOutcome;

pub(crate) struct SavedDeleteTicket {
    id: String,
    name: String,
    // Original serialized row, not a revealed ConnectionConfig. Never print,
    // transmit, or derive Debug/Serialize for this ticket.
    snapshot: serde_json::Value,
    #[cfg(unix)]
    file: std::fs::File,
}

impl SavedDeleteTicket {
    #[cfg(unix)]
    pub(super) fn from_row(
        row: &super::StoredConnection,
        file: std::fs::File,
    ) -> Result<Self, ConnectionRepositoryError> {
        Ok(Self {
            id: row.config().id.clone(),
            name: row.config().name.clone(),
            snapshot: row_snapshot(row)?,
            file,
        })
    }

    #[cfg(unix)]
    pub(super) fn matches_row(
        &self,
        row: &super::StoredConnection,
        file: &std::fs::File,
    ) -> Result<bool, ConnectionRepositoryError> {
        Ok(same_file(&self.file, file).map_err(file_version_error)?
            && self.snapshot == row_snapshot(row)?)
    }

    #[cfg(unix)]
    pub(super) fn committed(mut self, file: std::fs::File) -> Self {
        self.file = file;
        self
    }

    #[cfg(unix)]
    pub(crate) fn same_revision(&self, other: &Self) -> std::io::Result<bool> {
        Ok(self.id == other.id
            && same_file(&self.file, &other.file)?
            && self.snapshot == other.snapshot)
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }
}

#[cfg(unix)]
fn same_file(a: &std::fs::File, b: &std::fs::File) -> std::io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let (a, b) = (a.metadata()?, b.metadata()?);
    Ok((a.dev(), a.ino()) == (b.dev(), b.ino()))
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SavedDeleteOutcome {
    Removed,
    Stale,
}

fn unique_row(store: &StoreFile, id: &str) -> Option<usize> {
    if id.is_empty() {
        return None;
    }
    let mut matches = store
        .connections
        .iter()
        .enumerate()
        .filter(|(_, row)| row.config().id == id);
    let (index, _) = matches.next()?;
    matches.next().is_none().then_some(index)
}

fn snapshot(
    store: &StoreFile,
    index: usize,
) -> Result<serde_json::Value, ConnectionRepositoryError> {
    row_snapshot(&store.connections[index])
}

fn row_snapshot(
    row: &super::StoredConnection,
) -> Result<serde_json::Value, ConnectionRepositoryError> {
    serde_json::to_value(row).map_err(|_| {
        ConnectionRepositoryError::BackendUnavailable(
            "could not capture the saved connection record".into(),
        )
    })
}

impl FileConnectionRepository {
    #[cfg(unix)]
    pub(crate) fn prepare_saved_delete(
        &self,
        scope: &ConnectionScope,
        id: &str,
    ) -> Result<Option<SavedDeleteTicket>, ConnectionRepositoryError> {
        self.saved_delete_snapshot(scope, id, |_| Some(()))
            .map(|pair| pair.map(|(ticket, ())| ticket))
    }

    /// Resolve a passwordless or already sealed profile from the very record
    /// captured for deletion. Legacy credentials still use the normal open
    /// path so deferring an edit cannot suppress their migration.
    #[cfg(unix)]
    pub(crate) fn open_with_saved_revision(
        &self,
        scope: &ConnectionScope,
        id: &str,
    ) -> Result<Option<(SavedDeleteTicket, super::ConnectionConfig)>, ConnectionRepositoryError>
    {
        self.saved_delete_snapshot(scope, id, |row| {
            let eligible = match row.format() {
                Some(format) => format.as_str() == Some(super::record::PASSWORD_FORMAT),
                None => row.config().password.as_deref().is_none_or(str::is_empty),
            };
            eligible.then(|| self.reveal_snapshot(row).ok()).flatten()
        })
    }

    // Read the exact config and retained revision together. A record whose
    // normal read needs decryption/migration must use the ordinary open path;
    // this feature cannot grant a report source to that session.
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    pub(crate) fn report_open_with_saved_revision(
        &self,
        scope: &ConnectionScope,
        id: &str,
    ) -> Result<Option<(SavedDeleteTicket, super::ConnectionConfig)>, ConnectionRepositoryError>
    {
        self.saved_delete_snapshot(scope, id, |row| {
            let config = row.config();
            (config.read_only
                && row.format().is_none()
                && config.password.as_deref().is_none_or(str::is_empty))
            .then(|| config.clone())
        })
    }

    #[cfg(unix)]
    fn saved_delete_snapshot<T>(
        &self,
        scope: &ConnectionScope,
        id: &str,
        project: impl FnOnce(&super::StoredConnection) -> Option<T>,
    ) -> Result<Option<(SavedDeleteTicket, T)>, ConnectionRepositoryError> {
        check_scope(scope)?;
        let Some(file) = super::disk::open_delete_store_file(&self.path)? else {
            return Ok(None);
        };
        // Parse directly from the retained inode, not by reopening its path.
        let store: StoreFile = serde_json::from_reader(&file).map_err(|err| {
            ConnectionRepositoryError::BackendUnavailable(format!(
                "parse the connection store at line {}, column {}",
                err.line(),
                err.column()
            ))
        })?;
        let Some(index) = unique_row(&store, id) else {
            return Ok(None);
        };
        let Some(projected) = project(&store.connections[index]) else {
            return Ok(None);
        };
        Ok(Some((
            SavedDeleteTicket::from_row(&store.connections[index], file)?,
            projected,
        )))
    }

    /// A non-mutating early check. The final write still revalidates under
    /// the existing lock, because a cooperating save can land during close.
    #[cfg(unix)]
    pub(crate) fn saved_delete_ticket_current(
        &self,
        scope: &ConnectionScope,
        ticket: &SavedDeleteTicket,
    ) -> Result<bool, ConnectionRepositoryError> {
        let Some(current) = self.prepare_saved_delete(scope, &ticket.id)? else {
            return Ok(false);
        };
        Ok(
            same_file(&ticket.file, &current.file).map_err(file_version_error)?
                && ticket.snapshot == current.snapshot,
        )
    }

    /// Bounded non-mutating stamp check for the one selected report. A
    /// replacement fails even if its row and ID are byte-for-byte equal.
    #[cfg(all(target_os = "linux", feature = "native-legacy-dashboard-report"))]
    pub(crate) fn report_open_ticket_current(
        &self,
        scope: &ConnectionScope,
        ticket: &SavedDeleteTicket,
    ) -> Result<bool, ConnectionRepositoryError> {
        use std::io::Read;
        const MAX_BYTES: u64 = 4 * 1024 * 1024;
        check_scope(scope)?;
        let Some(file) = super::disk::open_delete_store_file(&self.path)? else {
            return Ok(false);
        };
        if !same_file(&ticket.file, &file).map_err(file_version_error)?
            || file.metadata().map_err(file_version_error)?.len() > MAX_BYTES
        {
            return Ok(false);
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(file_version_error)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Ok(false);
        }
        let Ok(store) = serde_json::from_slice::<StoreFile>(&bytes) else {
            return Ok(false);
        };
        let Some(i) = unique_row(&store, &ticket.id) else {
            return Ok(false);
        };
        Ok(snapshot(&store, i)? == ticket.snapshot)
    }

    // The existing sidecar lock covers the check and atomic replacement.
    // Retaining the file descriptor prevents inode reuse during the ticket
    // lifetime. Any repository atomic replacement (even equal bytes) invalidates
    // the ticket. An external in-place overwrite bypassing the sidecar lock
    // is not a supported repository writer.
    #[cfg(unix)]
    pub(crate) fn commit_saved_delete(
        &self,
        scope: &ConnectionScope,
        ticket: SavedDeleteTicket,
    ) -> Result<SavedDeleteOutcome, ConnectionRepositoryError> {
        check_scope(scope)?;
        let removed = self.transaction_existing_delete(move |file, store| {
            if !same_file(&ticket.file, file).map_err(file_version_error)? {
                return Ok(false);
            }
            let Some(index) = unique_row(store, &ticket.id) else {
                return Ok(false);
            };
            if snapshot(store, index)? != ticket.snapshot {
                return Ok(false);
            }
            store.connections.remove(index);
            Ok(true)
        })?;
        Ok(if removed {
            SavedDeleteOutcome::Removed
        } else {
            SavedDeleteOutcome::Stale
        })
    }
}

#[cfg(unix)]
fn file_version_error(error: std::io::Error) -> ConnectionRepositoryError {
    ConnectionRepositoryError::BackendUnavailable(format!(
        "saved connection version I/O: {}",
        error.kind()
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::store::test_support::sqlite_config;
    use std::fs;

    #[test]
    fn saved_delete_cancellation_and_stale_target_preserve_store_and_never_load_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.json");
        let mut record = serde_json::to_value(sqlite_config("target", None)).unwrap();
        record["password"] = serde_json::json!("synthetic legacy field");
        let sibling = serde_json::to_value(sqlite_config("sibling", None)).unwrap();
        let mut document = serde_json::json!({
            "connections": [record, sibling.clone()],
            "groups": ["untouched"],
            "unknownField": {"keep": true},
        });
        let original = serde_json::to_vec(&document).unwrap();
        fs::write(&path, &original).unwrap();
        let mut repo = FileConnectionRepository::open(&path).unwrap();
        repo.load_key = |_, _| panic!("delete must not use a key");
        let scope = crate::host_connection_scope();

        let cancelled = repo
            .prepare_saved_delete(&scope, "target")
            .unwrap()
            .unwrap();
        assert_eq!(Some(cancelled.name()), record["name"].as_str());
        drop(cancelled);
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!path.with_added_extension("lock").exists());

        let stale = repo
            .prepare_saved_delete(&scope, "target")
            .unwrap()
            .unwrap();
        document["connections"][0]["name"] = serde_json::json!("replacement");
        let replaced = serde_json::to_vec(&document).unwrap();
        fs::write(&path, &replaced).unwrap();
        assert_eq!(
            repo.commit_saved_delete(&scope, stale).unwrap(),
            SavedDeleteOutcome::Stale
        );
        assert_eq!(fs::read(&path).unwrap(), replaced);

        let same_bytes = repo
            .prepare_saved_delete(&scope, "target")
            .unwrap()
            .unwrap();
        let same_version_content = dir.path().join("replacement.json");
        fs::write(&same_version_content, &replaced).unwrap();
        fs::rename(same_version_content, &path).unwrap();
        assert_eq!(
            repo.commit_saved_delete(&scope, same_bytes).unwrap(),
            SavedDeleteOutcome::Stale
        );
        assert_eq!(fs::read(&path).unwrap(), replaced);

        let matching = repo
            .prepare_saved_delete(&scope, "target")
            .unwrap()
            .unwrap();
        let forbidden = ConnectionScope::new("not-the-desktop-host");
        assert!(repo.commit_saved_delete(&forbidden, matching).is_err());
        assert_eq!(fs::read(&path).unwrap(), replaced);

        let matching = repo
            .prepare_saved_delete(&scope, "target")
            .unwrap()
            .unwrap();
        assert_eq!(
            repo.commit_saved_delete(&scope, matching).unwrap(),
            SavedDeleteOutcome::Removed
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap(),
            serde_json::json!({"connections":[sibling], "groups":["untouched"], "unknownField":{"keep": true}})
        );
        assert!(repo
            .prepare_saved_delete(&scope, "target")
            .unwrap()
            .is_none());
    }
}
