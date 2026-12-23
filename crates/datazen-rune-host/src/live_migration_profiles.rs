//! File repository for saved Rune migration configurations. The typed records
//! and wire format are shared with the existing desktop tools; the worker
//! returns only stable configuration and a revision-bound selection.

#[path = "live_migration_profiles/model.rs"]
mod model;

use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use crate::secrets::{load_master_key, resolve_key_backend, KeyBackend};
use chrono::{TimeDelta, Utc};
use datazen::connection::application::ConnectionService;
use datazen::connection_import::{decrypt_field, encrypt_field};
use datazen::migration::data_sync::profile::SyncProfile;
use datazen_ui_api::native_migration_profiles::{
    Draft, Error, Kind, Reply, Request, Revision, Summary,
};
use model::StoredProfile;
use serde_json::Value;

const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

pub(super) async fn run(
    data_dir: &Path,
    connections: &ConnectionService,
    allowed: Option<&[String]>,
    kind: Kind,
    request: Request,
) -> Result<Reply, Error> {
    let store = ProfileFile::new(data_dir, kind);
    match request {
        Request::List => Ok(Reply::List(store.summaries(&store.read()?))),
        Request::Load(expected) => {
            let (_, stored) = store.current(&store.read()?, &expected)?;
            let profile = stored.summary();
            let draft = stored.into_draft()?;
            check_connections(connections, allowed, kind, &draft).await?;
            // A profile can be deleted or changed while the current saved
            // connections are being resolved.
            store.current(&store.read()?, &expected)?;
            Ok(Reply::Loaded { profile, draft })
        }
        Request::Save {
            expected,
            mut draft,
        } => {
            draft.name = draft.name.trim().to_owned();
            if draft.name.is_empty() {
                return Err(Error::Invalid);
            }
            let target_engine = check_connections(connections, allowed, kind, &draft).await?;
            if draft
                .tables
                .iter()
                .any(|table| table.ddl_override.is_some())
            {
                model::validate_ddl_edits(
                    target_engine.as_ref().ok_or(Error::UnsupportedScope)?,
                    &mut draft,
                )?;
            }
            store.save(expected.as_ref(), draft)
        }
        Request::Delete(expected) => store.delete(&expected),
    }
}

async fn check_connections(
    service: &ConnectionService,
    allowed: Option<&[String]>,
    kind: Kind,
    draft: &Draft,
) -> Result<Option<String>, Error> {
    let scope = crate::host_connection_scope();
    let mut target_engine = None;
    for (index, endpoint) in std::iter::once(&draft.source)
        .chain(draft.target.as_ref())
        .enumerate()
    {
        let id = &endpoint.connection_id;
        if id.trim().is_empty() {
            return Err(Error::Invalid);
        }
        if allowed.is_some_and(|ids| !ids.contains(id)) {
            return Err(Error::MissingConnection);
        }
        let configured = service
            .get(&scope, id)
            .await
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::MissingConnection)?;
        let tool = match kind {
            Kind::Transfer => super::live_sync_child::Tool::Transfer,
            Kind::Sync => super::live_sync_child::Tool::Sync,
            Kind::Schema => super::live_sync_child::Tool::Schema,
        };
        if !tool.supports_engine(&configured.database_type) {
            return Err(Error::UnsupportedScope);
        }
        if index == 1 {
            target_engine = Some(configured.database_type);
        }
    }
    Ok(target_engine)
}

struct ProfileFile {
    directory: PathBuf,
    kind: Kind,
    key_backend: KeyBackend,
}

impl ProfileFile {
    fn new(directory: &Path, kind: Kind) -> Self {
        Self {
            directory: directory.to_owned(),
            kind,
            key_backend: resolve_key_backend(),
        }
    }

    fn filename(&self) -> &'static str {
        match self.kind {
            Kind::Transfer => "transfer_profiles.json",
            Kind::Sync => "sync_profiles.json",
            Kind::Schema => "schema_diff_profiles.enc",
        }
    }

    fn read(&self) -> Result<Vec<Value>, Error> {
        let path = self.directory.join(self.filename());
        let file = match no_symlink_open(&path, false) {
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(Error::Unreadable),
            Ok(file) => file,
        };
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| Error::Unreadable)?;
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(Error::Unreadable);
        }
        let rows: Vec<Value> = if self.kind == Kind::Schema {
            let key = load_master_key(&self.directory, self.key_backend, false)
                .map_err(|_| Error::Unreadable)?;
            let encrypted = std::str::from_utf8(&bytes).map_err(|_| Error::Unreadable)?;
            let json = decrypt_field(encrypted, &key).map_err(|_| Error::Unreadable)?;
            serde_json::from_str(&json)
        } else {
            serde_json::from_slice(&bytes)
        }
        .map_err(|_| Error::Unreadable)?;
        let mut ids = HashSet::new();
        for row in &rows {
            if let Some(id) = row["id"].as_str().filter(|id| !id.trim().is_empty()) {
                if !ids.insert(id) {
                    return Err(Error::Unreadable);
                }
            }
        }
        Ok(rows)
    }

    fn summaries(&self, rows: &[Value]) -> Vec<Summary> {
        // Keep unreadable rows on disk while exposing the valid profiles.
        rows.iter()
            .filter_map(|value| StoredProfile::decode(self.kind, value).ok())
            .map(|profile| profile.summary())
            .collect()
    }

    fn current(
        &self,
        rows: &[Value],
        revision: &Revision,
    ) -> Result<(usize, StoredProfile), Error> {
        let (index, row) = rows
            .iter()
            .enumerate()
            .find(|(_, row)| row["id"].as_str() == Some(&revision.id))
            .ok_or(Error::Stale)?;
        let profile = StoredProfile::decode(self.kind, row)?;
        if profile.summary().revision != *revision {
            return Err(Error::Stale);
        }
        Ok((index, profile))
    }

    fn save(&self, expected: Option<&Revision>, draft: Draft) -> Result<Reply, Error> {
        let _lock = self.writer()?;
        let mut rows = self.read()?;
        let now = Utc::now();
        let (index, id, created_at, updated_at) = match expected {
            None => (None, uuid::Uuid::new_v4().to_string(), now, now),
            Some(expected) => {
                let (index, profile) = self.current(&rows, expected)?;
                let (created, previous) = profile.dates();
                // An older or unsupported payload selected by the UI must
                // not be silently replaced by a reduced configuration.
                profile.into_draft()?;
                let next = previous
                    .checked_add_signed(TimeDelta::nanoseconds(1))
                    .ok_or(Error::Invalid)?;
                (Some(index), expected.id.clone(), created, now.max(next))
            }
        };
        let profile = StoredProfile::from_draft(self.kind, id, draft, created_at, updated_at)?;
        let encoded = profile.encode()?;
        if let Some(index) = index {
            rows[index] = encoded;
        } else {
            rows.push(encoded);
        }
        let list = self.summaries(&rows);
        self.persist(&rows)?;
        Ok(Reply::Saved {
            profile: profile.summary(),
            list,
        })
    }

    fn delete(&self, expected: &Revision) -> Result<Reply, Error> {
        let _lock = self.writer()?;
        let mut rows = self.read()?;
        let (index, _) = self.current(&rows, expected)?;
        rows.remove(index);
        let list = self.summaries(&rows);
        self.persist(&rows)?;
        Ok(Reply::Deleted(list))
    }

    fn writer(&self) -> Result<File, Error> {
        fs::create_dir_all(&self.directory).map_err(|_| Error::Unwritable)?;
        let path = self.directory.join(format!("{}.lock", self.filename()));
        let lock = no_symlink_open(&path, true).map_err(|_| Error::Unwritable)?;
        lock.try_lock().map_err(|_| Error::Unwritable)?;
        Ok(lock)
    }

    fn persist(&self, values: &[Value]) -> Result<(), Error> {
        let path = self.directory.join(self.filename());
        let bytes = if self.kind == Kind::Schema {
            let json = serde_json::to_string(values).map_err(|_| Error::Invalid)?;
            let allow_create = match fs::symlink_metadata(&path) {
                Ok(metadata) if metadata.is_file() => false,
                Err(error) if error.kind() == ErrorKind::NotFound => true,
                _ => return Err(Error::Unwritable),
            };
            let key = load_master_key(&self.directory, self.key_backend, allow_create)
                .map_err(|_| Error::Unwritable)?;
            encrypt_field(&json, &key)
                .map_err(|_| Error::Unwritable)?
                .into_bytes()
        } else {
            serde_json::to_vec_pretty(values).map_err(|_| Error::Invalid)?
        };
        if bytes.len() as u64 > MAX_FILE_BYTES {
            return Err(Error::Unwritable);
        }
        let mut output =
            tempfile::NamedTempFile::new_in(&self.directory).map_err(|_| Error::Unwritable)?;
        output.write_all(&bytes).map_err(|_| Error::Unwritable)?;
        output.as_file().sync_all().map_err(|_| Error::Unwritable)?;
        output.persist(path).map_err(|_| Error::Unwritable)?;
        Ok(())
    }
}

fn no_symlink_open(path: &Path, writer: bool) -> std::io::Result<File> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => return Err(ErrorKind::InvalidData.into()),
        Ok(_) => {}
        Err(err) if err.kind() == ErrorKind::NotFound && writer => {}
        Err(err) => return Err(err),
    }
    let mut open = OpenOptions::new();
    open.read(true).write(writer).create(writer);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        open.mode(0o600).custom_flags(
            (rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK).bits() as i32,
        );
    }
    let file = open.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(ErrorKind::InvalidData.into());
    }
    Ok(file)
}

/// Recovery matches the same canonical file that the live settings writer
/// updates. Only the named row becomes a scoped restore candidate.
pub(super) fn read_sync_profile(data_dir: &Path, id: &str) -> Option<SyncProfile> {
    let store = ProfileFile::new(data_dir, Kind::Sync);
    let rows = store.read().ok()?;
    let row = rows.iter().find(|row| row["id"].as_str() == Some(id))?;
    if let Ok(StoredProfile::Sync(profile)) = StoredProfile::decode(Kind::Sync, row) {
        Some(profile)
    } else {
        None
    }
}

#[cfg(test)]
#[path = "live_migration_profiles/tests.rs"]
mod tests;

/// Read existing migration presets without opening either database or creating
/// files. A failed kind or row makes coverage incomplete, but the other known
/// references are still useful to the preview.
pub(super) fn collect_connection_impact(
    data_dir: &Path,
    connection_id: &str,
    impact: &mut datazen::connection::impact::ConnectionImpact,
) {
    use datazen::connection::impact::{ReferenceCoverage, ReferenceKind, ReferencePoint};

    let mut complete = !connection_id.is_empty();
    if complete {
        for (kind, prefix) in [
            (Kind::Transfer, "transfer"),
            (Kind::Sync, "sync"),
            (Kind::Schema, "schemaDiff"),
        ] {
            let Ok(rows) = ProfileFile::new(data_dir, kind).read() else {
                complete = false;
                continue;
            };
            for row in rows {
                let Ok(stored) = StoredProfile::decode(kind, &row) else {
                    complete = false;
                    continue;
                };
                let summary = stored.summary();
                let Ok(draft) = stored.into_draft() else {
                    complete = false;
                    continue;
                };
                for (endpoint, role) in std::iter::once((&draft.source, "source"))
                    .chain(draft.target.as_ref().map(|target| (target, "target")))
                {
                    if endpoint.connection_id == connection_id {
                        impact.references.push(ReferencePoint {
                            kind: ReferenceKind::MigrationPreset,
                            id: summary.revision.id.clone(),
                            parent_id: Some(prefix.to_owned()),
                            label: summary.name.clone(),
                            role: role.to_owned(),
                        });
                    }
                }
            }
        }
    }
    impact.coverage.insert(
        ReferenceKind::MigrationPreset,
        if complete {
            ReferenceCoverage::Inspected
        } else {
            ReferenceCoverage::Unavailable
        },
    );
    impact.sort_and_dedup();
}
