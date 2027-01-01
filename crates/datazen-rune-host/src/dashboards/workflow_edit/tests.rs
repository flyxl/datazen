mod step_type_tests;
mod variables_tests;

use super::*;
use std::fs;

fn new_query() -> Draft {
    Draft {
        name: "Same title".into(),
        description: "New exact-ID workflow".into(),
        connection: Some("profile-a".into()),
        database: Some("main".into()),
        steps: vec![
            Step::query("upstream", "SELECT 17 AS value"),
            Step {
                connection: Some("profile-b".into()),
                database: Some("archive".into()),
                ..Step::query("downstream", "SELECT {{steps.upstream.rows.0.value}}")
            },
        ],
        variables: Vec::new(),
        schedule_enabled: false,
        schedule_interval_secs: None,
    }
}

#[test]
fn native_create_appends_same_title_with_exact_id_scope_sql_and_raw_peer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEAF);
    let existing = serde_json::to_string_pretty(&record("peer")).unwrap();
    let raw_peer = format!(r#"{{"extra": {{"keep" : 5}},  {}"#, &existing[1..]);
    let before = format!("[{raw_peer}]");
    fs::write(&path, &before).unwrap();
    let store = FileWorkflowStore::open(&path).unwrap();

    let draft = new_query();
    let document = FileWorkflowStore::native_create_preview(CreateInput::Visual {
        id: "new-exact".into(),
        draft: draft.clone(),
    })
    .unwrap();
    assert_eq!(document.draft.as_ref(), Some(&draft));
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    let exact_yaml = format!(
        "# comment kept verbatim
{}",
        document.yaml
    );
    store
        .native_create(CreateInput::Yaml(exact_yaml.clone()))
        .unwrap();

    let raw: Vec<Box<RawValue>> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw.len(), 2);
    assert_eq!(raw[0].get(), raw_peer);
    let created: WorkflowDefinitionRecord = serde_json::from_str(raw[1].get()).unwrap();
    assert_eq!(
        (created.id.as_str(), created.name.as_str()),
        ("new-exact", "Same title")
    );
    assert_eq!(created.definition_yaml, exact_yaml);
    let reopened = FileWorkflowStore::open(&path).unwrap();
    assert_eq!(
        reopened.native_edit_open("new-exact").unwrap().draft,
        Some(draft)
    );
    assert_eq!(
        reopened.native_edit_open("peer").unwrap().title,
        "Same title"
    );
}

#[test]
fn incomplete_visual_draft_has_a_yaml_preview_but_cannot_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEAF);
    let store = FileWorkflowStore::open(&path).unwrap();
    let mut draft = new_query();
    draft.name.clear();
    draft.steps.clear();
    let input = CreateInput::Visual {
        id: String::new(),
        draft: draft.clone(),
    };
    let preview = FileWorkflowStore::native_create_preview(input).unwrap();
    let source = yaml(&preview.yaml).unwrap();
    assert_eq!(source["name"].as_str(), Some(""));
    assert!(source["steps"].as_sequence().is_some_and(Vec::is_empty));
    assert_eq!(preview.draft, Some(draft));
    assert_eq!(
        store.native_create(CreateInput::Yaml(preview.yaml)),
        Err(Error::Invalid)
    );
    assert!(!path.exists());
}

#[test]
fn native_create_rejects_bad_input_and_duplicate_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEAF);
    let store = FileWorkflowStore::open(&path).unwrap();
    let visual = |id: &str, draft| CreateInput::Visual {
        id: id.into(),
        draft,
    };
    assert_eq!(
        store.native_create(visual("", new_query())),
        Err(Error::Invalid)
    );
    let mut out_of_order = new_query();
    out_of_order.steps.swap(0, 1);
    assert_eq!(
        store.native_create(visual("new", out_of_order)),
        Err(Error::Dependency)
    );
    let mut duplicate_step = new_query();
    duplicate_step.steps[1].id = duplicate_step.steps[0].id.clone();
    assert_eq!(
        store.native_create(visual("new", duplicate_step)),
        Err(Error::Invalid)
    );
    let mut blank_sql = new_query();
    blank_sql.steps[0].sql.clear();
    assert_eq!(
        store.native_create(visual("new", blank_sql)),
        Err(Error::Invalid)
    );
    assert!(!path.exists());

    store
        .native_create(visual("existing", new_query()))
        .unwrap();
    let before = read(&path).unwrap();
    let mut different_title = new_query();
    different_title.name = "Not the existing title".into();
    assert_eq!(
        store.native_create(visual("existing", different_title)),
        Err(Error::DuplicateId)
    );
    assert_eq!(
        store.native_create(CreateInput::Yaml(
            "id: other
name: Bad
description: no
schedule: {enabled: true}
steps: []
"
            .into()
        )),
        Err(Error::Unsupported)
    );
    let after = read(&path).unwrap();
    assert!(before == after);
}

fn record(id: &str) -> WorkflowDefinitionRecord {
    WorkflowDefinitionRecord {
        id: id.into(),
        name: "Same title".into(),
        description: "synthetic".into(),
        visibility: WorkflowVisibility::User,
        definition_yaml: format!(
            r#"id: {id}
name: Same title
description: synthetic
version: '1'
author: QA definition
timeout_secs: 55
schedule: {{enabled: false, interval_secs: 7200}}
variables:
  - name: preserved
    type: string
    description: keep
    default: untouched
opaque_metadata: {{marker: untouched}}
steps:
  - id: producer
    type: query
    sql: SELECT 2 AS picked_id
    timeout_secs: 13
    on_error: {{strategy: skip}}
    opaque_step: keep
  - id: consumer
    type: query
    sql: 'SELECT id FROM fixture WHERE id = {{{{steps.producer.rows[0].picked_id}}}}'
  - id: third
    type: query
    sql: SELECT 3
"#
        ),
        created_at: "created".into(),
        updated_at: "before".into(),
    }
}

#[test]
fn workflow_edit_preserves_step_ids_dependency_and_unedited_yaml_fields() {
    let record = record("selected");
    let mut draft = projection(&record.definition_yaml, &record.id).unwrap();
    draft.steps[1].sql.push_str(" ORDER BY id");
    let removed = draft.steps.pop().unwrap();
    draft.steps.insert(0, removed);
    let (_, next) = replacement(&record, Input::Visual(draft.clone())).unwrap();
    let parsed = yaml(&next).unwrap();
    assert_eq!(projection(&next, &record.id).unwrap(), draft);
    assert_eq!(
        parsed["opaque_metadata"]["marker"].as_str(),
        Some("untouched")
    );
    assert_eq!(parsed["author"].as_str(), Some("QA definition"));
    assert_eq!(parsed["timeout_secs"].as_i64(), Some(55));
    assert_eq!(parsed["schedule"]["interval_secs"].as_i64(), Some(7200));
    assert_eq!(
        parsed["variables"][0]["default"].as_str(),
        Some("untouched")
    );
    assert_eq!(parsed["steps"][1]["id"].as_str(), Some("producer"));
    assert_eq!(parsed["steps"][1]["opaque_step"].as_str(), Some("keep"));
    assert_eq!(parsed["steps"][1]["timeout_secs"].as_i64(), Some(13));
    assert_eq!(
        parsed["steps"][1]["on_error"]["strategy"].as_str(),
        Some("skip")
    );
    let (roundtrip, encoded) = replacement(&record, Input::Yaml(next.clone())).unwrap();
    assert_eq!(roundtrip, draft);
    assert_eq!(encoded, next);

    let mut invalid = draft.clone();
    invalid.steps.retain(|step| step.id != "producer");
    assert_eq!(
        replacement(&record, Input::Visual(invalid)),
        Err(Error::Dependency)
    );
    let mut forward = draft;
    forward.steps.swap(1, 2);
    assert_eq!(
        replacement(&record, Input::Visual(forward)),
        Err(Error::Dependency)
    );
    assert_eq!(
        replacement(
            &record,
            Input::Yaml(next.replace("marker: untouched", "marker: changed"))
        ),
        Err(Error::Unsupported)
    );
}

#[test]
fn workflow_edit_by_exact_id_preserves_same_name_peer_and_refuses_stale() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("datazen-native");
    fs::create_dir(&root).unwrap();
    let connection_path = root.join("connections.json");
    assert!(!connection_path.exists());
    let path = root.join(LEAF);
    let first = to_raw(&record("peer")).unwrap();
    let mut second = distinct_fields(to_raw(&record("selected")).unwrap().get()).unwrap();
    let opaque = r#"{ "values": [1, 2], "spaced": true }"#;
    second.insert(
        "opaque".into(),
        RawValue::from_string(opaque.into()).unwrap(),
    );
    let original = serde_json::to_vec(&[first, to_raw(&second).unwrap()]).unwrap();
    fs::write(&path, &original).unwrap();
    let store = FileWorkflowStore::open(&path).unwrap();
    let open = store.native_edit_open("selected").unwrap();
    assert_eq!(
        store.native_edit_open("missing").unwrap_err(),
        Error::Missing
    );
    assert_eq!(
        store.native_edit_save(
            "peer",
            &open.revision,
            Input::Visual(open.draft.clone().unwrap())
        ),
        Err(Error::Changed)
    );
    assert_eq!(
        store.native_edit_save(
            "selected",
            &open.revision,
            Input::Visual(open.draft.clone().unwrap())
        ),
        Ok(())
    );
    assert_eq!(fs::read(&path).unwrap(), original);

    let mut draft = open.draft.clone().unwrap();
    let mut rename = draft.clone();
    rename.steps[0].id = "renamed".into();
    rename.steps[1].sql = rename.steps[1]
        .sql
        .replace("steps.producer.", "steps.renamed.");
    assert_eq!(
        store.native_edit_save("selected", &open.revision, Input::Visual(rename)),
        Err(Error::Unsupported)
    );
    let renamed_yaml = open
        .yaml
        .replace("id: producer", "id: renamed")
        .replace("steps.producer.", "steps.renamed.");
    assert_eq!(
        store.native_edit_save("selected", &open.revision, Input::Yaml(renamed_yaml)),
        Err(Error::Unsupported)
    );
    assert_eq!(fs::read(&path).unwrap(), original);

    // An unrelated connections file created, then atomically replaced
    // since Open, cannot gate the workflow editor.
    fs::write(&connection_path, "{}\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&connection_path, fs::Permissions::from_mode(0o644)).unwrap();
    }
    let mut changed_connections = tempfile::NamedTempFile::new_in(&root).unwrap();
    changed_connections
        .write_all(b"{\"synthetic\":true}\n")
        .unwrap();
    changed_connections.persist(&connection_path).unwrap();
    draft.steps.pop();
    store
        .native_edit_save("selected", &open.revision, Input::Visual(draft.clone()))
        .unwrap();
    let written = fs::read(&path).unwrap();
    let before: Vec<Box<RawValue>> = serde_json::from_slice(&original).unwrap();
    let after: Vec<Box<RawValue>> = serde_json::from_slice(&written).unwrap();
    assert_eq!(before[0].get(), after[0].get());
    let fields = distinct_fields(after[1].get()).unwrap();
    assert_eq!(fields["opaque"].get(), opaque);
    assert_eq!(fields["id"].get(), r#""selected""#);
    assert_eq!(fields["createdAt"].get(), r#""created""#);
    let reopened = FileWorkflowStore::open(&path).unwrap();
    let exact = reopened.native_edit_open("selected").unwrap();
    assert_eq!(exact.draft, Some(draft));
    assert_eq!(
        store.native_edit_save(
            "selected",
            &open.revision,
            Input::Visual(open.draft.unwrap())
        ),
        Err(Error::Changed)
    );
    assert_eq!(fs::read(&path).unwrap(), written);
}

#[test]
fn workflow_edit_projects_ai_but_refuses_unsupported_steps_and_opaque_dependencies() {
    let mut r = record("selected");
    let draft = projection(&r.definition_yaml, &r.id).unwrap();
    let encoded = to_raw(&r).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let blob = Blob {
        stamp: stamp(&fs::metadata(tmp.path()).unwrap()),
        raw: serde_json::to_vec(&[&encoded, &encoded]).unwrap(),
    };
    assert!(matches!(
        inspect(&blob, "selected", &[r.clone(), r.clone()]),
        Err(Error::Missing)
    ));
    let mut other = r.clone();
    other.definition_yaml = other
        .definition_yaml
        .replace("type: query\n    sql: SELECT 3", "type: ai\n    prompt: QA");
    let ai_draft = projection(&other.definition_yaml, &other.id).unwrap();
    assert_eq!(ai_draft.steps[2].kind, StepKind::Ai);
    let unsupported = other
        .definition_yaml
        .replace("type: ai\n    prompt: QA", "type: merge\n    sources: []");
    assert_eq!(projection(&unsupported, &other.id), Err(Error::Unsupported));
    let mut unsupported_record = r.clone();
    unsupported_record.definition_yaml = unsupported;
    let path = tmp.path().join(LEAF);
    let bytes = serde_json::to_vec(&[unsupported_record.clone()]).unwrap();
    fs::write(&path, &bytes).unwrap();
    let store = FileWorkflowStore::open(&path).unwrap();
    let view = store.native_edit_open("selected").unwrap();
    assert!(view.draft.is_none() && view.revision.is_empty());
    assert_eq!(view.yaml, unsupported_record.definition_yaml);
    assert_eq!(
        store.native_edit_save("selected", &view.revision, Input::Yaml(view.yaml)),
        Err(Error::Changed)
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);

    r.definition_yaml = r.definition_yaml.replace(
        "opaque_step: keep",
        "opaque_step: '{{steps.third.rows[0].id}}'",
    );
    let mut removed = draft;
    removed.steps.pop();
    assert_eq!(
        replacement(&r, Input::Visual(removed)),
        Err(Error::Unsupported)
    );
}
