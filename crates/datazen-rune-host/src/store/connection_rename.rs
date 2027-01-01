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
mod tests;
