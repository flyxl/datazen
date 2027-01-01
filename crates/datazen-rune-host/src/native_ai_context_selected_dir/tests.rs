use super::*;
#[test]
fn exact_selection_refuses_replacement_and_noncanonical_input() {
    let fixture = tempfile::tempdir().unwrap();
    let path = fixture.path().canonicalize().unwrap().join("target");
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&path)
        .unwrap();
    let live = SelectedDirectory::capture(path.clone()).unwrap();
    assert!(live.revalidate().is_some());
    assert!(SelectedDirectory::capture(path.join("..")).is_none());
    assert!(SelectedDirectory::capture("relative".into()).is_none());
    std::fs::rename(&path, path.with_extension("old")).unwrap();
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&path)
        .unwrap();
    assert!(live.revalidate().is_none());
}
