//! Exact-ID mutation of a known existing native Workflow document. The store's
//! mutex coordinates current-process callers only. The fresh store-path and revision checks
//! detect observed external changes; they are not a cross-process CAS.
use super::{FileWorkflowStore, WorkflowDefinitionRecord, WorkflowVisibility};
use datazen_ui_api::native_workflow_edit::{CreateInput, Document, Error, Input};
#[cfg(test)]
use datazen_ui_api::native_workflow_edit::{Draft, Step, StepKind, Variable};
mod create_document;
mod document_schema;
mod draft_document;
#[path = "workflow_edit/step_edit.rs"]
mod step_edit;
use create_document::{create_document, serialize_create_draft};
use document_schema::{has_opaque_reference, optional, require_fields, set, string};
#[cfg(test)]
use document_schema::CREATE_FIELDS;
use draft_document::{
    can_append_variable, can_edit_variable_metadata, projection, removable_variable_rows,
    replacement, unused_rename_slots, validate,
};
use serde_json::value::RawValue;
use serde_yaml::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, Metadata},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::SystemTime,
};

const LEAF: &str = "workflows.json";
const FILE_MAX: usize = 4 * 1024 * 1024;
const YAML_MAX: usize = 256 * 1024;
const MAX_STEPS: usize = 128;

#[derive(Debug, PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    #[cfg(unix)]
    unix: (u64, u64, i64, i64),
}

#[derive(PartialEq, Eq)]
struct Blob {
    stamp: Stamp,
    raw: Vec<u8>,
}

fn stamp(st: &Metadata) -> Stamp {
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Stamp {
        len: st.len(),
        modified: st.modified().ok(),
        created: st.created().ok(),
        #[cfg(unix)]
        unix: (st.dev(), st.ino(), st.ctime(), st.ctime_nsec()),
    }
}

fn ordinary(path: &Path) -> Result<Metadata, Error> {
    let st = fs::symlink_metadata(path).map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            Error::Missing
        } else {
            Error::Unavailable
        }
    })?;
    if !st.is_file() || st.permissions().readonly() {
        return Err(Error::Unavailable);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if st.nlink() != 1 || st.mode() & 0o7022 != 0 {
            return Err(Error::Unavailable);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT: don't follow a replacement.
        if st.file_attributes() & 0x400 != 0 {
            return Err(Error::Unavailable);
        }
    }
    Ok(st)
}

fn read(path: &Path) -> Result<Blob, Error> {
    let before = stamp(&ordinary(path)?);
    if before.len > FILE_MAX as u64 {
        return Err(Error::Unsupported);
    }
    let mut file = File::open(path).map_err(|_| Error::Unavailable)?;
    if stamp(&file.metadata().map_err(|_| Error::Unavailable)?) != before {
        return Err(Error::Changed);
    }
    let mut raw = Vec::new();
    (&mut file)
        .take(FILE_MAX as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| Error::Unavailable)?;
    if raw.len() as u64 != before.len
        || stamp(&file.metadata().map_err(|_| Error::Changed)?) != before
        || stamp(&ordinary(path).map_err(|_| Error::Changed)?) != before
    {
        return Err(Error::Changed);
    }
    Ok(Blob { stamp: before, raw })
}

fn revision(blob: &Blob, id: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"datazen-native-workflow-edit-v2");
    digest.update((id.len() as u64).to_be_bytes());
    digest.update(id.as_bytes());
    digest.update(format!("{:?}", blob.stamp).as_bytes());
    digest.update(&blob.raw);
    format!("{:x}", digest.finalize())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn bounded_text(value: &str, max: usize) -> bool {
    value.len() <= max
        && !value
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r')
}

fn yaml(source: &str) -> Result<Value, Error> {
    if source.len() > YAML_MAX {
        return Err(Error::Unsupported);
    }
    let value: Value = serde_yaml::from_str(source).map_err(|_| Error::Invalid)?;
    if !value.is_mapping() {
        return Err(Error::Invalid);
    }
    Ok(value)
}

fn inspect(
    blob: &Blob,
    id: &str,
    cache: &[WorkflowDefinitionRecord],
) -> Result<(Vec<Box<RawValue>>, usize), Error> {
    if !valid_id(id) {
        return Err(Error::Invalid);
    }
    let raw: Vec<Box<RawValue>> = serde_json::from_slice(&blob.raw).map_err(|_| Error::Invalid)?;
    let records: Vec<WorkflowDefinitionRecord> = raw
        .iter()
        .map(|r| serde_json::from_str(r.get()).map_err(|_| Error::Invalid))
        .collect::<Result<_, _>>()?;
    if records.as_slice() != cache {
        return Err(Error::Changed);
    }
    let mut same = records.iter().enumerate().filter(|(_, r)| r.id == id);
    let (index, selected) = same.next().ok_or(Error::Missing)?;
    if same.next().is_some() || selected.visibility != WorkflowVisibility::User {
        return Err(Error::Missing);
    }
    Ok((raw, index))
}

impl FileWorkflowStore {
    fn edit_path(&self) -> Result<PathBuf, Error> {
        let root = self.edit_root.as_ref().ok_or(Error::Unavailable)?;
        let parent = self.path.parent().ok_or(Error::Unavailable)?;
        if self.path.file_name().and_then(|p| p.to_str()) != Some(LEAF)
            || fs::canonicalize(parent).map_err(|_| Error::Unavailable)? != *root
        {
            return Err(Error::Changed);
        }
        Ok(root.join(LEAF))
    }

    pub(crate) fn workflow_for_monitor(&self, id: &str) -> Option<WorkflowDefinitionRecord> {
        let records = self.state.lock().ok()?;
        let disk = read(&self.edit_path().ok()?).ok()?;
        let _: crate::strict_json::UniqueJson = serde_json::from_slice(&disk.raw).ok()?;
        let rows: Vec<WorkflowDefinitionRecord> = serde_json::from_slice(&disk.raw).ok()?;
        if rows.as_slice() != records.as_slice() {
            return None;
        }
        rows.into_iter().find(|record| record.id == id)
    }

    pub(crate) fn native_create_preview(input: CreateInput) -> Result<Document, Error> {
        let CreateInput::Visual { id, draft } = input else {
            return create_document(input);
        };
        // Switching to YAML is a draft projection. Saving still validates the
        // complete document, including the ID, name, and all steps.
        let yaml = serialize_create_draft(&id, &draft)?;
        Ok(Document {
            id,
            title: draft.name.clone(),
            revision: String::new(),
            editable_variable_metadata: false,
            renamable_variable_rows: vec![],
            removable_variable_rows: vec![],
            can_append_variable: false,
            draft: Some(draft),
            yaml,
        })
    }

    pub(crate) fn native_create(&self, input: CreateInput) -> Result<(), Error> {
        let document = create_document(input)?;
        let draft = document.draft.ok_or(Error::Invalid)?;
        let now = chrono::Utc::now().to_rfc3339();
        let record = WorkflowDefinitionRecord {
            id: document.id,
            name: draft.name,
            description: draft.description,
            visibility: WorkflowVisibility::User,
            definition_yaml: document.yaml,
            created_at: now.clone(),
            updated_at: now,
        };
        let mut cache = self.state.lock().map_err(|_| Error::Unavailable)?;
        self.append_new_record(&mut cache, record, false)
    }

    /// Shared persistence operation for a newly created workflow. Keep unrelated
    /// rows as raw JSON and reject a changed/stale store. The caller holds the
    /// same in-process mutex as ordinary workflow upserts and deletes.
    pub(super) fn append_new_record(
        &self,
        cache: &mut Vec<WorkflowDefinitionRecord>,
        record: WorkflowDefinitionRecord,
        strict_stock_append: bool,
    ) -> Result<(), Error> {
        let path = self.edit_path()?;
        let original = match read(&path) {
            Ok(blob) => Some(blob),
            Err(Error::Missing) if cache.is_empty() => None,
            Err(Error::Missing) => return Err(Error::Changed),
            Err(error) => return Err(error),
        };
        let mut rows: Vec<Box<RawValue>> = match original.as_ref() {
            Some(blob) => {
                if strict_stock_append {
                    let _: crate::strict_json::UniqueJson =
                        serde_json::from_slice(&blob.raw).map_err(|_| Error::Invalid)?;
                }
                let raw: Vec<Box<RawValue>> =
                    serde_json::from_slice(&blob.raw).map_err(|_| Error::Invalid)?;
                let decoded = raw
                    .iter()
                    .map(|r| serde_json::from_str(r.get()))
                    .collect::<Result<Vec<WorkflowDefinitionRecord>, _>>()
                    .map_err(|_| Error::Invalid)?;
                if decoded.as_slice() != cache.as_slice() {
                    return Err(Error::Changed);
                }
                raw
            }
            None => Vec::new(),
        };
        if cache.iter().any(|existing| existing.id == record.id) {
            return Err(Error::DuplicateId);
        }
        rows.push(to_raw(&record)?);
        let bytes = serde_json::to_vec_pretty(&rows).map_err(|_| Error::Invalid)?;
        if bytes.len() > FILE_MAX {
            return Err(Error::Unsupported);
        }
        let parent = path.parent().ok_or(Error::Unavailable)?;
        let mut stage = tempfile::Builder::new()
            .prefix(".workflow-create-")
            .tempfile_in(parent)
            .map_err(|_| Error::Unavailable)?;
        stage.write_all(&bytes).map_err(|_| Error::Unavailable)?;
        if original.is_some() {
            stage
                .as_file()
                .set_permissions(ordinary(&path)?.permissions())
                .map_err(|_| Error::Unavailable)?;
        }
        stage.as_file().sync_all().map_err(|_| Error::Unavailable)?;
        if self.edit_path()? != path {
            return Err(Error::Changed);
        }
        match original {
            Some(blob) => {
                // Same in-process lock and observed-change check as Edit;
                // the final replacement is not a cross-process CAS.
                if read(&path).map_err(|_| Error::Changed)? != blob {
                    return Err(Error::Changed);
                }
                stage.persist(&path).map_err(|_| Error::Unavailable)?;
            }
            None => {
                stage.persist_noclobber(&path).map_err(|error| {
                    if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                        Error::Changed
                    } else {
                        Error::Unavailable
                    }
                })?;
            }
        }
        cache.push(record);
        Ok(())
    }

    /// Publish a fresh recipe for one card. The original remains readable until
    /// the dashboard swaps its reference, including after an interrupted save.
    pub(super) fn publish_report_revision(
        &self,
        expected: &WorkflowDefinitionRecord,
        definition: super::WorkflowDefinition,
        publish: impl FnOnce() -> Result<(), datazen_ui_api::native_dashboard_widget_edit::Error>,
    ) -> Result<(), datazen_ui_api::native_dashboard_widget_edit::Error> {
        use datazen::workflow::domain::repository::encode_definition;
        use datazen_ui_api::native_dashboard_widget_edit::Error as SaveError;
        let path = self.edit_path().map_err(|_| SaveError::PersistFailed)?;
        let mut cache = self.state.lock().map_err(|_| SaveError::Unavailable)?;
        if cache.iter().find(|row| row.id == expected.id) != Some(expected) {
            return Err(SaveError::Stale);
        }
        let before = read(&path).map_err(|_| SaveError::Stale)?;
        let parent = path.parent().ok_or(SaveError::Unavailable)?;
        let mut rollback = tempfile::Builder::new()
            .prefix(".report-recipe-rollback-")
            .tempfile_in(parent)
            .map_err(|_| SaveError::PersistFailed)?;
        rollback
            .write_all(&before.raw)
            .map_err(|_| SaveError::PersistFailed)?;
        rollback
            .as_file()
            .set_permissions(ordinary(&path).map_err(|_| SaveError::Stale)?.permissions())
            .map_err(|_| SaveError::PersistFailed)?;
        rollback
            .as_file()
            .sync_all()
            .map_err(|_| SaveError::PersistFailed)?;
        let now = chrono::Utc::now().to_rfc3339();
        let record = WorkflowDefinitionRecord {
            definition_yaml: encode_definition(&definition).map_err(|_| SaveError::Refused)?,
            id: definition.id,
            name: definition.name,
            description: definition.description,
            visibility: WorkflowVisibility::DashboardHidden,
            created_at: now.clone(),
            updated_at: now,
        };
        if read(&path).map_err(|_| SaveError::Stale)? != before {
            return Err(SaveError::Stale);
        }
        self.append_new_record(&mut cache, record, true)
            .map_err(|_| SaveError::PersistFailed)?;
        let appended = read(&path);
        if let Err(error) = publish() {
            if appended
                .as_ref()
                .is_ok_and(|snapshot| read(&path).is_ok_and(|current| current == *snapshot))
                && rollback.persist(&path).is_ok()
            {
                cache.pop();
            } else {
                tracing::error!(
                    "could not restore the workflow store after an unpublished dashboard edit"
                );
            }
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn native_edit_open(&self, id: &str) -> Result<Document, Error> {
        let cache = self.state.lock().map_err(|_| Error::Unavailable)?;
        let mut rows = cache.iter().filter(|r| r.id == id);
        let selected = rows.next().ok_or(Error::Missing)?;
        if rows.next().is_some() || selected.visibility != WorkflowVisibility::User {
            return Err(Error::Missing);
        }
        // Viewing a real selected definition does not require writer
        // eligibility: unsupported/legacy data can still show its full YAML.
        let mut document = Document {
            id: id.to_owned(),
            title: selected.name.clone(),
            revision: String::new(),
            draft: None,
            editable_variable_metadata: false,
            renamable_variable_rows: vec![],
            removable_variable_rows: vec![],
            can_append_variable: false,
            yaml: selected.definition_yaml.clone(),
        };
        if document.yaml.len() > YAML_MAX {
            return Err(Error::Unsupported);
        }
        let eligible = (|| {
            let path = self.edit_path()?;
            let blob = read(&path)?;
            inspect(&blob, id, &cache)?;
            yaml(&document.yaml)?;
            let draft = projection(&document.yaml, id)?;
            if draft.name != selected.name || draft.description != selected.description {
                return Err(Error::Unsupported);
            }
            validate(&draft)?;
            Ok((revision(&blob, id), draft))
        })();
        if let Ok((revision, draft)) = eligible {
            document.revision = revision;
            document.editable_variable_metadata = can_edit_variable_metadata(&draft);
            let source = yaml(&document.yaml)?;
            document.renamable_variable_rows = unused_rename_slots(&source, &draft);
            document.removable_variable_rows = removable_variable_rows(&source, &draft);
            document.can_append_variable = can_append_variable(&source, &draft);
            document.draft = Some(draft);
        }
        Ok(document)
    }

    pub(crate) fn native_edit_preview(
        &self,
        id: &str,
        expected: &str,
        input: Input,
    ) -> Result<Document, Error> {
        let cache = self.state.lock().map_err(|_| Error::Unavailable)?;
        let blob = read(&self.edit_path()?)?;
        let (_, index) = inspect(&blob, id, &cache)?;
        let revision = revision(&blob, id);
        if expected != revision.as_str() {
            return Err(Error::Changed);
        }
        let original = &cache[index].definition_yaml;
        let previous = projection(original, id)?;
        if matches!(&input, Input::Visual(draft) if draft.variables.len() != previous.variables.len()
            || previous.variables.iter().zip(&draft.variables).any(|(old, next)| old.kind != next.kind))
        {
            return Err(Error::Unsupported);
        }
        let renamable_variable_rows = unused_rename_slots(&yaml(original)?, &previous);
        let (draft, yaml) = replacement(&cache[index], input)?;
        Ok(Document {
            id: id.to_owned(),
            title: draft.name.clone(),
            revision,
            renamable_variable_rows,
            removable_variable_rows: vec![],
            can_append_variable: false,
            editable_variable_metadata: can_edit_variable_metadata(&draft),
            draft: Some(draft),
            yaml,
        })
    }

    pub(crate) fn native_edit_save(
        &self,
        id: &str,
        expected: &str,
        input: Input,
    ) -> Result<(), Error> {
        let mut cache = self.state.lock().map_err(|_| Error::Unavailable)?;
        let path = self.edit_path()?;
        let blob = read(&path)?;
        let (mut raw, i) = inspect(&blob, id, &cache)?;
        if revision(&blob, id) != expected {
            return Err(Error::Changed);
        }
        let selected = &cache[i];
        let (draft, yaml) = replacement(selected, input)?;
        if draft.name == selected.name
            && draft.description == selected.description
            && yaml == selected.definition_yaml
        {
            return Ok(());
        }

        let mut obj = distinct_fields(raw[i].get())?;
        let mut changed = selected.clone();
        changed.name = draft.name;
        changed.description = draft.description;
        changed.definition_yaml = yaml;
        changed.updated_at = chrono::Utc::now().to_rfc3339();
        for (key, value) in [
            ("name", &changed.name),
            ("description", &changed.description),
            ("definitionYaml", &changed.definition_yaml),
            ("updatedAt", &changed.updated_at),
        ] {
            obj.insert(key.to_owned(), to_raw(value)?);
        }
        raw[i] = to_raw(&obj)?;
        self.persist_observed_workflows(&path, &blob, &raw)?;
        cache[i] = changed;
        Ok(())
    }

    pub(crate) fn delete_observed_workflow(
        &self,
        reviewed: &WorkflowDefinitionRecord,
    ) -> Result<(), Error> {
        let mut cache = self.state.lock().map_err(|_| Error::Unavailable)?;
        let path = self.edit_path()?;
        let blob = read(&path)?;
        let (mut raw, index) = inspect(&blob, &reviewed.id, &cache)?;
        if cache.get(index) != Some(reviewed) {
            return Err(Error::Changed);
        }
        raw.remove(index);
        self.persist_observed_workflows(&path, &blob, &raw)?;
        cache.remove(index);
        Ok(())
    }

    fn persist_observed_workflows(
        &self,
        path: &Path,
        blob: &Blob,
        raw: &[Box<RawValue>],
    ) -> Result<(), Error> {
        let bytes = serde_json::to_vec_pretty(raw).map_err(|_| Error::Invalid)?;
        if bytes.len() > FILE_MAX {
            return Err(Error::Unsupported);
        }
        let parent = path.parent().ok_or(Error::Unavailable)?;
        let original_mode = ordinary(path)?.permissions();
        let mut stage = tempfile::Builder::new()
            .prefix(".workflow-edit-")
            .tempfile_in(parent)
            .map_err(|_| Error::Unavailable)?;
        stage
            .write_all(&bytes)
            .and_then(|_| stage.as_file().set_permissions(original_mode))
            .and_then(|_| stage.as_file().sync_all())
            .map_err(|_| Error::Unavailable)?;
        if self.edit_path()? != path || &read(path).map_err(|_| Error::Changed)? != blob {
            return Err(Error::Changed);
        }
        stage.persist(path).map_err(|_| Error::Unavailable)?;
        Ok(())
    }
}

fn to_raw(value: &impl serde::Serialize) -> Result<Box<RawValue>, Error> {
    serde_json::value::to_raw_value(value).map_err(|_| Error::Invalid)
}

fn distinct_fields(input: &str) -> Result<BTreeMap<String, Box<RawValue>>, Error> {
    use serde::de::{Error as _, MapAccess, Visitor};
    struct Distinct;
    impl<'de> Visitor<'de> for Distinct {
        type Value = BTreeMap<String, Box<RawValue>>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a saved workflow record with distinct fields")
        }
        fn visit_map<M: MapAccess<'de>>(self, mut m: M) -> Result<Self::Value, M::Error> {
            let mut fields = BTreeMap::new();
            while let Some((k, v)) = m.next_entry()? {
                if fields.insert(k, v).is_some() {
                    return Err(M::Error::custom("repeated field"));
                }
            }
            Ok(fields)
        }
    }
    use serde::Deserializer;
    serde_json::Deserializer::from_str(input)
        .deserialize_map(Distinct)
        .map_err(|_| Error::Invalid)
}

#[cfg(test)]
mod tests;
