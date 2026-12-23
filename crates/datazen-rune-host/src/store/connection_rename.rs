//! Name-only transactions preserve the stored credential fields verbatim.
use super::{ConnectionRepositoryError, FileConnectionRepository, StoreFile, StoredConnection};
use sha2::{Digest, Sha256};

pub(crate) type Stamp = [u8; 32];

#[derive(Debug)]
pub(crate) enum RenameError {
    InvalidName,
    Rejected,
    Store(ConnectionRepositoryError),
}

pub(crate) fn revoke_review(review: &mut Option<(String, String, Stamp)>, id: &str, token: &str) {
    if review
        .as_ref()
        .is_some_and(|(owner, ticket, _)| owner == id && ticket == token)
    {
        *review = None;
    }
}

pub(super) fn unavailable() -> ConnectionRepositoryError {
    ConnectionRepositoryError::BackendUnavailable(
        "The saved connection changed or is unavailable.".into(),
    )
}

pub(super) fn unique(store: &StoreFile, id: &str) -> Result<usize, ConnectionRepositoryError> {
    let mut rows = store
        .connections
        .iter()
        .enumerate()
        .filter(|(_, row)| !id.is_empty() && row.config().id == id);
    let (index, _) = rows.next().ok_or_else(unavailable)?;
    if rows.next().is_some() {
        return Err(unavailable());
    }
    Ok(index)
}

pub(super) fn stamp(row: &StoredConnection) -> Result<Stamp, ConnectionRepositoryError> {
    let bytes = serde_json::to_vec(row).map_err(|_| unavailable())?;
    Ok(Sha256::digest(bytes).into())
}

impl FileConnectionRepository {
    pub(crate) fn begin_connection_rename(
        &self,
        id: &str,
    ) -> Result<(String, Stamp), ConnectionRepositoryError> {
        let store = StoreFile::read(&self.path)?;
        let row = &store.connections[unique(&store, id)?];
        Ok((row.config().name.clone(), stamp(row)?))
    }

    pub(crate) fn rename_connection(
        &self,
        id: &str,
        expected: Stamp,
        new_name: &str,
    ) -> Result<bool, RenameError> {
        let name = new_name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(RenameError::InvalidName);
        }
        self.transaction(|store| {
            let Ok(index) = unique(store, id) else {
                return Ok((Err(RenameError::Rejected), false));
            };
            let row = &mut store.connections[index];
            if stamp(row)? != expected {
                return Ok((Err(RenameError::Rejected), false));
            }
            let changed = row.config().name != name;
            if changed {
                row.set_connection_name(name);
            }
            Ok((Ok(changed), changed))
        })
        .map_err(RenameError::Store)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::test_support::sqlite_config;
    use std::fs;

    #[test]
    fn stale_cancel_cannot_revoke_current_owner_or_token() {
        let mut review = Some(("id".into(), "new".into(), [0; 32]));
        revoke_review(&mut review, "id", "old");
        revoke_review(&mut review, "other", "new");
        assert!(review.is_some());
        revoke_review(&mut review, "id", "new");
        assert!(review.is_none());
    }

    #[test]
    fn rename_preserves_raw_credentials_and_never_upserts_or_overwrites_stale_ids() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.json");
        let mut row = serde_json::to_value(sqlite_config("fixture", None)).unwrap();
        row["password"] = "synthetic opaque ciphertext".into();
        row["passwordFormat"] = "aes-256-gcm-v1".into();
        row["futureField"] = serde_json::json!({"keep": true});
        let initial = serde_json::json!({"connections": [row.clone()]});
        fs::write(&path, serde_json::to_vec(&initial).unwrap()).unwrap();
        let mut repo = FileConnectionRepository::open(&path).unwrap();
        repo.load_key = |_, _| panic!("Rename must not access credentials");
        let (_, first) = repo.begin_connection_rename("fixture").unwrap();
        assert!(repo.rename_connection("fixture", first, " ").is_err());
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(&path).unwrap()).unwrap(),
            initial
        );
        repo.rename_connection("fixture", first, " Updated ")
            .unwrap();
        let current: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        row["name"] = "Updated".into();
        assert_eq!(current, serde_json::json!({"connections": [row.clone()]}));
        assert!(repo.rename_connection("fixture", first, "Stale").is_err());
        let (_, latest) = repo.begin_connection_rename("fixture").unwrap();
        for rows in [vec![], vec![row.clone(), row.clone()]] {
            let saved = serde_json::to_vec(&serde_json::json!({"connections": rows})).unwrap();
            fs::write(&path, &saved).unwrap();
            assert!(repo
                .rename_connection("fixture", latest, "Must not write")
                .is_err());
            assert_eq!(fs::read(&path).unwrap(), saved);
        }
    }
}
