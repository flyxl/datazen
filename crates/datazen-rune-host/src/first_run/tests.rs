use super::*;
#[test]
fn cancelled_first_launch_changes_nothing_then_completion_is_durable() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap().join("new/profile");
    drop(Fresh::inspect(&root).unwrap());
    assert!(!root.exists());
    Fresh::inspect(&root).unwrap().finish(1).unwrap();
    let saved: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(
        saved,
        serde_json::json!({"onboarding":{"completed":true,"version":1}})
    );
    assert!(Fresh::inspect(&root).is_none());
}

#[test]
fn sample_can_prepare_missing_ancestors_without_taking_over_an_empty_profile() {
    let fixture = tempfile::tempdir().unwrap();
    let parent = fixture.path().canonicalize().unwrap().join("missing");
    let root = parent.join("profile");
    let mut fresh = Fresh::inspect(&root).unwrap();
    assert!(fresh.can_publish_connection());
    assert!(!parent.exists());
    let (_, destination) = fresh.prepare_connection_parent().unwrap();
    assert_eq!(destination, root);
    assert!(parent.is_dir());
    assert!(!root.exists());
    fs::create_dir(&root).unwrap();
    assert!(!fresh.can_publish_connection());
    assert!(fresh.prepare_connection_parent().is_err());
    assert!(!Fresh::inspect(&root).unwrap().can_publish_connection());
}

#[test]
fn existing_unknown_broken_and_replaced_profiles_are_not_adopted() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path().canonicalize().unwrap().join("profile");
    fs::create_dir(&root).unwrap();
    let mut pending = Fresh::inspect(&root).unwrap();
    fs::rename(&root, fixture.path().canonicalize().unwrap().join("old")).unwrap();
    fs::create_dir(&root).unwrap();
    assert!(pending.finish(1).is_err());
    for name in ["connections.json", "settings.json", "unrecognized"] {
        let file = root.join(name);
        fs::write(&file, b"broken").unwrap();
        assert!(Fresh::inspect(&root).is_none());
        fs::remove_file(file).unwrap();
    }
    let mut pending = Fresh::inspect(&root).unwrap();
    let settings = root.join("settings.json");
    std::os::unix::fs::symlink("missing", &settings).unwrap();
    assert!(Fresh::inspect(&root).is_none());
    assert!(pending.finish(1).is_err());
    assert!(settings.is_symlink());
}
