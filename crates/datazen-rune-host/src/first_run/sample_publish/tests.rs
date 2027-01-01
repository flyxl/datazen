use super::*;
use std::fs;
#[test]
fn callback_failure_and_destination_race_do_not_publish() {
    let dir = tempfile::tempdir().unwrap();
    let canonical = dir.path().canonicalize().unwrap();
    let parent = File::open(&canonical).unwrap();
    let root = canonical.join("profile");
    assert!(publish(
        &parent,
        &root,
        1,
        true,
        |_, _| Err(io::Error::other("fixture refuses save")),
        || Ok(())
    )
    .is_err());
    assert!(fs::read_dir(dir.path()).unwrap().next().is_none());
    assert!(publish(
        &parent,
        &root,
        1,
        true,
        |stage, _| {
            fs::write(stage, b"fixture")?;
            fs::create_dir(&root)?;
            fs::write(root.join("sentinel"), b"original")
        },
        || Ok(())
    )
    .is_err());
    assert_eq!(fs::read(root.join("sentinel")).unwrap(), b"original");
    assert!(!root.join("settings.json").exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn explicit_publication_exposes_only_a_complete_generation() {
    let dir = tempfile::tempdir().unwrap();
    let canonical = dir.path().canonicalize().unwrap();
    let parent = File::open(&canonical).unwrap();
    let root = canonical.join("profile");
    assert_eq!(
        publish(
            &parent,
            &root,
            1,
            true,
            |stage, final_db| {
                assert!(!root.exists());
                assert_eq!(final_db, root.join("sample/playground.db"));
                fs::write(stage, b"fixture")
            },
            || Ok(())
        )
        .unwrap(),
        Publication::Committed
    );
    assert!(root.join("sample/playground.db").is_file());
    assert_eq!(fs::read(root.join("connections.json")).unwrap(), b"fixture");
    let settings: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("settings.json")).unwrap()).unwrap();
    assert_eq!(
        settings["onboarding"],
        serde_json::json!({"completed":true,"version":1})
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
