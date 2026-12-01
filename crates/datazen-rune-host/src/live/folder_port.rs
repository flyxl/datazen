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
        Self { repository, active: Mutex::new(None) }
    }

    fn read(&self) -> Result<FolderSnapshot, NativeFolderError> {
        self.repository.folder_snapshot(&host_connection_scope()).map_err(|_| NativeFolderError::Unavailable)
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
        self.repository.edit_navigator(&host_connection_scope(), expected, edit)
            .map_err(|_| NativeFolderError::Unavailable)
    }

    fn begin(&self, intent: NativeFolderIntent) -> Result<NativeFolderDraft, NativeFolderError> {
        let mut active = self.active.lock().map_err(|_| NativeFolderError::Unavailable)?;
        *active = None;
        let snapshot = self.read()?;
        if let NativeFolderIntent::Rename { from } = &intent {
            if !snapshot.names().contains(from) { return Err(NativeFolderError::MissingSource); }
        }
        let token = uuid::Uuid::new_v4().to_string();
        let draft = NativeFolderDraft { token: token.clone(), view: snapshot.view() };
        *active = Some((token, snapshot, intent));
        Ok(draft)
    }

    fn cancel(&self, token: &str) {
        if let Ok(mut active) = self.active.lock() {
            if active.as_ref().is_some_and(|(id, _, _)| id == token) { *active = None; }
        }
    }

    fn submit(&self, token: &str, new_name: &str) -> Result<NativeFolderOutcome, NativeFolderError> {
        let mut active = self.active.lock().map_err(|_| NativeFolderError::Unavailable)?;
        if !active.as_ref().is_some_and(|(id, _, _)| id == token) {
            return Ok(NativeFolderOutcome::Stale);
        }
        let Some((_, expected, intent)) = active.take() else { return Ok(NativeFolderOutcome::Stale) };
        let edit = match &intent {
            NativeFolderIntent::Create => FolderEdit::Create { name: new_name },
            NativeFolderIntent::Rename { from } => FolderEdit::Rename { from, to: new_name },
        };
        let result = self.repository.edit_folder(&host_connection_scope(), &expected, edit)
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

#[cfg(test)]
mod tests {
    use super::*;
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
        assert_eq!(port.submit(&old.token, "owned").unwrap(), NativeFolderOutcome::Stale);
        port.cancel(&new.token);
        assert_eq!(port.submit(&new.token, "owned").unwrap(), NativeFolderOutcome::Stale);
        assert!(!path.exists());
        let pending = port.begin(NativeFolderIntent::Create).unwrap();
        let other = FileFolderPort::new(repo);
        let concurrent = other.begin(NativeFolderIntent::Create).unwrap();
        assert_eq!(other.submit(&concurrent.token, "owned").unwrap(), NativeFolderOutcome::Applied);
        assert_eq!(port.submit(&pending.token, "owned").unwrap(), NativeFolderOutcome::Stale);
        assert_eq!(port.snapshot().unwrap().names, ["owned"]);
        let rename = port.begin(NativeFolderIntent::Rename { from: "owned".into() }).unwrap();
        assert_eq!(port.submit(&rename.token, "next").unwrap(), NativeFolderOutcome::Applied);
        assert_eq!(port.submit(&rename.token, "next").unwrap(), NativeFolderOutcome::Stale);
        assert_eq!(port.snapshot().unwrap().names, ["next"]);
    }
}
