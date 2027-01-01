//! Private store-only compare-and-set; no credentials or transport.
use super::{
    check_scope, file_version_error, same_file, snapshot, unique_row, ConnectionRepositoryError,
    ConnectionScope, FileConnectionRepository, SavedDeleteTicket,
};
use crate::store::disk::ExistingChange;
use datazen_ui_api::ObjectFilterPrefs;
use serde_json::{Map, Value};

const FLAG: &str = "hideSystemSchemas";
const INCLUDE: &str = "tableNameInclude";
const EXCLUDE: &str = "tableNameExclude";

pub(crate) enum SavedObjectFilterOutcome {
    Stale,
    UnsupportedShape,
    Unchanged,
    // Exact postimage of the same row plus the descriptor returned by persist.
    // Do not replace it with a later path read.
    Saved(SavedDeleteTicket),
}

fn object_filter(raw: &Value) -> Result<Option<&Map<String, Value>>, ()> {
    let Some(options) = raw.get("options").filter(|options| !options.is_null()) else {
        return Ok(None);
    };
    let options = options.as_object().ok_or(())?;
    options
        .get("objectFilter")
        .filter(|leaf| !leaf.is_null())
        .map(|leaf| leaf.as_object().ok_or(()))
        .transpose()
}

fn trimmed(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

fn prefs(leaf: Option<&Map<String, Value>>) -> Result<ObjectFilterPrefs, ()> {
    let Some(leaf) = leaf else {
        return Ok(ObjectFilterPrefs::default());
    };
    let hide_system_schemas = leaf
        .get(FLAG)
        .map(|v| v.as_bool().ok_or(()))
        .transpose()?
        .filter(|flag| *flag);
    let text = |key| -> Result<Option<String>, ()> {
        let value = leaf
            .get(key)
            .map(|v| {
                v.as_str()
                    .filter(|pattern| {
                        pattern.len()
                            <= datazen_ui_api::native_saved_object_filter::MAX_PATTERN_BYTES
                    })
                    .ok_or(())
            })
            .transpose()?;
        Ok(trimmed(value).map(str::to_owned))
    };
    Ok(ObjectFilterPrefs {
        hide_system_schemas,
        table_name_include: text(INCLUDE)?,
        table_name_exclude: text(EXCLUDE)?,
    })
}

impl SavedDeleteTicket {
    /// Caller uses the current live owner's retained, authenticated revision.
    /// Exposes only the three known presentation settings.
    pub(crate) fn saved_object_filter_prefs(&self) -> Option<ObjectFilterPrefs> {
        prefs(object_filter(&self.snapshot).ok()?).ok()
    }
}

impl FileConnectionRepository {
    /// Mutates only options.objectFilter; all revision comparisons are against
    /// the exact descriptor and raw row parsed while holding the sidecar.
    /// A successful no-op keeps the caller's original revision.
    pub(crate) fn commit_saved_object_filter(
        &self,
        scope: &ConnectionScope,
        ticket: &SavedDeleteTicket,
        draft: &ObjectFilterPrefs,
    ) -> Result<SavedObjectFilterOutcome, ConnectionRepositoryError> {
        check_scope(scope)?;
        enum Checked {
            Unsupported,
            Unchanged,
            Replacement(Value),
        }
        let result = self.transaction_existing(|file, store| {
            if !same_file(&ticket.file, file).map_err(file_version_error)? {
                return Ok(ExistingChange::Reject);
            }
            let Some(index) = unique_row(store, &ticket.id) else {
                return Ok(ExistingChange::Reject);
            };
            let raw = snapshot(store, index)?;
            if raw != ticket.snapshot {
                return Ok(ExistingChange::Reject);
            }
            let Ok(leaf) = object_filter(&raw) else {
                return Ok(ExistingChange::Keep(Checked::Unsupported));
            };
            let Ok(old) = prefs(leaf) else {
                return Ok(ExistingChange::Keep(Checked::Unsupported));
            };
            let normalized = ObjectFilterPrefs {
                hide_system_schemas: draft.hide_system_schemas.filter(|flag| *flag),
                table_name_include: trimmed(draft.table_name_include.as_deref()).map(str::to_owned),
                table_name_exclude: trimmed(draft.table_name_exclude.as_deref()).map(str::to_owned),
            };
            if normalized == old {
                return Ok(ExistingChange::Keep(Checked::Unchanged));
            }

            // Do not flatten or deserialize future nested preferences.
            let mut map = leaf.cloned().unwrap_or_default();
            for (key, value) in [
                (FLAG, normalized.hide_system_schemas.map(Value::Bool)),
                (INCLUDE, normalized.table_name_include.map(Value::String)),
                (EXCLUDE, normalized.table_name_exclude.map(Value::String)),
            ] {
                if let Some(value) = value {
                    map.insert(key.into(), value);
                } else {
                    map.remove(key);
                }
            }
            if store.connections[index]
                .set_saved_object_filter(map)
                .is_none()
            {
                return Ok(ExistingChange::Keep(Checked::Unsupported));
            }
            Ok(ExistingChange::Write(Checked::Replacement(snapshot(
                store, index,
            )?)))
        })?;
        Ok(match result {
            Some((Checked::Unsupported, None)) => SavedObjectFilterOutcome::UnsupportedShape,
            Some((Checked::Unchanged, None)) => SavedObjectFilterOutcome::Unchanged,
            Some((Checked::Replacement(snapshot), Some(file))) => {
                SavedObjectFilterOutcome::Saved(SavedDeleteTicket {
                    id: ticket.id.clone(),
                    name: ticket.name.clone(),
                    snapshot,
                    file,
                })
            }
            _ => SavedObjectFilterOutcome::Stale,
        })
    }
}

#[cfg(test)]
mod tests;
