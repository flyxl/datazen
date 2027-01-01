use super::*;

#[test]
fn stdio_edit_preserves_private_fields_and_rejects_changed_or_unsupported_rows() {
    let root = tempfile::tempdir().unwrap();
    let path = settings_path(root.path());
    let original = json!({"other":{"keep":true},"mcpClientServers":[
        {"id":"fixture","name":"First","command":"/nonexistent-fixture/node","transport":"stdio",
         "env":{"FIXTURE":"synthetic-only"},"args":["fixture"],"enabled":false,"future":{"keep":1}},
        {"id":"else","name":"Second","transport":"other"}]});
    fs::write(&path, serde_json::to_vec(&original).unwrap()).unwrap();
    assert!(review(root.path(), "else").is_err());
    let expected = review(root.path(), "fixture").unwrap();
    apply(
        root.path(),
        Edit::Rename {
            reviewed: expected.clone(),
            name: "Renamed".into(),
        },
    )
    .unwrap();
    let mut wanted = original;
    wanted["mcpClientServers"][0]["name"] = "Renamed".into();
    assert_eq!(document(&path).unwrap(), wanted);
    let before = fs::read(&path).unwrap();
    assert!(apply(
        root.path(),
        Edit::Rename {
            reviewed: expected,
            name: "Stale".into()
        }
    )
    .is_err());
    assert!(apply(
        root.path(),
        Edit::Create {
            id: "fixture".into(),
            name: "Conflict".into(),
            command: "/nonexistent-fixture/node".into()
        }
    )
    .is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    let ambiguous = br#"{"mcpClientServers":[],"mcpClientServers":[]}"#;
    fs::write(&path, ambiguous).unwrap();
    assert!(apply(
        root.path(),
        Edit::Create {
            id: "new".into(),
            name: "New".into(),
            command: "/nonexistent-fixture/node".into()
        }
    )
    .is_err());
    assert_eq!(fs::read(path).unwrap(), ambiguous);
}
