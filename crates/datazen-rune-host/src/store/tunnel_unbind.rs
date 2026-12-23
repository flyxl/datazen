//! Review and clear exact saved tunnel references without reading credentials.
use std::{collections::HashSet, fs, io::ErrorKind, path::Path};

use datazen_ui_api::NativeTunnelDeleteError as Error;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
    disk::{open_delete_store_file, try_catalog_write_lock},
    tunnel_dependencies::{canonical_id, read_unique_inspection_json, same_profile_snapshot},
    FileConnectionRepository, StoreFile,
};

pub(crate) struct TunnelReferences {
    pub(crate) names: Vec<String>,
    pub(crate) revision: [u8; 32],
    indices: Vec<usize>,
}

struct Snapshot {
    raw: Value,
    stamp: Option<fs::Metadata>,
}

impl Snapshot {
    fn read(path: &Path) -> Result<Self, Error> {
        match fs::symlink_metadata(path) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Ok(Self {
                    raw: serde_json::json!({"connections":[]}),
                    stamp: None,
                });
            }
            Err(_) => return Err(Error::Unavailable),
            Ok(_) => (),
        }
        let file = open_delete_store_file(path)
            .map_err(|_| Error::Unavailable)?
            .ok_or(Error::Unavailable)?;
        let stamp = file.metadata().map_err(|_| Error::Unavailable)?;
        let raw = read_unique_inspection_json(&file).ok_or(Error::Unavailable)?;
        let snapshot = Self {
            raw,
            stamp: Some(stamp),
        };
        if !snapshot.is_current(path) {
            return Err(Error::Changed);
        }
        Ok(snapshot)
    }

    fn is_current(&self, path: &Path) -> bool {
        if let Some(stamp) = &self.stamp {
            open_delete_store_file(path)
                .ok()
                .flatten()
                .and_then(|file| file.metadata().ok())
                .is_some_and(|current| same_profile_snapshot(stamp, &current))
        } else {
            fs::symlink_metadata(path).is_err_and(|error| error.kind() == ErrorKind::NotFound)
        }
    }

    fn references(&self, tunnel: &str) -> Result<TunnelReferences, Error> {
        if !canonical_id(tunnel) {
            return Err(Error::Unavailable);
        }
        let raw_rows = self
            .raw
            .get("connections")
            .and_then(Value::as_array)
            .ok_or(Error::Unavailable)?;
        let parsed = StoreFile::deserialize(&self.raw).map_err(|_| Error::Unavailable)?;
        let mut ids = HashSet::new();
        let mut names = Vec::new();
        let mut indices = Vec::new();
        let mut revision = Sha256::new();
        for (index, (raw, row)) in raw_rows.iter().zip(&parsed.connections).enumerate() {
            let config = row.config();
            if raw.get("tunnel_id").is_some()
                || !canonical_id(&config.id)
                || !ids.insert(&config.id)
                || config
                    .tunnel_id
                    .as_deref()
                    .is_some_and(|id| !canonical_id(id))
            {
                return Err(Error::Unavailable);
            }
            if config.tunnel_id.as_deref() == Some(tunnel) {
                names.push(config.name.clone());
                indices.push(index);
                serde_json::to_writer(&mut revision, raw).map_err(|_| Error::Unavailable)?;
            }
        }
        Ok(TunnelReferences {
            names,
            revision: revision.finalize().into(),
            indices,
        })
    }

    fn unbind(mut self, path: &Path, indices: &[usize]) -> Result<(), Error> {
        if indices.is_empty() {
            return Ok(());
        }
        let rows = self
            .raw
            .get_mut("connections")
            .and_then(Value::as_array_mut)
            .ok_or(Error::UnbindFailed)?;
        for index in indices {
            let row = rows
                .get_mut(*index)
                .and_then(Value::as_object_mut)
                .ok_or(Error::UnbindFailed)?;
            row.remove("tunnelId");
            row.remove("tunnelKind");
        }
        let parent = path.parent().ok_or(Error::UnbindFailed)?;
        let mut stage = tempfile::NamedTempFile::new_in(parent).map_err(|_| Error::UnbindFailed)?;
        serde_json::to_writer_pretty(stage.as_file_mut(), &self.raw)
            .map_err(|_| Error::UnbindFailed)?;
        stage
            .as_file()
            .sync_all()
            .map_err(|_| Error::UnbindFailed)?;
        if !self.is_current(path) {
            return Err(Error::Changed);
        }
        stage.persist(path).map_err(|_| Error::UnbindFailed)?;
        Ok(())
    }
}

use serde::Deserialize;

impl FileConnectionRepository {
    pub(crate) fn review_tunnel_references(&self, tunnel: &str) -> Result<TunnelReferences, Error> {
        Snapshot::read(&self.path)?.references(tunnel)
    }

    /// Unbind every reviewed reference with one atomic profile-store write.
    /// Keep the profile lock while the caller commits the tunnel removal.
    pub(crate) fn unbind_tunnel_then(
        &self,
        tunnel: &str,
        expected: &[u8; 32],
        finish: impl FnOnce() -> Result<(), Error>,
    ) -> Result<(), Error> {
        let _lock = try_catalog_write_lock(&self.path).map_err(|_| Error::UnbindFailed)?;
        let snapshot = Snapshot::read(&self.path)?;
        let refs = snapshot.references(tunnel)?;
        if &refs.revision != expected || !snapshot.is_current(&self.path) {
            return Err(Error::Changed);
        }
        snapshot.unbind(&self.path, &refs.indices)?;
        finish()
    }
}
