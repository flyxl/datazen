//! Read-only preview of a Linux Query toolbar Clear. No sidecar or write path.
use super::{
    child, current_parent, directory, err, exact, named, read_rows, same_parent, Result, Revision,
    Row, IO, STALE,
};
use crate::history::{history_database_label, FileQueryHistory};
use sha2::{Digest, Sha256};
use std::{fs::File, path::{Path, PathBuf}};

const INVALID_SCOPE: &str = "The requested query history scope is unavailable.";
const IDENTITY_BYTES: usize = 512;

/// The caller must establish the live connection and authoritative raw DB.
/// A search response's effective/fallback scope is not a valid source.
#[derive(PartialEq, Eq)]
pub(crate) enum ToolbarHistoryClearScope {
    CurrentExactDb(String),
    AllForConnection,
}

/// An opaque, process-local proof. The worker still needs a one-use, expiring
/// confirmation token tied to the exact live editor / attachment generation.
/// This module deliberately offers no commit or delete method.
pub(crate) struct ToolbarHistoryClearReview {
    parent: File,
    path: PathBuf,
    revision: Option<Revision>,
    connection_id: String,
    scope: ToolbarHistoryClearScope,
    candidate_digest: [u8; 32],
    count: u64,
}

impl ToolbarHistoryClearReview {
    pub(crate) fn count(&self) -> u64 { self.count }
}

impl FileQueryHistory {
    pub(crate) fn preview_toolbar_history_clear(
        &self, connection_id: &str, scope: ToolbarHistoryClearScope,
    ) -> Result<ToolbarHistoryClearReview> {
        self.require_started()?;
        preview(&self.path, connection_id, scope)
    }

    /// Read-only freshness check, not an authorization to erase. Any future
    /// mutation must independently compare the proof inside the disk lock.
    pub(crate) fn verify_toolbar_history_clear_review(
        &self, review: &ToolbarHistoryClearReview,
    ) -> Result<()> {
        self.require_started()?;
        if self.path != review.path { return Err(err(STALE)); }
        let parent = directory(&self.path)?.ok_or_else(|| err(STALE))?;
        same_parent(&review.parent, &parent)?;
        current_parent(&self.path, &parent)?;
        let name = named(&self.path)?;
        let (revision, rows) = read_review_rows(&parent, name)?;
        if review.revision != revision
            || candidates(&rows, &review.connection_id, &review.scope)?
                != (review.candidate_digest, review.count)
        {
            return Err(err(STALE));
        }
        exact(&parent, name, revision)?;
        current_parent(&self.path, &parent)
    }
}

fn is_identity(text: &str) -> bool {
    !text.is_empty() && text.len() <= IDENTITY_BYTES && !text.chars().any(char::is_control)
}

fn validate_scope(connection_id: &str, scope: &ToolbarHistoryClearScope) -> Result<()> {
    if !is_identity(connection_id) { return Err(err(INVALID_SCOPE)); }
    if let ToolbarHistoryClearScope::CurrentExactDb(database) = scope {
        // Refuse paths / unknown labels under the existing policy; don't let
        // display normalization silently change the authoritative identity.
        if !is_identity(database) || history_database_label(database) != Some(database.as_str()) {
            return Err(err(INVALID_SCOPE));
        }
    }
    Ok(())
}

fn scoped_rows<'a>(
    rows: &'a [Row], connection_id: &str, scope: &ToolbarHistoryClearScope,
) -> Result<Vec<&'a Row>> {
    validate_scope(connection_id, scope)?;
    let mut selected = Vec::new();
    for row in rows.iter().filter(|row| row.entry.connection_id == connection_id) {
        if let ToolbarHistoryClearScope::CurrentExactDb(database) = scope {
            let persisted = row.entry.database.as_str();
            if persisted != database.as_str() {
                // The list folds whitespace and unknown labels for display.
                // If that aliases another raw DB, refuse Current rather than
                // confirm a misleading count or widen the reviewed deletion.
                if history_database_label(persisted) == Some(database.as_str()) {
                    return Err(err(INVALID_SCOPE));
                }
                continue;
            }
        }
        selected.push(row);
    }
    Ok(selected)
}

fn candidates(
    rows: &[Row], connection_id: &str, scope: &ToolbarHistoryClearScope,
) -> Result<([u8; 32], u64)> {
    fn bytes(hash: &mut Sha256, input: &[u8]) {
        hash.update((input.len() as u64).to_be_bytes());
        hash.update(input);
    }
    let mut rows = scoped_rows(rows, connection_id, scope)?;
    rows.sort_unstable_by(|a, b| a.entry.id.cmp(&b.entry.id));
    let count = rows.len() as u64;
    let mut hash = Sha256::new();
    hash.update(b"datazen-native-toolbar-history-clear-review-v1");
    bytes(&mut hash, connection_id.as_bytes());
    match scope {
        ToolbarHistoryClearScope::CurrentExactDb(database) => {
            hash.update([0u8]);
            bytes(&mut hash, database.as_bytes());
        }
        ToolbarHistoryClearScope::AllForConnection => hash.update([1u8]),
    }
    hash.update(count.to_be_bytes());
    for row in rows {
        bytes(&mut hash, row.entry.id.as_bytes());
        bytes(&mut hash, &row.raw);
    }
    Ok((hash.finalize().into(), count))
}

fn read_review_rows(parent: &File, name: &Path) -> Result<(Option<Revision>, Vec<Row>)> {
    match child(parent, name)? {
        Some(file) => {
            let (revision, rows) = read_rows(&file)?;
            Ok((Some(revision), rows))
        }
        None => Ok((None, Vec::new())),
    }
}

fn preview(
    path: &Path, connection_id: &str, scope: ToolbarHistoryClearScope,
) -> Result<ToolbarHistoryClearReview> {
    validate_scope(connection_id, &scope)?;
    let parent = directory(path)?.ok_or_else(|| err(IO))?;
    let name = named(path)?;
    current_parent(path, &parent)?;
    let (revision, rows) = read_review_rows(&parent, name)?;
    let (candidate_digest, count) = candidates(&rows, connection_id, &scope)?;
    exact(&parent, name, revision)?;
    current_parent(path, &parent)?;
    Ok(ToolbarHistoryClearReview {
        parent, path: path.to_owned(), revision, connection_id: connection_id.to_owned(),
        scope, candidate_digest, count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history::QueryHistoryEntry;
    use chrono::DateTime;

    fn row(id: &str, owner: &str, database: &str, opaque: &str) -> Row {
        let entry = QueryHistoryEntry {
            id: id.into(), connection_id: owner.into(), database: database.into(), schema: None,
            sql: "synthetic SQL".into(), executed_at: DateTime::from_timestamp(0, 0).unwrap(),
            execution_time_ms: 0, rows_affected: None, success: true, error_message: None,
        };
        let mut wire = serde_json::to_value(&entry).unwrap();
        wire["untouchedUnknownField"] = opaque.into();
        Row { entry, raw: serde_json::to_vec(&wire).unwrap() }
    }

    #[test]
    fn counts_only_exact_reviewed_scope_and_keeps_opaque_input() {
        use ToolbarHistoryClearScope::*;
        let mut rows = [
            row("a", "ours", "main", "opaque original"),
            row("b", "ours", "archive", "preserve"),
            row("c", "theirs", "main", "preserve"),
        ];
        let before = rows.each_ref().map(|r| r.raw.clone());
        let current = CurrentExactDb("main".into());
        let first = candidates(&rows, "ours", &current).unwrap();
        assert_eq!(first.1, 1);
        assert_eq!(candidates(&rows, "ours", &AllForConnection).unwrap().1, 2);
        assert_eq!(candidates(&rows, "theirs", &AllForConnection).unwrap().1, 1);
        assert_eq!(rows.each_ref().map(|r| r.raw.clone()), before);

        rows[0] = row("a", "ours", "main", "opaque replaced");
        let replaced = candidates(&rows, "ours", &current).unwrap();
        assert_eq!(replaced.1, first.1);
        assert_ne!(replaced.0, first.0, "proof covers complete selected row bytes");
    }

    #[test]
    fn current_absence_never_widens_and_ambiguous_current_refuses() {
        use ToolbarHistoryClearScope::*;
        let rows = [row("a", "ours", "main", "kept"),
                    row("b", "ours", " main ", "legacy ambiguous"),
                    row("c", "theirs", "archive", "other owner")];
        assert_eq!(candidates(&rows, "ours", &CurrentExactDb("archive".into())).unwrap().1, 0);
        assert!(candidates(&rows, "ours", &CurrentExactDb("main".into())).is_err());
        assert!(candidates(&rows, "ours", &CurrentExactDb(" main ".into())).is_err());
        assert!(candidates(&rows, "ours", &CurrentExactDb("/a/profile.sqlite".into())).is_err());
        assert!(candidates(&rows, "ours", &CurrentExactDb(String::new())).is_err());
        assert!(candidates(&rows, "", &AllForConnection).is_err());
        let no_current = candidates(&rows, "nobody", &CurrentExactDb("archive".into())).unwrap();
        let no_all = candidates(&rows, "nobody", &AllForConnection).unwrap();
        assert_eq!((no_current.1, no_all.1), (0, 0));
        assert_ne!(no_current.0, no_all.0, "even empty proofs bind their scope");
    }
}
