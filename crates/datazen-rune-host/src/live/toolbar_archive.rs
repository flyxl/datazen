//! Attachment-scoped reads of the toolbar's query history and favorites.
//!
//! These are archive reads, not database queries. Admission and delivery
//! stay on the existing worker FIFO; the storage calls don't hold the
//! session guard.

use super::{LiveSession, QueuedSqlAdmission, QueuedSqlOwner};
use crate::{favorites::FileFavorites, history::FileQueryHistory};
use datazen_ui_api::{
    ToolbarFavoritesError, ToolbarFavoritesOwner, ToolbarFavoritesSnapshot,
    ToolbarQueryHistorySearchError, ToolbarQueryHistorySearchPage,
    ToolbarQueryHistorySearchRequest,
};
use std::sync::{Arc, Mutex};

pub(super) fn search(
    live: &Mutex<LiveSession>,
    queries: &FileQueryHistory,
    request: Option<ToolbarQueryHistorySearchRequest>,
    owner: Option<&QueuedSqlOwner>,
) -> Result<ToolbarQueryHistorySearchPage, ToolbarQueryHistorySearchError> {
    use crate::history::toolbar_search::ToolbarHistorySearch;
    use ToolbarQueryHistorySearchError::{InvalidSearch, SessionChanged};
    let request = request.ok_or(InvalidSearch)?;
    let current = history_database(live, &request.connection_id, owner)?;
    // A database filters cached records only; recheck the live owner after
    // releasing the session guard and reading the archive.
    let result = queries.toolbar_history_page(&ToolbarHistorySearch {
        connection_id: &request.connection_id,
        scope: request.scope,
        selected_database: request.selected_database.as_deref().or(current.as_deref()),
        search: &request.search,
    });
    let after = history_database(live, &request.connection_id, owner)?;
    if request.selected_database.is_none() && after != current {
        return Err(SessionChanged);
    }
    result
}

pub(super) fn favorites(
    live: &Mutex<LiveSession>,
    installed: &Arc<FileFavorites>,
    owner: Option<ToolbarFavoritesOwner>,
    store: &Arc<FileFavorites>,
) -> Result<ToolbarFavoritesSnapshot, ToolbarFavoritesError> {
    use crate::favorites::toolbar_snapshot::ReadError;
    use ToolbarFavoritesError as Error;
    let owner = owner.ok_or(Error::SessionChanged)?;
    let check = || {
        if favorites_owner(live).as_ref() != Some(&owner) {
            return Err(Error::SessionChanged);
        }
        if !Arc::ptr_eq(installed, store) {
            return Err(Error::RootChanged);
        }
        Ok(())
    };
    check()?;
    // The scanner also verifies the anchored node before publishing.
    let read = store.toolbar_snapshot(&owner.connection_id);
    check()?;
    let (root_instance, rows) = read.map_err(|error| match error {
        ReadError::Unavailable => Error::Unavailable,
        ReadError::Invalid => Error::Invalid,
        ReadError::Bounds => Error::Bounds,
        ReadError::Changed => Error::Changed,
        ReadError::RootChanged => Error::RootChanged,
    })?;
    Ok(ToolbarFavoritesSnapshot {
        owner,
        root_instance,
        rows,
    })
}

fn history_database(
    live: &Mutex<LiveSession>,
    requested_connection: &str,
    owner: Option<&QueuedSqlOwner>,
) -> Result<Option<String>, ToolbarQueryHistorySearchError> {
    use ToolbarQueryHistorySearchError::SessionChanged;
    let owner = owner
        .filter(|scope| scope.connection == requested_connection)
        .ok_or(SessionChanged)?;
    let session = live.lock().map_err(|_| SessionChanged)?;
    if QueuedSqlAdmission::snapshot(&session).as_ref() != Some(owner) {
        return Err(SessionChanged);
    }
    Ok(session.database.clone())
}

pub(super) fn favorites_owner(live: &Mutex<LiveSession>) -> Option<ToolbarFavoritesOwner> {
    let admission = QueuedSqlAdmission::capture(live);
    let token = admission.attachment_digest(b"datazen-native-toolbar-favorites-owner-v1")?;
    let QueuedSqlAdmission::ExactSql(Some(owner)) = admission else {
        return None;
    };
    Some(ToolbarFavoritesOwner {
        connection_id: owner.connection,
        session_generation: owner.generation,
        attachment_token: token,
    })
}

#[cfg(test)]
mod tests;
