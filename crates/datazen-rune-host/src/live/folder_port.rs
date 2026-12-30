use crate::store::folders::{FolderEdit, FolderEditOutcome, FolderSnapshot};
use crate::{host_connection_scope, FileConnectionRepository};
use datazen_ui_api::native_connection_folders::*;
use std::sync::{Arc, Mutex};

pub(super) struct FileFolderPort {
    repository: Arc<FileConnectionRepository>,
    active: Mutex<Option<(String, FolderSnapshot, NativeFolderIntent)>>,
}

impl FileFolderPort {
    pub(super) fn new(repository: Arc<FileConnectionRepository>) -> Self {
        Self {
            repository,
            active: Mutex::new(None),
        }
    }

    fn read(&self) -> Result<FolderSnapshot, NativeFolderError> {
        self.repository
            .folder_snapshot(&host_connection_scope())
            .map_err(|_| NativeFolderError::Unavailable)
    }

    fn complete(
        &self,
        token: &str,
        new_name: Option<&str>,
    ) -> Result<NativeFolderOutcome, NativeFolderError> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| NativeFolderError::Unavailable)?;
        if !active.as_ref().is_some_and(|(id, _, intent)| {
            id == token && matches!(intent, NativeFolderIntent::Delete { .. }) == new_name.is_none()
        }) {
            return Ok(NativeFolderOutcome::Stale);
        }
        let Some((_, expected, intent)) = active.take() else {
            return Ok(NativeFolderOutcome::Stale);
        };
        let edit = match (&intent, new_name) {
            (NativeFolderIntent::Create, Some(name)) => FolderEdit::Create { name },
            (NativeFolderIntent::Rename { from }, Some(to)) => FolderEdit::Rename { from, to },
            (NativeFolderIntent::Delete { name }, None) => FolderEdit::Delete { name },
            _ => return Ok(NativeFolderOutcome::Stale),
        };
        let result = self
            .repository
            .edit_folder(&host_connection_scope(), &expected, edit)
            .map_err(|_| NativeFolderError::Unavailable)?;
        Ok(match result {
            FolderEditOutcome::Applied => NativeFolderOutcome::Applied,
            FolderEditOutcome::Unchanged => NativeFolderOutcome::Unchanged,
            FolderEditOutcome::InvalidName => NativeFolderOutcome::InvalidName,
            FolderEditOutcome::MissingSource => NativeFolderOutcome::MissingSource,
            FolderEditOutcome::Stale => NativeFolderOutcome::Stale,
        })
    }
}

impl NativeConnectionFolders for FileFolderPort {
    fn snapshot(&self) -> Result<NativeFolderView, NativeFolderError> {
        Ok(self.read()?.view())
    }

    fn edit_navigator(
        &self,
        expected: &NativeFolderView,
        edit: &NativeNavigatorEdit,
    ) -> Result<NativeFolderOutcome, NativeFolderError> {
        self.repository
            .edit_navigator(&host_connection_scope(), expected, edit)
            .map_err(|_| NativeFolderError::Unavailable)
    }

    fn begin(&self, intent: NativeFolderIntent) -> Result<NativeFolderDraft, NativeFolderError> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| NativeFolderError::Unavailable)?;
        *active = None;
        let snapshot = self.read()?;
        let view = snapshot.view();
        match &intent {
            NativeFolderIntent::Rename { from } if !view.names.contains(from) => {
                return Err(NativeFolderError::MissingSource);
            }
            NativeFolderIntent::Delete { name } if !view.deletable_names.contains(name) => {
                return Err(NativeFolderError::MissingSource);
            }
            _ => {}
        }
        let token = uuid::Uuid::new_v4().to_string();
        let draft = NativeFolderDraft {
            token: token.clone(),
            view,
        };
        *active = Some((token, snapshot, intent));
        Ok(draft)
    }

    fn cancel(&self, token: &str) {
        if let Ok(mut active) = self.active.lock() {
            if active.as_ref().is_some_and(|(id, _, _)| id == token) {
                *active = None;
            }
        }
    }

    fn confirm_delete(&self, token: &str) -> Result<NativeFolderOutcome, NativeFolderError> {
        self.complete(token, None)
    }

    fn submit(
        &self,
        token: &str,
        new_name: &str,
    ) -> Result<NativeFolderOutcome, NativeFolderError> {
        self.complete(token, Some(new_name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::ports::ConnectionPort;
    #[test]
    fn production_constructor_exposes_only_one_shot_scoped_folder_drafts() {
        use datazen_ui_api::DesktopAdapter;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("connections.json");
        let repo = Arc::new(FileConnectionRepository::open(&path).unwrap());
        let host = crate::LiveAdapter::with_file_repository(repo.clone(), dir.path());
        let port = host.native_connection_folders().unwrap();
        let old = port.begin(NativeFolderIntent::Create).unwrap();
        let new = port.begin(NativeFolderIntent::Create).unwrap();
        port.cancel(&old.token);
        assert_eq!(
            port.submit(&old.token, "owned").unwrap(),
            NativeFolderOutcome::Stale
        );
        port.cancel(&new.token);
        assert_eq!(
            port.submit(&new.token, "owned").unwrap(),
            NativeFolderOutcome::Stale
        );
        assert!(!path.exists());
        let pending = port.begin(NativeFolderIntent::Create).unwrap();
        let other = FileFolderPort::new(repo);
        let concurrent = other.begin(NativeFolderIntent::Create).unwrap();
        assert_eq!(
            other.submit(&concurrent.token, "owned").unwrap(),
            NativeFolderOutcome::Applied
        );
        assert_eq!(
            port.submit(&pending.token, "owned").unwrap(),
            NativeFolderOutcome::Stale
        );
        assert_eq!(port.snapshot().unwrap().names, ["owned"]);
        let rename = port
            .begin(NativeFolderIntent::Rename {
                from: "owned".into(),
            })
            .unwrap();
        assert_eq!(
            port.submit(&rename.token, "next").unwrap(),
            NativeFolderOutcome::Applied
        );
        assert_eq!(
            port.submit(&rename.token, "next").unwrap(),
            NativeFolderOutcome::Stale
        );
        assert_eq!(port.snapshot().unwrap().names, ["next"]);
    }
}

#[cfg(test)]
#[path = "folder_port/delete_tests.rs"]
mod delete_tests;
