//! Guarded reads and atomic publication of the native Dashboard document.

use super::*;

impl FileDashboardStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        let (document, known_board_shape) = match std::fs::read_to_string(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                (DashboardDocument::default(), true)
            }
            Err(error) => return Err(format!("read {}: {error}", path.display())),
            Ok(text) if text.trim().is_empty() => (DashboardDocument::default(), true),
            Ok(text) => (
                serde_json::from_str(&text)
                    .map_err(|error| format!("parse {}: {error}", path.display()))?,
                known_dashboard_document(&text, false),
            ),
        };
        Ok(Self {
            path: path.to_owned(),
            state: Mutex::new(document),
            known_board_shape,
        })
    }

    pub(super) fn verified_rename_document(
        raw: &[u8],
        expected: &DashboardDocument,
    ) -> Result<serde_json::Value, datazen_ui_api::native_dashboard_board_rename::Error> {
        use datazen_ui_api::native_dashboard_board_rename::Error;

        let crate::strict_json::UniqueJson(original) =
            serde_json::from_slice(raw).map_err(|_| Error::InvalidCatalog)?;
        let mut comparison = original.as_object().cloned().ok_or(Error::InvalidCatalog)?;
        let expected = serde_json::to_value(expected).map_err(|_| Error::InvalidCatalog)?;
        // These two known arrays are omitted by the canonical serializer when
        // empty. Normalize their encoding ONLY for comparison; everything else,
        // including unknown nested fields, must still match the live snapshot.
        for key in [
            "workflow_captures",
            "query_captures",
            "pending_query_reports",
        ] {
            if comparison
                .get(key)
                .and_then(serde_json::Value::as_array)
                .is_some_and(Vec::is_empty)
            {
                comparison.remove(key);
            }
        }
        if serde_json::Value::Object(comparison) != expected {
            return Err(Error::CatalogChanged);
        }
        Ok(original)
    }

    pub(super) fn rename_disk_snapshot(
        &self,
        writable: bool,
    ) -> Result<
        (std::fs::File, Vec<u8>, std::fs::Metadata),
        datazen_ui_api::native_dashboard_board_rename::Error,
    > {
        use datazen_ui_api::native_dashboard_board_rename::Error;
        use std::io::Read;

        let named = std::fs::symlink_metadata(&self.path).map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                Error::CatalogChanged
            } else {
                Error::PersistFailed
            }
        })?;
        if !named.is_file() {
            return Err(Error::InvalidCatalog);
        }
        #[cfg(unix)]
        let mut file = {
            use rustix::fs::{open, Mode, OFlags};
            let access = if writable {
                OFlags::RDWR
            } else {
                OFlags::RDONLY
            };
            let fd = open(
                &self.path,
                access | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
                Mode::empty(),
            )
            .map_err(|error| match error {
                rustix::io::Errno::NOENT => Error::CatalogChanged,
                rustix::io::Errno::LOOP => Error::InvalidCatalog,
                _ => Error::PersistFailed,
            })?;
            std::fs::File::from(fd)
        };
        #[cfg(not(unix))]
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(writable)
            .open(&self.path)
            .map_err(|_| Error::PersistFailed)?;
        let opened = file.metadata().map_err(|_| Error::PersistFailed)?;
        if !opened.is_file() {
            return Err(Error::InvalidCatalog);
        }
        if writable && opened.permissions().readonly() {
            return Err(Error::PersistFailed);
        }
        let mut raw = Vec::new();
        file.read_to_end(&mut raw)
            .map_err(|_| Error::PersistFailed)?;
        let current = std::fs::symlink_metadata(&self.path).map_err(|_| Error::CatalogChanged)?;
        if !current.is_file() {
            return Err(Error::InvalidCatalog);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if opened.nlink() != 1 || current.nlink() != 1 {
                return Err(Error::InvalidCatalog);
            }
            if (named.dev(), named.ino()) != (opened.dev(), opened.ino())
                || (current.dev(), current.ino()) != (opened.dev(), opened.ino())
            {
                return Err(Error::CatalogChanged);
            }
        }
        Ok((file, raw, opened))
    }

    pub(super) fn publish_renamed_document(
        &self,
        original: &std::fs::File,
        raw: &[u8],
        metadata: &std::fs::Metadata,
        document: &impl serde::Serialize,
    ) -> Result<(), datazen_ui_api::native_dashboard_board_rename::Error> {
        self.publish_checked_document(original, raw, metadata, document, || true)
    }

    pub(super) fn publish_checked_document(
        &self,
        original: &std::fs::File,
        raw: &[u8],
        metadata: &std::fs::Metadata,
        document: &impl serde::Serialize,
        eligible: impl FnOnce() -> bool,
    ) -> Result<(), datazen_ui_api::native_dashboard_board_rename::Error> {
        use datazen_ui_api::native_dashboard_board_rename::Error;
        let writer = writer_gate::Gate::acquire(&self.path).map_err(|_| Error::PersistFailed)?;
        self.publish_checked_document_under_gate(
            original, raw, metadata, document, eligible, &writer,
        )
    }

    pub(super) fn publish_checked_document_under_gate(
        &self,
        original: &std::fs::File,
        raw: &[u8],
        metadata: &std::fs::Metadata,
        document: &impl serde::Serialize,
        eligible: impl FnOnce() -> bool,
        writer: &writer_gate::Gate,
    ) -> Result<(), datazen_ui_api::native_dashboard_board_rename::Error> {
        use datazen_ui_api::native_dashboard_board_rename::Error;

        let parent = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut stage = tempfile::Builder::new()
            .prefix(".dashboard-rename-")
            .tempfile_in(parent)
            .map_err(|_| Error::PersistFailed)?;
        serde_json::to_writer_pretty(stage.as_file_mut(), document)
            .map_err(|_| Error::PersistFailed)?;
        stage
            .as_file()
            .set_permissions(metadata.permissions())
            .map_err(|_| Error::PersistFailed)?;
        stage
            .as_file_mut()
            .sync_all()
            .map_err(|_| Error::PersistFailed)?;

        // The exact original bytes (not the comparison projection) are the
        // revision; retain the original fd through the final rename and reject
        // a different inode even when it has identical bytes. Like the other
        // publisher, this is not compare-and-swap across processes.
        let (_latest_file, latest_raw, latest_metadata) = self.rename_disk_snapshot(true)?;
        let held = original.metadata().map_err(|_| Error::PersistFailed)?;
        if latest_raw != raw
            || latest_metadata.permissions() != metadata.permissions()
            || held.permissions() != metadata.permissions()
        {
            return Err(Error::CatalogChanged);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if (held.dev(), held.ino()) != (latest_metadata.dev(), latest_metadata.ino())
                || held.nlink() != 1
            {
                return Err(Error::CatalogChanged);
            }
        }
        if !eligible() {
            return Err(Error::CatalogChanged);
        }
        writer
            .verify(&self.path)
            .map_err(|_| Error::PersistFailed)?;
        stage
            .persist(&self.path)
            .map(|_| ())
            .map_err(|_| Error::PersistFailed)
    }

    pub(super) fn publish_first_board(&self, document: &DashboardDocument) -> io::Result<()> {
        let writer = writer_gate::Gate::acquire(&self.path)?;
        let (mut stage, replace) = self.stage_first_board(document)?;
        stage.as_file_mut().sync_all()?;
        writer.verify(&self.path)?;
        let result = if replace {
            stage.persist(&self.path)
        } else {
            stage.persist_noclobber(&self.path)
        };
        result.map(|_| ()).map_err(|error| error.error)
    }

    pub(super) fn stage_first_board(
        &self,
        document: &DashboardDocument,
    ) -> io::Result<(tempfile::NamedTempFile, bool)> {
        // Re-read before replacing a previously empty file. A new/modified
        // store, unknown keys/rows, links and malformed data are not consent
        // to discard an existing document. This check is process-local, not
        // a cross-process merge guarantee.
        let permissions = match std::fs::symlink_metadata(&self.path) {
            Ok(meta) if meta.is_file() => {
                let bytes = std::fs::read_to_string(&self.path)?;
                if !known_dashboard_document(&bytes, true) {
                    return Err(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        "dashboard store is no longer empty",
                    ));
                }
                Some(
                    std::fs::OpenOptions::new()
                        .write(true)
                        .open(&self.path)?
                        .metadata()?
                        .permissions(),
                )
            }
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "dashboard store is not a regular file",
                ));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let parent = self
            .path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut stage = tempfile::Builder::new()
            .prefix(".dashboard-first-")
            .tempfile_in(parent)?;
        stage.write_all(&serde_json::to_vec_pretty(document).map_err(io::Error::other)?)?;
        let replace = permissions.is_some();
        if let Some(permissions) = permissions {
            stage.as_file().set_permissions(permissions)?;
        }
        Ok((stage, replace))
    }

    pub(super) fn persist(
        &self,
        before: &DashboardDocument,
        after: &DashboardDocument,
    ) -> Result<(), DashboardRepositoryError> {
        self.publish_workflow_binding(before, after).map_err(|_| {
            DashboardRepositoryError::Db(
                "dashboard document changed or could not be written".into(),
            )
        })
    }
}

pub(super) fn known_dashboard_document(text: &str, require_empty: bool) -> bool {
    if text.trim().is_empty() {
        return true;
    }
    let Ok(crate::strict_json::UniqueJson(serde_json::Value::Object(document))) =
        serde_json::from_str(text)
    else {
        return false;
    };
    document.iter().all(|(key, value)| {
        matches!(
            key.as_str(),
            "dashboards"
                | "widgets"
                | "workflow_captures"
                | "query_captures"
                | "pending_query_reports"
        ) && value
            .as_array()
            .is_some_and(|rows| !require_empty || rows.is_empty())
    })
}
