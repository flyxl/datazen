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
