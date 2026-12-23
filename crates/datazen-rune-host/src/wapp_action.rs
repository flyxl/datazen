//! Confirmed Workspace App lifecycle work, isolated from the Rune frame loop.

use crate::wapp_review::PreparedWapp;
use datazen_ui_api::{
    NativeWappAction, NativeWappActionDelivery, NativeWappActionError as ActionError,
    NativeWappActionOutcome as Outcome,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, TryRecvError},
};

#[derive(Default)]
pub(crate) struct WappActionWorker(Option<(u64, Receiver<Result<Outcome, ActionError>>)>);

impl WappActionWorker {
    pub(crate) fn begin(
        &mut self,
        generation: u64,
        data_dir: PathBuf,
        action: NativeWappAction,
        prepared: Option<PreparedWapp>,
    ) -> bool {
        if self.0.is_some()
            || matches!(&action, NativeWappAction::Install { .. }) != prepared.is_some()
        {
            return false;
        }
        let (sender, receiver) = mpsc::sync_channel(1);
        if std::thread::Builder::new()
            .name("workspace-app-lifecycle".into())
            .spawn(move || {
                let _ = sender.send(apply(&data_dir, action, prepared));
            })
            .is_err()
        {
            return false;
        }
        self.0 = Some((generation, receiver));
        true
    }

    pub(crate) fn poll(&mut self) -> Option<NativeWappActionDelivery> {
        let (generation, receiver) = self.0.as_ref()?;
        let result = match receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err(ActionError::Failed),
        };
        let generation = *generation;
        self.0 = None;
        Some(NativeWappActionDelivery { generation, result })
    }
}

fn apply(
    data_dir: &Path,
    action: NativeWappAction,
    prepared: Option<PreparedWapp>,
) -> Result<Outcome, ActionError> {
    use datazen::workspace_apps::{install::install_from_dir, manager::WappManager};

    if !crate::wapp_listing::registry_is_safe(data_dir) {
        return Err(ActionError::Failed);
    }
    let wapps_dir = data_dir.join("wapps");
    let manager = WappManager::new(wapps_dir.clone());
    manager.load_from_disk();
    match action {
        NativeWappAction::Install { .. } => {
            let package = prepared.ok_or(ActionError::Failed)?;
            let manifest = install_from_dir(package.package_dir(), &wapps_dir)
                .map_err(|_| ActionError::Failed)?;
            manager
                .register(manifest, true)
                .map_err(|_| ActionError::Failed)?;
            Ok(Outcome::Installed)
        }
        NativeWappAction::SetEnabled { id, enabled } => {
            manager
                .set_enabled(&id, enabled)
                .map_err(|_| ActionError::Failed)?;
            Ok(Outcome::Enabled { id, enabled })
        }
        NativeWappAction::Remove { id } => {
            manager.remove(&id).map_err(|_| ActionError::Failed)?;
            Ok(Outcome::Removed { id })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen::workspace_apps::manager::WappManager;
    use serde_json::json;
    use std::fs;

    fn source(root: &Path, id: &str) -> PathBuf {
        let package = root.join(id);
        fs::create_dir_all(&package).unwrap();
        fs::write(
            package.join("manifest.json"),
            serde_json::to_vec(&json!({
                "id": id,
                "name": "Lifecycle fixture",
                "version": "1.0.0",
                "apiVersion": 2,
                "permissions": [],
                "contributes": { "pages": [], "themes": [] }
            }))
            .unwrap(),
        )
        .unwrap();
        package
    }

    #[test]
    fn install_enable_disable_remove_use_the_validated_kernel_manager() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let package = source(&root, "test.lifecycle");
        let staged = tempfile::tempdir().unwrap();
        let staged_wapps = staged.path().join("wapps");
        let manifest =
            datazen::workspace_apps::install::install_from_dir(&package, &staged_wapps).unwrap();
        let prepared = PreparedWapp {
            package_dir: staged_wapps.join(manifest.id),
            _scratch: staged,
        };

        assert_eq!(
            apply(
                &root,
                NativeWappAction::Install {
                    pick_token: "fixture".into()
                },
                Some(prepared)
            ),
            Ok(Outcome::Installed)
        );
        let manager = WappManager::new(root.join("wapps"));
        assert_eq!(manager.load_from_disk(), 1);
        assert!(manager.is_enabled("test.lifecycle"));

        assert_eq!(
            apply(
                &root,
                NativeWappAction::SetEnabled {
                    id: "test.lifecycle".into(),
                    enabled: false
                },
                None
            ),
            Ok(Outcome::Enabled {
                id: "test.lifecycle".into(),
                enabled: false
            })
        );
        manager.load_from_disk();
        assert!(!manager.is_enabled("test.lifecycle"));
        assert_eq!(
            apply(
                &root,
                NativeWappAction::SetEnabled {
                    id: "test.lifecycle".into(),
                    enabled: true
                },
                None
            ),
            Ok(Outcome::Enabled {
                id: "test.lifecycle".into(),
                enabled: true
            })
        );
        manager.load_from_disk();
        assert!(manager.is_enabled("test.lifecycle"));
        assert_eq!(
            apply(
                &root,
                NativeWappAction::Remove {
                    id: "test.lifecycle".into()
                },
                None
            ),
            Ok(Outcome::Removed {
                id: "test.lifecycle".into()
            })
        );
        assert_eq!(manager.load_from_disk(), 0);
    }

    #[test]
    fn invalid_install_and_missing_target_leave_registry_unchanged() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let missing = NativeWappAction::Remove {
            id: "test.missing".into(),
        };
        assert_eq!(apply(&root, missing, None), Err(ActionError::Failed));
        assert!(!root.join("wapps/test.missing").exists());
    }
}
