//! Atomic compare-and-remove for explicitly confirmed saved-profile deletion.
//! A host owner must retain this ticket privately and consume it only on the
//! matching confirmation; neither admission nor cancellation writes the store.
use super::{
    check_scope, ConnectionRepositoryError, ConnectionScope, FileConnectionRepository, StoreFile,
};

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

fn snapshot(store: &StoreFile, index: usize) -> Result<serde_json::Value, ConnectionRepositoryError> {
    serde_json::to_value(&store.connections[index]).map_err(|_| {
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
        check_scope(scope)?;
        let file = match std::fs::File::open(&self.path) {
            Ok(file) => file,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(file_version_error(err)),
        };
        // Parse directly from the retained inode, not by reopening its path.
        let store: StoreFile = serde_json::from_reader(&file).map_err(|err| {
            ConnectionRepositoryError::BackendUnavailable(format!(
                "parse the connection store at line {}, column {}", err.line(), err.column()
            ))
        })?;
        let Some(index) = unique_row(&store, id) else {
            return Ok(None);
        };
        Ok(Some(SavedDeleteTicket {
            id: id.to_owned(),
            name: store.connections[index].config().name.clone(),
            snapshot: snapshot(&store, index)?,
            file,
        }))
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
        self.transaction(move |store| {
            let current = match std::fs::File::open(&self.path) {
                Ok(file) => file,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    return Ok((SavedDeleteOutcome::Stale, false));
                }
                Err(err) => return Err(file_version_error(err)),
            };
            if !same_file(&ticket.file, &current).map_err(file_version_error)? {
                return Ok((SavedDeleteOutcome::Stale, false));
            }
            let Some(index) = unique_row(store, &ticket.id) else {
                return Ok((SavedDeleteOutcome::Stale, false));
            };
            if snapshot(store, index)? != ticket.snapshot {
                return Ok((SavedDeleteOutcome::Stale, false));
            }
            store.connections.remove(index);
            Ok((SavedDeleteOutcome::Removed, true))
        })
    }
}

#[cfg(unix)]
fn file_version_error(error: std::io::Error) -> ConnectionRepositoryError {
    ConnectionRepositoryError::BackendUnavailable(format!(
        "saved connection version I/O: {}", error.kind()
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

        let cancelled = repo.prepare_saved_delete(&scope, "target").unwrap().unwrap();
        assert_eq!(Some(cancelled.name()), record["name"].as_str());
        drop(cancelled);
        assert_eq!(fs::read(&path).unwrap(), original);
        assert!(!path.with_added_extension("lock").exists());

        let stale = repo.prepare_saved_delete(&scope, "target").unwrap().unwrap();
        document["connections"][0]["name"] = serde_json::json!("replacement");
        let replaced = serde_json::to_vec(&document).unwrap();
        fs::write(&path, &replaced).unwrap();
        assert_eq!(repo.commit_saved_delete(&scope, stale).unwrap(), SavedDeleteOutcome::Stale);
        assert_eq!(fs::read(&path).unwrap(), replaced);

        let same_bytes = repo.prepare_saved_delete(&scope, "target").unwrap().unwrap();
        let same_version_content = dir.path().join("replacement.json");
        fs::write(&same_version_content, &replaced).unwrap();
        fs::rename(same_version_content, &path).unwrap();
        assert_eq!(repo.commit_saved_delete(&scope, same_bytes).unwrap(), SavedDeleteOutcome::Stale);
        assert_eq!(fs::read(&path).unwrap(), replaced);

        let matching = repo.prepare_saved_delete(&scope, "target").unwrap().unwrap();
        let forbidden = ConnectionScope::new("not-the-desktop-host");
        assert!(repo.commit_saved_delete(&forbidden, matching).is_err());
        assert_eq!(fs::read(&path).unwrap(), replaced);

        let matching = repo.prepare_saved_delete(&scope, "target").unwrap().unwrap();
        assert_eq!(repo.commit_saved_delete(&scope, matching).unwrap(), SavedDeleteOutcome::Removed);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap(),
            serde_json::json!({"connections":[sibling], "groups":["untouched"], "unknownField":{"keep": true}})
        );
        assert!(repo.prepare_saved_delete(&scope, "target").unwrap().is_none());
    }
}
