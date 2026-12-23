use super::*;
use crate::host_connection_scope;
use crate::store::test_support::sqlite_config;
use serde_json::{json, Value};
use std::fs;

#[test]
fn targeted_rename_preserves_ciphertext_unknown_fields_and_unrelated_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let mut row = serde_json::to_value(sqlite_config("a", None)).unwrap();
    row["group"] = json!("old");
    row["password"] = json!("opaque synthetic test bytes");
    row["passwordFormat"] = json!("future-tag");
    row["future"] = json!({"nested":[1,2]});
    let mut decoy = serde_json::to_value(sqlite_config("b", None)).unwrap();
    decoy["group"] = json!("target");
    let mut file = json!({"groups":["target","empty"],"connections":[row,decoy],"future":true});
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    let repo = FileConnectionRepository::open(&path).unwrap();
    let scope = host_connection_scope();
    let before = repo.folder_snapshot(&scope).unwrap();
    assert_eq!(before.names(), ["target", "empty", "old"]);
    assert_eq!(before.memberships().len(), 2);
    file["connections"][1]["name"] = json!("changed after dialog opened");
    fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
    assert_eq!(
        repo.edit_folder(
            &scope,
            &before,
            FolderEdit::Rename {
                from: "old",
                to: " target "
            }
        )
        .unwrap(),
        FolderEditOutcome::Applied
    );
    file["connections"][0]["group"] = json!("target");
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        file
    );
    let bytes = fs::read(&path).unwrap();
    assert_eq!(
        repo.edit_folder(&scope, &before, FolderEdit::Create { name: "X" })
            .unwrap(),
        FolderEditOutcome::Stale
    );
    assert_eq!(bytes, fs::read(&path).unwrap());
}

#[test]
fn stale_snapshot_cannot_replace_another_writers_folder() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let a = FileConnectionRepository::open(&path).unwrap();
    let b = FileConnectionRepository::open(&path).unwrap();
    let scope = host_connection_scope();
    let s = a.folder_snapshot(&scope).unwrap();
    assert!(!path.exists()); // cancelled before submit
    assert_eq!(
        a.edit_folder(&scope, &s, FolderEdit::Create { name: " work " })
            .unwrap(),
        FolderEditOutcome::Applied
    );
    let bytes = fs::read(&path).unwrap();
    assert_eq!(
        b.edit_folder(&scope, &s, FolderEdit::Create { name: "other" })
            .unwrap(),
        FolderEditOutcome::Stale
    );
    let s = b.folder_snapshot(&scope).unwrap();
    for (op, expected) in [
        (
            FolderEdit::Create { name: "work" },
            FolderEditOutcome::Unchanged,
        ),
        (
            FolderEdit::Rename {
                from: "absent",
                to: "another",
            },
            FolderEditOutcome::MissingSource,
        ),
        (
            FolderEdit::Rename {
                from: "work",
                to: "  ",
            },
            FolderEditOutcome::InvalidName,
        ),
    ] {
        assert_eq!(b.edit_folder(&scope, &s, op).unwrap(), expected);
    }
    assert_eq!(bytes, fs::read(path).unwrap());
}

#[test]
fn navigator_move_and_order_share_one_write_and_preserve_raw_config() {
    use datazen_ui_api::native_connection_folders::{NativeFolderOutcome, NativeNavigatorEdit};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let mut source = serde_json::to_value(sqlite_config("a", None)).unwrap();
    source["group"] = json!("personal");
    source["password"] = json!("opaque synthetic test bytes");
    source["passwordFormat"] = json!("future-tag");
    source["options"] = json!({"future": {"nested": [1,2]}});
    let mut anchor = serde_json::to_value(sqlite_config("b", None)).unwrap();
    anchor["group"] = json!("work");
    let mut before = json!({
        "connections": [source, anchor],
        "future": "shape survives",
    });
    fs::write(&path, serde_json::to_vec(&before).unwrap()).unwrap();

    let repo = FileConnectionRepository::open(&path).unwrap();
    let scope = host_connection_scope();
    let snapshot = repo.folder_snapshot(&scope).unwrap().view();
    let edit = NativeNavigatorEdit::Move {
        id: "a".into(),
        group: Some("work".into()),
        ordered_ids: Some(vec!["b".into(), "a".into()]),
    };
    // A concurrent edit to a different property should survive the move.
    before["connections"][1]["name"] = json!("new target name");
    fs::write(&path, serde_json::to_vec(&before).unwrap()).unwrap();
    assert_eq!(
        repo.edit_navigator(&scope, &snapshot, &edit).unwrap(),
        NativeFolderOutcome::Applied
    );
    let mut source = before["connections"][0].clone();
    source["group"] = json!("work");
    before["connections"] = json!([before["connections"][1], source]);
    before["groups"] = json!(["personal", "work"]);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        before
    );
    assert_eq!(
        repo.edit_navigator(&scope, &snapshot, &edit).unwrap(),
        NativeFolderOutcome::Stale
    );
}

#[test]
fn navigator_pin_is_idempotent_and_drops_cannot_reorder_unrelated_items() {
    use datazen_ui_api::native_connection_folders::{NativeFolderOutcome, NativeNavigatorEdit};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("profiles.json");
    let connections: Vec<_> = ["a", "b", "c"]
        .iter()
        .map(|id| sqlite_config(id, None))
        .collect();
    fs::write(
        &path,
        serde_json::to_vec(&json!({"connections": connections})).unwrap(),
    )
    .unwrap();

    let repo = FileConnectionRepository::open(&path).unwrap();
    let scope = host_connection_scope();
    let snapshot = repo.folder_snapshot(&scope).unwrap().view();
    let pin = NativeNavigatorEdit::Pin {
        id: "b".into(),
        pinned: true,
    };
    assert_eq!(
        repo.edit_navigator(&scope, &snapshot, &pin).unwrap(),
        NativeFolderOutcome::Applied
    );
    let current = repo.folder_snapshot(&scope).unwrap().view();
    let entries = current.navigator.as_ref().unwrap();
    assert_eq!(
        entries
            .iter()
            .map(|entry| (entry.id.as_str(), entry.pinned))
            .collect::<Vec<_>>(),
        [("a", false), ("b", true), ("c", false)]
    );
    assert_eq!(
        repo.edit_navigator(&scope, &current, &pin).unwrap(),
        NativeFolderOutcome::Unchanged
    );
    assert_eq!(
        repo.edit_navigator(
            &scope,
            &current,
            &NativeNavigatorEdit::Move {
                id: "a".into(),
                group: None,
                ordered_ids: Some(vec!["a".into(), "c".into(), "b".into()]),
            }
        )
        .unwrap(),
        NativeFolderOutcome::Stale
    );
    assert_eq!(repo.folder_snapshot(&scope).unwrap().view(), current);
}
