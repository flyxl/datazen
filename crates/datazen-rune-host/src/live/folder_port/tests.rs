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
    let before = std::fs::read(&path).unwrap();
    assert_eq!(
        port.begin(NativeFolderIntent::Rename {
            from: String::new()
        }),
        Err(NativeFolderError::MissingSource)
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
