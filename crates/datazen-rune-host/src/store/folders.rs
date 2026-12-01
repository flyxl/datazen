//! Connection folders use exact, case-sensitive names in the shared store.
//! A dialog keeps its opening snapshot; Cancel never calls the mutator.
use super::{check_scope, ConnectionRepositoryError, ConnectionScope, FileConnectionRepository, StoreFile};
use datazen_ui_api::native_connection_folders::{NativeFolderView, NativeNavigatorEntry};

mod navigator;

/// Only the folder projection is compared: changing credentials, colors or
/// timestamps while a dialog is open cannot be lost nor spuriously veto it.
#[derive(Clone, Debug)]
pub struct FolderSnapshot {
    store_path: std::path::PathBuf,
    explicit: Option<Vec<String>>,
    memberships: Vec<(String, String)>,
    navigator: Vec<NativeNavigatorEntry>,
}

impl PartialEq for FolderSnapshot {
    fn eq(&self, other: &Self) -> bool {
        self.store_path == other.store_path
            && self.explicit == other.explicit
            && self.memberships == other.memberships
    }
}

impl Eq for FolderSnapshot {}

impl FolderSnapshot {
    fn from_store(path: &std::path::Path, s: &StoreFile) -> Self {
        Self {
            store_path: path.to_owned(),
            explicit: s.groups.clone(),
            memberships: s.connections.iter().filter_map(|row| {
                let c = row.config();
                Some((c.id.clone(), c.group.clone()?))
            }).collect(),
            navigator: s.connections.iter().map(|row| {
                let c = row.config();
                NativeNavigatorEntry {
                    id: c.id.clone(),
                    group: c.group.clone().filter(|group| !group.is_empty()),
                    pinned: c.pinned,
                    last_connected_at: c.last_connected_at.clone(),
                }
            }).collect(),
        }
    }

    pub fn names(&self) -> Vec<String> {
        let mut names = self.explicit.clone().unwrap_or_default();
        for (_, name) in &self.memberships {
            if !names.contains(name) { names.push(name.clone()); }
        }
        names
    }

    pub(crate) fn view(&self) -> NativeFolderView {
        NativeFolderView {
            names: self.names(),
            memberships: self.memberships.clone(),
            navigator: Some(self.navigator.clone()),
        }
    }

    pub fn memberships(&self) -> &[(String, String)] { &self.memberships }
}

pub enum FolderEdit<'a> {
    Create { name: &'a str },
    Rename { from: &'a str, to: &'a str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderEditOutcome { Applied, Unchanged, InvalidName, MissingSource, Stale }

impl FileConnectionRepository {
    pub fn folder_snapshot(&self, scope: &ConnectionScope) -> Result<FolderSnapshot, ConnectionRepositoryError> {
        check_scope(scope)?;
        Ok(FolderSnapshot::from_store(&self.path, &StoreFile::read(&self.path)?))
    }

    /// The supplied snapshot and mutation are checked under the same lock as
    /// all other store writers. No full connection save or secret unsealing.
    pub fn edit_folder(&self, scope: &ConnectionScope, expected: &FolderSnapshot, edit: FolderEdit<'_>)
        -> Result<FolderEditOutcome, ConnectionRepositoryError> {
        check_scope(scope)?;
        self.transaction(|s| {
            use FolderEditOutcome::*;
            let current = FolderSnapshot::from_store(&self.path, s);
            if &current != expected { return Ok((Stale, false)); }
            let names = current.names();
            match edit {
                FolderEdit::Create { name } => {
                    let name = name.trim();
                    if name.is_empty() { return Ok((InvalidName, false)); }
                    if names.iter().any(|n| n == name) { return Ok((Unchanged, false)); }
                    // The first explicit list materializes inferred groups in
                    // display order, as in Tauri's saveGroups([...groups, name]).
                    let mut groups = names;
                    groups.push(name.to_owned());
                    s.groups = Some(groups);
                }
                FolderEdit::Rename { from, to } => {
                    let to = to.trim();
                    if to.is_empty() { return Ok((InvalidName, false)); }
                    if !names.iter().any(|n| n == from) { return Ok((MissingSource, false)); }
                    if from == to { return Ok((Unchanged, false)); }
                    let mut groups = Vec::with_capacity(names.len());
                    let mut inserted = false;
                    for n in names {
                        if n == from || n == to {
                            if !inserted { groups.push(to.to_owned()); inserted = true; }
                        } else { groups.push(n); }
                    }
                    s.groups = Some(groups);
                    for row in &mut s.connections {
                        if row.config().group.as_deref() == Some(from) {
                            row.set_folder_name(to);
                        }
                    }
                }
            }
            Ok((Applied, true))
        })
    }
}

#[cfg(test)]
mod tests;
