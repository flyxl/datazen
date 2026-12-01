//! A connection move and its insertion order share one store write.

use super::*;
use datazen_ui_api::native_connection_folders::{NativeFolderOutcome, NativeNavigatorEdit};
use std::collections::HashSet;

impl FileConnectionRepository {
    pub(crate) fn edit_navigator(
        &self,
        scope: &ConnectionScope,
        expected: &NativeFolderView,
        edit: &NativeNavigatorEdit,
    ) -> Result<NativeFolderOutcome, ConnectionRepositoryError> {
        use NativeFolderOutcome::*;
        check_scope(scope)?;
        self.transaction(|store| {
            let snapshot = FolderSnapshot::from_store(&self.path, store);
            let Some(entries) = &expected.navigator else {
                return Ok((Stale, false));
            };
            let order = &snapshot.navigator;
            // Timestamp changes and unrelated profile edits do not invalidate
            // a gesture. Persist the very latest raw rows without decrypting.
            if snapshot.names() != expected.names
                || !entries.iter().map(ordering).eq(order.iter().map(ordering))
                || order
                    .iter()
                    .map(|entry| &entry.id)
                    .collect::<HashSet<_>>()
                    .len()
                    != order.len()
            {
                return Ok((Stale, false));
            }
            let id = match edit {
                NativeNavigatorEdit::Pin { id, .. } | NativeNavigatorEdit::Move { id, .. } => id,
            };
            let Some(position) = order.iter().position(|entry| &entry.id == id) else {
                return Ok((MissingSource, false));
            };
            match edit {
                NativeNavigatorEdit::Pin { pinned, .. } => {
                    if order[position].pinned == *pinned {
                        return Ok((Unchanged, false));
                    }
                    store.connections[position].set_pinned(*pinned);
                }
                NativeNavigatorEdit::Move {
                    group, ordered_ids, ..
                } => {
                    if group.as_ref().is_some_and(|name| {
                        name.is_empty()
                            || name == "__recent__"
                            || name == "__pinned__"
                            || !expected.names.contains(name)
                    }) {
                        return Ok((MissingSource, false));
                    }
                    let new_position = match ordered_ids {
                        None => position,
                        Some(ids) => {
                            let Some(index) = ids.iter().position(|candidate| candidate == id)
                            else {
                                return Ok((Stale, false));
                            };
                            if ids.len() != order.len()
                                || !ids.iter().filter(|candidate| *candidate != id).eq(order
                                    .iter()
                                    .map(|entry| &entry.id)
                                    .filter(|candidate| *candidate != id))
                            {
                                return Ok((Stale, false));
                            }
                            index
                        }
                    };
                    if order[position].group == *group && position == new_position {
                        return Ok((Unchanged, false));
                    }
                    // Old connections-only documents infer their folder list.
                    // Materialize it before moving out the last member.
                    if store.groups.is_none() && order[position].group != *group {
                        store.groups = Some(expected.names.clone());
                    }
                    let mut entry = store.connections.remove(position);
                    if order[position].group != *group {
                        entry.set_navigator_group(group.as_deref());
                    }
                    store.connections.insert(new_position, entry);
                }
            }
            Ok((Applied, true))
        })
    }
}

fn ordering(entry: &NativeNavigatorEntry) -> (&str, Option<&str>, bool) {
    (&entry.id, entry.group.as_deref(), entry.pinned)
}
