use super::*;
use std::{fs, os::unix::fs::symlink};
#[test]
fn missing_symlink_replacement_and_caps_are_not_accepted() {
    let tmp = tempfile::tempdir().unwrap();
    let root = File::open(tmp.path()).unwrap();
    let path = tmp.path().join(Leaf::Workflows.name());
    assert!(matches!(
        receipt(&root, Leaf::Workflows),
        Err(Error::Missing)
    ));
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    fs::write(&path, b"[]").unwrap();
    let before = receipt(&root, Leaf::Workflows).unwrap();
    assert!(receipt(&root, Leaf::Workflows).unwrap() == before);
    let new = tmp.path().join("next");
    fs::write(&new, b"[]").unwrap();
    fs::rename(&new, &path).unwrap();
    assert!(receipt(&root, Leaf::Workflows).unwrap() != before);
    fs::rename(&path, &new).unwrap();
    symlink(&new, &path).unwrap();
    assert!(matches!(
        receipt(&root, Leaf::Workflows),
        Err(Error::Unavailable)
    ));
    fs::remove_file(&path).unwrap();
    fs::hard_link(&new, &path).unwrap();
    assert!(matches!(
        receipt(&root, Leaf::Workflows),
        Err(Error::Unavailable)
    ));
    fs::remove_file(&new).unwrap();
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(LIMIT + 1)
        .unwrap();
    assert!(matches!(
        receipt(&root, Leaf::Workflows),
        Err(Error::Oversize)
    ));
}
#[test]
fn claims_in_legacy_rows_do_not_grant_origin() {
    let input = br#"[{"id":"native","name":"My workflow","description":"","visibility":"user","definitionYaml":"author: me","createdAt":"","updatedAt":"","nativeProvenance":{"origin":"nativeUserCreate"}}]"#;
    let rows = parse(input).unwrap();
    assert_eq!(rows[0].id, "native");
    assert_eq!(rows[0].title, "My workflow");
    let document = std::str::from_utf8(input).unwrap();
    let hidden = document.replace("\"user\"", "\"dashboardHidden\"");
    assert!(parse(hidden.as_bytes()).unwrap().is_empty());
    let row = &document[1..document.len() - 1];
    assert!(matches!(
        parse(format!("[{row},{row}]").as_bytes()),
        Err(Error::DuplicateId)
    ));
    assert_eq!(on_disappearance(Error::Missing), Error::Changed);
    assert!(matches!(parse(b"{}"), Err(Error::Invalid)));
}
#[test]
fn stable_pair_projects_exact_ids_without_changing_synthetic_documents() {
    use super::super::{dashboard_rules, empty_dashboard, visible_workflow_widget, ViewMode};
    let tmp = tempfile::tempdir().unwrap();
    let root = File::open(tmp.path()).unwrap();
    let workflows = tmp.path().join(Leaf::Workflows.name());
    let dashboards = tmp.path().join(Leaf::Dashboards.name());
    let records = br#"[{"id":"chosen","name":"Same","description":"","visibility":"user","definitionYaml":"","createdAt":"","updatedAt":""},{"id":"other","name":"Same","description":"","visibility":"user","definitionYaml":"","createdAt":"","updatedAt":""}]"#;
    fs::write(&workflows, records).unwrap();
    assert!(matches!(stable_pair(&root), Err(Error::Missing)));
    assert!(!dashboards.exists());
    let board = empty_dashboard("board", "Same");
    let mut document = DashboardDocument {
        dashboards: vec![dashboard_rules::dashboard_to_record(&board)],
        ..DashboardDocument::default()
    };
    for id in ["chosen", "other"] {
        let mut widget =
            visible_workflow_widget(&board, id, "Same".into(), ViewMode::Table, None);
        widget.id = format!("widget-{id}");
        document
            .widgets
            .push(dashboard_rules::widget_to_record(&widget, &board.id, 0));
    }
    let bytes = serde_json::to_vec(&document).unwrap();
    fs::write(&dashboards, &bytes).unwrap();
    let result = project_links(stable_pair(&root).unwrap(), "chosen").unwrap();
    assert_eq!(result.links.len(), 1);
    assert_eq!(result.links[0].board_id, "board");
    assert_eq!(result.links[0].widget_id, "widget-chosen");
    assert_eq!(fs::read(&dashboards).unwrap(), bytes);
    assert_eq!(fs::read(&workflows).unwrap().as_slice(), records);
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);

    let same = project_links(stable_pair(&root).unwrap(), "chosen").unwrap();
    assert_eq!(require_same_revision(&result, &same), Ok(()));
    let other = project_links(stable_pair(&root).unwrap(), "other").unwrap();
    assert_eq!(require_same_revision(&result, &other), Err(Error::Changed));

    // Same selected references and different exact durable bytes still conflict.
    let mut changed_bytes = bytes;
    changed_bytes.push(b' ');
    fs::write(&dashboards, changed_bytes).unwrap();
    let changed = project_links(stable_pair(&root).unwrap(), "chosen").unwrap();
    assert_eq!(
        require_same_revision(&result, &changed),
        Err(Error::Changed)
    );

    document.widgets[0].dashboard_id = "dangling".into();
    fs::write(dashboards, serde_json::to_vec(&document).unwrap()).unwrap();
    assert!(matches!(
        project_links(stable_pair(&root).unwrap(), "chosen"),
        Err(Error::Invalid)
    ));
}

#[test]
fn saved_source_disk_must_match_exact_cached_record_and_id() {
    let dir = tempfile::tempdir().unwrap();
    let root = File::open(dir.path()).unwrap();
    let path = dir.path().join(Leaf::Workflows.name());
    let timestamp = "2026-01-01T00:00:00Z".to_owned();
    let saved = WorkflowDefinitionRecord {
        id: "chosen".into(),
        name: "Same".into(),
        description: String::new(),
        visibility: WorkflowVisibility::User,
        definition_yaml: "id: chosen\n".into(),
        created_at: timestamp.clone(),
        updated_at: timestamp,
    };
    let mut other = saved.clone();
    other.id = "other".into();
    let bytes = serde_json::to_vec(&[saved.clone(), other.clone()]).unwrap();
    fs::write(&path, &bytes).unwrap();
    let read = || receipt(&root, Leaf::Workflows).unwrap().bytes;
    let a = select_saved_workflow(&read(), "chosen", &saved).unwrap();
    assert_eq!(a.record, saved);
    assert_ne!(
        a.content_revision,
        select_saved_workflow(&read(), "other", &other)
            .unwrap()
            .content_revision
    );
    assert!(matches!(
        select_saved_workflow(&read(), "other", &saved),
        Err(Error::Changed)
    ));
    assert_eq!(fs::read(&path).unwrap(), bytes);

    let mut changed = saved.clone();
    changed.definition_yaml.push(' ');
    fs::write(
        &path,
        serde_json::to_vec(&[changed.clone(), other]).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        select_saved_workflow(&read(), "chosen", &saved),
        Err(Error::Changed)
    ));
    assert_ne!(
        a.content_revision,
        select_saved_workflow(&read(), "chosen", &changed)
            .unwrap()
            .content_revision
    );

    fs::write(
        &path,
        serde_json::to_vec(&[changed.clone(), changed.clone()]).unwrap(),
    )
    .unwrap();
    assert!(matches!(
        select_saved_workflow(&read(), "chosen", &changed),
        Err(Error::DuplicateId)
    ));
}

#[test]
fn real_profile_anchor_and_intent_revalidate_then_refuse_changed_bytes() {
    use crate::startup_diagnostics_consent::DefaultProfile;
    use std::{io::Write, os::unix::fs::OpenOptionsExt};
    let scratch = tempfile::tempdir().unwrap();
    let base = scratch.path().canonicalize().unwrap();
    let root = base.join("datazen-native");
    fs::create_dir(&root).unwrap();
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    let connections = root.join("connections.json");
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&connections)
        .unwrap()
        .write_all(br#"{"connections":[]}"#)
        .unwrap();
    fs::set_permissions(&connections, fs::Permissions::from_mode(0o600)).unwrap();
    let anchor = ProfileAnchor::capture(DefaultProfile {
        connections: &connections,
        override_present: false,
        xdg_data_home: Some(base.as_os_str()),
        home: None,
    })
    .unwrap();
    let workflows = root.join(Leaf::Workflows.name());
    let dashboards = root.join(Leaf::Dashboards.name());
    let workflow_bytes = br#"[{"id":"chosen","name":"Chosen","description":"","visibility":"user","definitionYaml":"","createdAt":"","updatedAt":""}]"#;
    let dashboard_bytes = serde_json::to_vec(&DashboardDocument::default()).unwrap();
    fs::write(&workflows, workflow_bytes).unwrap();
    fs::write(&dashboards, &dashboard_bytes).unwrap();
    let expected = observe_links(&anchor, &root, "chosen").unwrap();
    let intent = Intent::acquire(&anchor, &root).unwrap();
    {
        let verified =
            revalidate_links_under_intent(&intent, &anchor, &root, &expected).unwrap();
        assert!(verified._current.links.is_empty());
    }
    assert_eq!(fs::read(&workflows).unwrap().as_slice(), workflow_bytes);
    assert_eq!(fs::read(&dashboards).unwrap(), dashboard_bytes);

    // Deliberately emulate a nonparticipating legacy writer in this private fixture.
    let mut changed = dashboard_bytes;
    changed.push(b' ');
    fs::write(&dashboards, &changed).unwrap();
    assert!(matches!(
        revalidate_links_under_intent(&intent, &anchor, &root, &expected),
        Err(RevalidationError::Observation(Error::Changed))
    ));
    assert_eq!(fs::read(workflows).unwrap().as_slice(), workflow_bytes);
    assert_eq!(fs::read(dashboards).unwrap(), changed);
}
