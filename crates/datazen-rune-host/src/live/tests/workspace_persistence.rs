use super::*;

#[test]
fn snippets_persist_through_the_adapter_and_the_file() {
    let dir = temp_dir("snippets");
    let mut adapter = opened_adapter(&dir);

    // Create, refuse a duplicate, update, delete — through the adapter.
    adapter
        .save_snippet("top customers", "SELECT * FROM users")
        .unwrap();
    assert!(adapter.save_snippet("top customers", "SELECT 1").is_err());
    adapter
        .save_snippet("by name", "SELECT * FROM users ORDER BY name")
        .unwrap();
    adapter.update_snippet("by name", "SELECT 1").unwrap();
    let listed = adapter.snippets().unwrap();
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[1].sql, "SELECT 1", "the update landed");
    adapter.delete_snippet("top customers").unwrap();
    assert_eq!(adapter.snippets().unwrap().len(), 1);

    // A fresh store over the same file reads the same snippets back:
    // the file is the store (the live session keeps the sqlite file
    // locked, so the reopen goes through the store, not the adapter).
    let store = crate::snippets::FileSnippets::open(&dir.join("snippets.json")).unwrap();
    let listed = store.list();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "by name");
    let on_disk = std::fs::read_to_string(dir.join("snippets.json")).unwrap();
    assert!(
        on_disk.contains("by name"),
        "the file carries the snippet: {on_disk}"
    );
}

#[test]
fn a_saved_workflow_round_trips_and_survives_a_restart() {
    use datazen_ui_api::native_workflow_edit::{CreateInput, Error, Input};
    use serde_json::{json, value::RawValue};
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workflows.json");
    let history_path = dir.path().join("workflow-run-history.json");
    let open = || {
        let repo = FileConnectionRepository::open(&dir.path().join("connections.json")).unwrap();
        LiveAdapter::with_data_dir(Arc::new(repo), dir.path())
    };
    let rows = || serde_json::from_slice::<Vec<Box<RawValue>>>(&fs::read(&path).unwrap()).unwrap();
    let old_yaml = r#"id: counts
name: counts
description: Saved in the native UI
version: null
author: null
variables: []
connection: null
database: null
steps:
- type: query
  id: s1
  sql: SELECT count(*) FROM users
  connection: null
  database: null
  timeout_secs: 60
  on_error: null
- type: query
  id: s2
  sql: SELECT no_such_column FROM users
  connection: null
  database: null
  timeout_secs: 60
  on_error: null
blocks: []
output: null
timeout_secs: 60
error_handling: null
schedule: null
visibility: user
"#;
    let when = "2026-12-01T00:00:00Z";
    // Use the old N13 writer's real persisted shape before opening the new host.
    fs::write(
        &path,
        serde_json::to_vec_pretty(&json!([{
            "id": "counts", "name": "counts", "description": "Saved in the native UI",
            "visibility": "user", "definitionYaml": old_yaml, "createdAt": when, "updatedAt": when
        }]))
        .unwrap(),
    )
    .unwrap();
    let legacy = rows().remove(0);
    let history = json!([{
        "id": "prior-run", "workflowId": "counts", "workflowName": "counts",
        "createdAt": when, "variables": {},
        "result": { "success": true, "steps": [], "totalTimeMs": 1, "finalOutput": "retained" }
    }])
    .to_string();
    fs::write(&history_path, &history).unwrap();
    let new_yaml = r#"id: new-counts
name: counts
description: ''
steps:
  - type: query
    id: s1
    sql: SELECT 1
  - type: query
    id: s2
    sql: SELECT 2
"#;
    let mut adapter = open();
    assert_eq!(
        adapter.open_native_workflow_edit("counts").unwrap().yaml,
        old_yaml
    );
    let original = fs::read(&path).unwrap();
    assert_eq!(
        adapter.create_native_workflow(CreateInput::Yaml(
            new_yaml.replace("name: counts", "name: '  '")
        )),
        Err(Error::Invalid)
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    adapter
        .create_native_workflow(CreateInput::Yaml(new_yaml.into()))
        .unwrap();
    drop(adapter);

    let mut adapter = open();
    let listed = adapter.native_workflow_list().unwrap();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|row| row.name == "counts"));
    let ids = listed
        .iter()
        .map(|row| row.id.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids, ["counts", "new-counts"].into_iter().collect());
    let target = adapter.open_native_workflow_edit("new-counts").unwrap();
    assert_eq!(target.yaml, new_yaml);
    let mut draft = target.draft.unwrap();
    assert_eq!(draft.steps[0].sql, "SELECT 1");
    assert_eq!(draft.steps[1].sql, "SELECT 2");
    draft.steps[0].sql = "SELECT 3".into();
    adapter
        .save_native_workflow_edit("new-counts", &target.revision, Input::Visual(draft.clone()))
        .unwrap();
    let edited = fs::read(&path).unwrap();
    assert_eq!(
        adapter
            .open_native_workflow_edit("new-counts")
            .unwrap()
            .draft
            .unwrap()
            .steps,
        draft.steps
    );
    assert_eq!(
        rows()[0].get(),
        legacy.get(),
        "same-name legacy row stays byte-identical"
    );
    assert_eq!(
        adapter.save_native_workflow_edit("new-counts", &target.revision, Input::Visual(draft)),
        Err(Error::Changed)
    );
    assert_eq!(adapter.workflows().unwrap_err(), DESKTOP_NOT_IMPLEMENTED);
    assert_eq!(
        adapter
            .save_workflow("counts", &["SELECT 99".into()])
            .unwrap_err(),
        DESKTOP_NOT_IMPLEMENTED
    );
    assert!(adapter.delete_visible_workflow("counts").is_err());
    assert_eq!(
        fs::read(&path).unwrap(),
        edited,
        "removed name paths cannot mutate either row"
    );

    adapter.delete_visible_workflow_by_id("new-counts").unwrap();
    drop(adapter);
    let adapter = open();
    assert_eq!(adapter.native_workflow_list().unwrap()[0].id, "counts");
    assert_eq!(rows().len(), 1);
    assert_eq!(rows()[0].get(), legacy.get());
    let record = adapter
        .get_native_workflow_history("prior-run")
        .unwrap()
        .unwrap();
    assert_eq!(record.workflow_id, "counts");
    assert_eq!(record.result.final_output, "retained");
    assert_eq!(fs::read_to_string(history_path).unwrap(), history);
}
