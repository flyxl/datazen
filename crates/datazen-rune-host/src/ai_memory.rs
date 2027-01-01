//! Encrypted local-memory persistence for the Native Settings management UI.
//! Memory rows live beside Native AI profiles and use the same profile key.
//! The UI contract remains the shared `AiMemory*` API.

use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use chrono::Utc;
use datazen::connection_import::{decrypt_field, encrypt_field};
use datazen_ui_api::{
    native_ai_profiles::NativeAiProfileError, AiMemoryCreateInput, AiMemoryEntry, AiMemoryKind,
    AiMemoryListParams, AiMemoryPage, AiMemoryScopeKind, AiMemorySensitivity, AiMemorySource,
    AiMemoryStats, AiMemoryStatus, AiMemoryUpdateInput,
};
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::secrets::{load_ai_profile_key, resolve_key_backend, KeyBackend};

const MEMORY_FILE_LIMIT: u64 = 8 * 1024 * 1024;
const MEMORY_ENTRY_LIMIT: usize = 10_000;
const MEMORY_PAGE_LIMIT: u64 = 200;

#[derive(Default, Deserialize, Serialize)]
struct MemoryFile {
    #[serde(default)]
    entries: Vec<AiMemoryEntry>,
}

#[derive(Clone)]
pub(crate) struct NativeAiMemoryStore {
    dir: PathBuf,
    key_backend: KeyBackend,
}

impl NativeAiMemoryStore {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("ai"),
            key_backend: resolve_key_backend(),
        }
    }

    #[cfg(test)]
    fn with_file_key(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("ai"),
            key_backend: KeyBackend::File,
        }
    }

    fn path(&self) -> PathBuf {
        self.dir.join("memories.enc")
    }

    pub(crate) fn save_export(
        &self,
        path: &Path,
        contents: &str,
    ) -> Result<(), NativeAiProfileError> {
        if !path.is_absolute()
            || path.file_name().is_none()
            || contents.len() as u64 > MEMORY_FILE_LIMIT
        {
            return Err(NativeAiProfileError::Invalid);
        }
        let parent = path.parent().ok_or(NativeAiProfileError::Invalid)?;
        let file_name = path.file_name().ok_or(NativeAiProfileError::Invalid)?;
        let canonical_parent = parent
            .canonicalize()
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        if self
            .dir
            .canonicalize()
            .is_ok_and(|internal| canonical_parent.join(file_name).starts_with(internal))
        {
            return Err(NativeAiProfileError::Invalid);
        }
        let mut staged = NamedTempFile::new_in(&canonical_parent)
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        staged
            .write_all(contents.as_bytes())
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        staged
            .as_file()
            .sync_all()
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        staged
            .persist(path)
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        Ok(())
    }

    fn read(&self) -> Result<Vec<AiMemoryEntry>, NativeAiProfileError> {
        let mut file = match File::open(self.path()) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(NativeAiProfileError::Unreadable),
        };
        let mut encrypted = String::new();
        Read::by_ref(&mut file)
            .take(MEMORY_FILE_LIMIT + 1)
            .read_to_string(&mut encrypted)
            .map_err(|_| NativeAiProfileError::Unreadable)?;
        if encrypted.len() as u64 > MEMORY_FILE_LIMIT {
            return Err(NativeAiProfileError::Unreadable);
        }
        let key = load_ai_profile_key(&self.dir, self.key_backend, false)
            .map_err(|_| NativeAiProfileError::Unreadable)?;
        let plaintext =
            decrypt_field(&encrypted, &key).map_err(|_| NativeAiProfileError::Unreadable)?;
        let file: MemoryFile =
            serde_json::from_str(&plaintext).map_err(|_| NativeAiProfileError::Unreadable)?;
        validate_entries(&file.entries).map_err(|_| NativeAiProfileError::Unreadable)?;
        Ok(file.entries)
    }

    fn write(&self, entries: &[AiMemoryEntry]) -> Result<(), NativeAiProfileError> {
        validate_entries(entries).map_err(|_| NativeAiProfileError::Invalid)?;
        let key = load_ai_profile_key(&self.dir, self.key_backend, true)
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        let plaintext = serde_json::to_string(&MemoryFile {
            entries: entries.to_vec(),
        })
        .map_err(|_| NativeAiProfileError::Invalid)?;
        let encrypted =
            encrypt_field(&plaintext, &key).map_err(|_| NativeAiProfileError::Unwritable)?;
        if encrypted.len() as u64 > MEMORY_FILE_LIMIT {
            return Err(NativeAiProfileError::Invalid);
        }
        let mut staged =
            NamedTempFile::new_in(&self.dir).map_err(|_| NativeAiProfileError::Unwritable)?;
        staged
            .write_all(encrypted.as_bytes())
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        staged
            .as_file()
            .sync_all()
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        staged
            .persist(self.path())
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        Ok(())
    }

    fn transact<T>(
        &self,
        change: impl FnOnce(&mut Vec<AiMemoryEntry>) -> Result<(T, bool), NativeAiProfileError>,
    ) -> Result<T, NativeAiProfileError> {
        fs::create_dir_all(&self.dir).map_err(|_| NativeAiProfileError::Unwritable)?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.dir.join("memories.lock"))
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        lock.try_lock()
            .map_err(|_| NativeAiProfileError::Unwritable)?;
        let mut entries = self.read()?;
        let (result, changed) = change(&mut entries)?;
        if changed {
            self.write(&entries)?;
        }
        Ok(result)
    }

    pub(crate) fn list(
        &self,
        params: &AiMemoryListParams,
    ) -> Result<AiMemoryPage, NativeAiProfileError> {
        let mut entries = self.read()?;
        let query = params
            .query
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_lowercase);
        entries.retain(|entry| {
            params
                .scope_type
                .is_none_or(|scope| entry.scope_type == scope)
                && params
                    .scope_id
                    .as_deref()
                    .is_none_or(|id| entry.scope_id == id)
                && params.status.is_none_or(|status| entry.status == status)
                && params.kind.is_none_or(|kind| entry.kind == kind)
                && params
                    .connection_id
                    .as_deref()
                    .is_none_or(|id| entry.connection_id.as_deref() == Some(id))
                && query.as_ref().is_none_or(|query| {
                    entry.subject.to_lowercase().contains(query)
                        || entry.content.to_lowercase().contains(query)
                })
        });
        entries.sort_by(|left, right| {
            right
                .updated_at
                .cmp(&left.updated_at)
                .then_with(|| left.id.cmp(&right.id))
        });
        let total = entries.len() as u64;
        let limit = params
            .limit
            .unwrap_or(MEMORY_PAGE_LIMIT)
            .clamp(1, MEMORY_PAGE_LIMIT);
        let offset = params.offset.unwrap_or(0).min(total);
        let page_entries = entries
            .into_iter()
            .skip(offset as usize)
            .take(limit as usize)
            .collect();
        Ok(AiMemoryPage {
            entries: page_entries,
            total,
            limit,
            offset,
        })
    }

    pub(crate) fn create(
        &self,
        input: AiMemoryCreateInput,
    ) -> Result<AiMemoryEntry, NativeAiProfileError> {
        if matches!(
            input.scope_type,
            AiMemoryScopeKind::Org | AiMemoryScopeKind::Organization
        ) {
            return Err(NativeAiProfileError::Invalid);
        }
        let scope_id = match input.scope_type {
            AiMemoryScopeKind::User => input
                .scope_id
                .unwrap_or_else(|| "datazen-native".to_owned()),
            AiMemoryScopeKind::Connection => input
                .scope_id
                .or_else(|| input.connection_id.clone())
                .ok_or(NativeAiProfileError::Invalid)?,
            AiMemoryScopeKind::Database
            | AiMemoryScopeKind::Schema
            | AiMemoryScopeKind::Table
            | AiMemoryScopeKind::Column => input.scope_id.ok_or(NativeAiProfileError::Invalid)?,
            AiMemoryScopeKind::Org | AiMemoryScopeKind::Organization => {
                return Err(NativeAiProfileError::Invalid);
            }
        };
        if scope_id.trim().is_empty()
            || (input.scope_type == AiMemoryScopeKind::Connection
                && input.connection_id.as_deref() != Some(scope_id.as_str()))
        {
            return Err(NativeAiProfileError::Invalid);
        }
        let subject = input.subject.trim();
        if subject.is_empty() || subject.len() > 2048 || input.content.trim().is_empty() {
            return Err(NativeAiProfileError::Invalid);
        }
        if input.content.len() > 64 * 1024
            || input
                .source_ref
                .as_ref()
                .is_some_and(|value| value.len() > 4096 || value.chars().any(char::is_control))
            || input
                .expires_at
                .as_ref()
                .is_some_and(|value| value.len() > 128 || value.chars().any(char::is_control))
        {
            return Err(NativeAiProfileError::Invalid);
        }
        let confidence = input.confidence.unwrap_or(0.5);
        let sensitivity = input.sensitivity.unwrap_or(AiMemorySensitivity::Normal);
        let source = input.source.unwrap_or(AiMemorySource::Explicit);
        if !confidence.is_finite()
            || !(0.0..=1.0).contains(&confidence)
            || sensitivity == AiMemorySensitivity::Secret
            || source == AiMemorySource::Org
        {
            return Err(NativeAiProfileError::Invalid);
        }
        let timestamp = Utc::now().to_rfc3339();
        let entry = AiMemoryEntry {
            id: input.id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
            scope_type: input.scope_type,
            scope_id,
            connection_id: input.connection_id,
            database_name: input.database_name,
            schema_name: input.schema_name,
            table_name: input.table_name,
            column_name: input.column_name,
            kind: input.kind,
            subject: subject.to_owned(),
            content: input.content,
            structured_json: input.structured_json,
            source,
            source_ref: input.source_ref,
            confidence,
            sensitivity,
            status: input.status.unwrap_or(AiMemoryStatus::Active),
            pinned: input.pinned.unwrap_or(false),
            conflict: None,
            use_count: 0,
            last_used_at: None,
            expires_at: input.expires_at,
            created_at: timestamp.clone(),
            updated_at: timestamp,
        };
        self.transact(|entries| {
            if entries.iter().any(|existing| existing.id == entry.id) {
                return Err(NativeAiProfileError::Stale);
            }
            let mut entry = entry;
            if entry.status != AiMemoryStatus::Active {
                let subject = normalize_subject(&entry.subject);
                entry.conflict = Some(entries.iter().any(|existing| {
                    existing.status == AiMemoryStatus::Active
                        && existing.scope_type == entry.scope_type
                        && existing.scope_id == entry.scope_id
                        && existing.kind == entry.kind
                        && normalize_subject(&existing.subject) == subject
                }));
            }
            entries.push(entry.clone());
            Ok((entry, true))
        })
    }

    pub(crate) fn stats(&self) -> Result<AiMemoryStats, NativeAiProfileError> {
        let entries = self.read()?;
        let mut stats = AiMemoryStats::default();
        stats.total = entries.len() as u64;
        for entry in entries {
            *stats
                .by_status
                .entry(entry.status.as_str().to_owned())
                .or_insert(0) += 1;
            *stats
                .by_kind
                .entry(entry.kind.as_str().to_owned())
                .or_insert(0) += 1;
            *stats
                .by_scope
                .entry(entry.scope_type.as_str().to_owned())
                .or_insert(0) += 1;
        }
        Ok(stats)
    }

    pub(crate) fn update(
        &self,
        id: &str,
        patch: AiMemoryUpdateInput,
    ) -> Result<AiMemoryEntry, NativeAiProfileError> {
        self.transact(|entries| {
            let entry = entries
                .iter_mut()
                .find(|entry| entry.id == id)
                .ok_or(NativeAiProfileError::Stale)?;
            if let Some(subject) = patch.subject {
                let subject = subject.trim();
                if subject.is_empty() || subject.len() > 2048 {
                    return Err(NativeAiProfileError::Invalid);
                }
                entry.subject = subject.to_owned();
            }
            if let Some(content) = patch.content {
                if content.trim().is_empty() || content.len() > 64 * 1024 {
                    return Err(NativeAiProfileError::Invalid);
                }
                entry.content = content;
            }
            if let Some(kind) = patch.kind {
                entry.kind = kind;
            }
            if let Some(structured_json) = patch.structured_json {
                entry.structured_json = Some(structured_json);
            }
            if let Some(source_ref) = patch.source_ref {
                if source_ref.len() > 4096 || source_ref.chars().any(char::is_control) {
                    return Err(NativeAiProfileError::Invalid);
                }
                entry.source_ref = Some(source_ref);
            }
            if let Some(confidence) = patch.confidence {
                if !confidence.is_finite() || !(0.0..=1.0).contains(&confidence) {
                    return Err(NativeAiProfileError::Invalid);
                }
                entry.confidence = confidence;
            }
            if let Some(sensitivity) = patch.sensitivity {
                if sensitivity == AiMemorySensitivity::Secret {
                    return Err(NativeAiProfileError::Invalid);
                }
                entry.sensitivity = sensitivity;
            }
            if let Some(status) = patch.status {
                entry.status = status;
            }
            if let Some(pinned) = patch.pinned {
                entry.pinned = pinned;
            }
            if let Some(expires_at) = patch.expires_at {
                if expires_at.chars().any(char::is_control) || expires_at.len() > 128 {
                    return Err(NativeAiProfileError::Invalid);
                }
                entry.expires_at = Some(expires_at);
            }
            entry.updated_at = Utc::now().to_rfc3339();
            Ok((entry.clone(), true))
        })
    }

    pub(crate) fn confirm(&self, id: &str) -> Result<AiMemoryEntry, NativeAiProfileError> {
        self.transact(|entries| {
            let index = entries
                .iter()
                .position(|entry| entry.id == id)
                .ok_or(NativeAiProfileError::Stale)?;
            let timestamp = Utc::now().to_rfc3339();
            let target = entries[index].clone();
            let subject = normalize_subject(&target.subject);
            for entry in entries.iter_mut() {
                if entry.id != target.id
                    && entry.status == AiMemoryStatus::Active
                    && entry.scope_type == target.scope_type
                    && entry.scope_id == target.scope_id
                    && entry.kind == target.kind
                    && normalize_subject(&entry.subject) == subject
                {
                    entry.status = AiMemoryStatus::Archived;
                    entry.updated_at = timestamp.clone();
                }
            }
            let target = &mut entries[index];
            target.status = AiMemoryStatus::Active;
            target.conflict = Some(false);
            target.updated_at = timestamp;
            Ok((target.clone(), true))
        })
    }

    pub(crate) fn reject(&self, id: &str) -> Result<AiMemoryEntry, NativeAiProfileError> {
        self.update(
            id,
            AiMemoryUpdateInput {
                status: Some(AiMemoryStatus::Rejected),
                ..AiMemoryUpdateInput::default()
            },
        )
    }

    pub(crate) fn delete(&self, id: &str) -> Result<bool, NativeAiProfileError> {
        self.transact(|entries| {
            let before = entries.len();
            entries.retain(|entry| entry.id != id);
            Ok((entries.len() != before, entries.len() != before))
        })
    }

    pub(crate) fn export(
        &self,
        format: &str,
        status: Option<AiMemoryStatus>,
    ) -> Result<String, NativeAiProfileError> {
        let mut entries = self.read()?;
        if let Some(status) = status {
            entries.retain(|entry| entry.status == status);
        }
        entries.sort_by(|left, right| {
            left.scope_type
                .as_str()
                .cmp(right.scope_type.as_str())
                .then_with(|| left.subject.cmp(&right.subject))
                .then_with(|| left.id.cmp(&right.id))
        });
        match format {
            "json" => {
                serde_json::to_string_pretty(&entries).map_err(|_| NativeAiProfileError::Unreadable)
            }
            "markdown" => {
                let mut output = String::from("# AI memories\n\n");
                for entry in entries {
                    output.push_str("## ");
                    output.push_str(&entry.subject.replace('\n', " "));
                    output.push_str("\n\n");
                    output.push_str(entry.kind.as_str());
                    output.push_str(" · ");
                    output.push_str(entry.status.as_str());
                    output.push_str(" · ");
                    output.push_str(entry.scope_type.as_str());
                    output.push_str("\n\n");
                    output.push_str(&entry.content);
                    output.push_str("\n\n");
                }
                Ok(output)
            }
            _ => Err(NativeAiProfileError::Invalid),
        }
    }
}

fn normalize_subject(subject: &str) -> String {
    subject
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn validate_entries(entries: &[AiMemoryEntry]) -> Result<(), ()> {
    if entries.len() > MEMORY_ENTRY_LIMIT {
        return Err(());
    }
    let mut ids = std::collections::HashSet::new();
    if entries.iter().any(|entry| {
        entry.id.trim().is_empty()
            || !ids.insert(&entry.id)
            || entry.scope_type == AiMemoryScopeKind::Org
            || entry.scope_type == AiMemoryScopeKind::Organization
            || entry.source == AiMemorySource::Org
            || entry.sensitivity == AiMemorySensitivity::Secret
            || entry.subject.trim().is_empty()
            || entry.content.trim().is_empty()
            || !entry.confidence.is_finite()
            || !(0.0..=1.0).contains(&entry.confidence)
    }) {
        return Err(());
    }
    Ok(())
}

#[cfg(test)]
mod tests;
