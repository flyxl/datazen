use super::*;
use crate::store::test_support::sqlite_config;
use serde_json::json;
use std::fs;

fn profile(
    dir: &std::path::Path,
    engine: &str,
) -> (std::path::PathBuf, Target, FileConnectionRepository) {
    let path = dir.join("connections.json");
    let mut row = serde_json::to_value(sqlite_config("owner", None)).unwrap();
    row["databaseType"] = json!(engine);
    row["password"] = json!("opaque synthetic sealed token");
    row["passwordFormat"] = json!("aes-256-gcm-v1");
    let mut peer = row.clone();
    peer["id"] = json!("same-name-peer");
    let target = Target {
        id: "owner".into(),
        name: row["name"].as_str().unwrap().into(),
        session: None,
    };
    fs::write(
        &path,
        serde_json::to_vec(&json!({"connections": [row, peer]})).unwrap(),
    )
    .unwrap();
    let repo = FileConnectionRepository::open(&path).unwrap();
    (path, target, repo)
}

#[test]
fn disconnected_review_is_exact_and_never_needs_to_reveal_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let (path, target, repo) = profile(dir.path(), "postgresql");
    let before: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let old = Owner::next(1).unwrap();
    let newer = Owner::next(1).unwrap();
    let other_window = Owner::next(2).unwrap();
    let mut controller = Controller::default();
    let mut run = |request| controller.run(&repo, &mut None, None, request);
    let load = |owner| Request::Load {
        owner,
        target: target.clone(),
    };
    let save = |owner| Request::Save {
        owner,
        target: target.clone(),
        prefs: BoundedPrefs::new(datazen_ui_api::ObjectFilterPrefs {
            table_name_include: Some("app_*".into()),
            ..Default::default()
        })
        .unwrap(),
    };
    assert!(matches!(run(load(old)), Outcome::Loaded(_)));
    assert!(matches!(run(load(other_window)), Outcome::Busy));
    assert!(matches!(run(load(newer)), Outcome::Loaded(_)));
    assert!(matches!(run(save(old)), Outcome::Stale));
    assert!(matches!(run(save(newer)), Outcome::Saved(_)));
    assert!(matches!(run(save(newer)), Outcome::Stale));
    let actual: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let mut expected = before;
    expected["connections"][0]["options"] =
        json!({"objectFilter": {"tableNameInclude":"app_*"}});
    assert_eq!(actual, expected);
}

#[test]
fn saved_attachment_changes_are_rejected_and_matching_delete_revision_is_preserved() {
    let dir = tempfile::tempdir().unwrap();
    let (path, mut target, repo) = profile(dir.path(), "sqlite");
    let scope = crate::host_connection_scope();
    let ticket = Arc::new(
        repo.prepare_saved_delete(&scope, &target.id)
            .unwrap()
            .unwrap(),
    );
    let session = Session {
        connection_id: target.id.clone(),
        generation: 1,
    };
    target.session = Some(session.clone());
    let close = DeleteOwner {
        connection_id: target.id.clone(),
        session_generation: 1,
        host_token: "opaque-test".into(),
    };
    let mut opened = Some((close, Arc::clone(&ticket)));
    let mut controller = Controller::default();
    let first = Owner::next(1).unwrap();
    let second = Owner::next(1).unwrap();
    let third = Owner::next(1).unwrap();
    let load = |owner| Request::Load {
        owner,
        target: target.clone(),
    };
    let save = |owner| Request::Save {
        owner,
        target: target.clone(),
        prefs: BoundedPrefs::new(datazen_ui_api::ObjectFilterPrefs {
            table_name_exclude: Some("*_old".into()),
            ..Default::default()
        })
        .unwrap(),
    };
    let before = fs::read(&path).unwrap();
    assert!(matches!(
        controller.run(&repo, &mut opened, Some(&session), load(first)),
        Outcome::Loaded(_)
    ));
    let replacement = Session {
        generation: 2,
        ..session.clone()
    };
    assert!(matches!(
        controller.run(&repo, &mut opened, Some(&replacement), save(first)),
        Outcome::Stale
    ));
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(matches!(
        controller.run(&repo, &mut opened, Some(&session), load(second)),
        Outcome::Loaded(_)
    ));
    assert!(matches!(
        controller.run(&repo, &mut opened, Some(&session), save(second)),
        Outcome::Saved(_)
    ));
    let current = &opened.as_ref().unwrap().1;
    assert!(!Arc::ptr_eq(current, &ticket));
    assert!(repo.saved_delete_ticket_current(&scope, current).unwrap());
    assert!(matches!(
        controller.run(&repo, &mut opened, Some(&session), load(third)),
        Outcome::Loaded(_)
    ));
    let after = fs::read(&path).unwrap();
    let next = dir.path().join("replacement.json");
    fs::write(&next, &after).unwrap();
    fs::rename(next, &path).unwrap();
    assert!(matches!(
        controller.run(&repo, &mut opened, Some(&session), save(third)),
        Outcome::Stale
    ));
    assert_eq!(fs::read(&path).unwrap(), after);
}
