use super::*;
use crate::store::{saved_delete::SavedDeleteOutcome, test_support::sqlite_config};
use serde_json::json;
use std::{fs, path::PathBuf};

fn repository(leaf: Value) -> (tempfile::TempDir, PathBuf, FileConnectionRepository, Value) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("connections.json");
    let mut row = serde_json::to_value(sqlite_config("target", None)).unwrap();
    // Test only opaque placeholders; a secret migration or key read would panic.
    row["password"] = json!("opaque synthetic sealed token");
    row["passwordFormat"] = json!("aes-256-gcm-v1");
    row["options"] = json!({"peerOption":{"leave":[1,2]}, "objectFilter":leaf});
    row["futureProfileField"] = json!({"survive": ["exactly"]});
    let document = json!({
        "connections": [row, serde_json::to_value(sqlite_config("peer", None)).unwrap()],
        "groups": ["untouched"],
        "futureEnvelope": {"nested": [true, null]},
    });
    fs::write(&path, serde_json::to_vec(&document).unwrap()).unwrap();
    let mut repo = FileConnectionRepository::open(&path).unwrap();
    repo.load_key = |_, _| panic!("object filter must never load or migrate a secret");
    (dir, path, repo, document)
}

#[test]
fn guarded_filter_preserves_raw_and_returns_exact_connected_delete_revision() {
    let (_dir, path, repo, mut expected) = repository(json!({
        "hideSystemSchemas": false, "tableNameInclude": "before_*",
        "futureNested": {"operator": "opaque", "parameters": [1, 2]},
    }));
    let scope = crate::host_connection_scope();
    let draft = ObjectFilterPrefs {
        hide_system_schemas: Some(true),
        table_name_include: Some("  app_*  ".into()),
        table_name_exclude: Some("  ".into()),
    };
    let before = repo
        .prepare_saved_delete(&scope, "target")
        .unwrap()
        .unwrap();
    assert_eq!(
        before
            .saved_object_filter_prefs()
            .unwrap()
            .table_name_include
            .as_deref(),
        Some("before_*")
    );
    let SavedObjectFilterOutcome::Saved(after) = repo
        .commit_saved_object_filter(&scope, &before, &draft)
        .unwrap()
    else {
        panic!("expected an exact committed filter revision");
    };
    assert!(!repo.saved_delete_ticket_current(&scope, &before).unwrap());
    assert!(repo.saved_delete_ticket_current(&scope, &after).unwrap());
    assert!(!before.same_revision(&after).unwrap());
    assert_eq!(
        after
            .saved_object_filter_prefs()
            .unwrap()
            .table_name_include
            .as_deref(),
        Some("app_*")
    );
    expected["connections"][0]["options"]["objectFilter"] = json!({
        "hideSystemSchemas": true, "tableNameInclude": "app_*",
        "futureNested": {"operator": "opaque", "parameters": [1, 2]},
    });
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        expected
    );
    assert_eq!(
        repo.commit_saved_delete(&scope, before).unwrap(),
        SavedDeleteOutcome::Stale
    );
    assert_eq!(
        repo.commit_saved_delete(&scope, after).unwrap(),
        SavedDeleteOutcome::Removed
    );
    expected["connections"].as_array_mut().unwrap().remove(0);
    assert_eq!(
        serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap(),
        expected
    );
}

#[test]
fn unchanged_filter_keeps_original_revision_and_raw_bytes() {
    let (_dir, path, repo, _) = repository(json!({
        "hideSystemSchemas": false, "tableNameInclude": "  app_*  ", "futureNested": {"key": 1},
    }));
    let scope = crate::host_connection_scope();
    let ticket = repo
        .prepare_saved_delete(&scope, "target")
        .unwrap()
        .unwrap();
    let bytes = fs::read(&path).unwrap();
    assert!(matches!(
        repo.commit_saved_object_filter(
            &scope,
            &ticket,
            &ObjectFilterPrefs {
                hide_system_schemas: Some(false),
                table_name_include: Some("app_*".into()),
                table_name_exclude: None,
            }
        )
        .unwrap(),
        SavedObjectFilterOutcome::Unchanged
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(repo.saved_delete_ticket_current(&scope, &ticket).unwrap());
}

#[test]
fn malformed_filter_and_replaced_record_never_write() {
    let (dir, path, repo, _) = repository(json!(["unknown", "filter", "shape"]));
    let scope = crate::host_connection_scope();
    let ticket = repo
        .prepare_saved_delete(&scope, "target")
        .unwrap()
        .unwrap();
    assert!(ticket.saved_object_filter_prefs().is_none());
    let draft = ObjectFilterPrefs {
        table_name_exclude: Some("*tmp".into()),
        ..Default::default()
    };
    let bytes = fs::read(&path).unwrap();
    assert!(matches!(
        repo.commit_saved_object_filter(&scope, &ticket, &draft)
            .unwrap(),
        SavedObjectFilterOutcome::UnsupportedShape
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);

    // Replacement with identical bytes still invalidates the retained
    // revision (old descriptor cannot be reused while ticket is owned).
    let replacement = dir.path().join("replacement.json");
    fs::write(&replacement, &bytes).unwrap();
    fs::rename(&replacement, &path).unwrap();
    assert!(matches!(
        repo.commit_saved_object_filter(&scope, &ticket, &draft)
            .unwrap(),
        SavedObjectFilterOutcome::Stale
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn same_inode_changed_record_refuses_the_cas() {
    let (_dir, path, repo, mut document) = repository(json!({}));
    let scope = crate::host_connection_scope();
    let ticket = repo
        .prepare_saved_delete(&scope, "target")
        .unwrap()
        .unwrap();
    document["connections"][0]["futureProfileField"] = json!({"other": true});
    let bytes = serde_json::to_vec(&document).unwrap();
    fs::write(&path, &bytes).unwrap();
    let draft = ObjectFilterPrefs {
        table_name_include: Some("app_*".into()),
        ..Default::default()
    };
    assert!(matches!(
        repo.commit_saved_object_filter(&scope, &ticket, &draft)
            .unwrap(),
        SavedObjectFilterOutcome::Stale
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);
}
