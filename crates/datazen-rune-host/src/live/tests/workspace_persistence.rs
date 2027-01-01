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
    let dir = temp_dir("workflow-persist");
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap()),
        &dir,
    );
    // A fresh install lists no workflows.
    assert!(adapter.workflows().unwrap().is_empty());
    adapter
        .save_workflow("nightly etl", &["SELECT 1".into(), "SELECT 2".into()])
        .unwrap();
    let listed = adapter.workflows().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "nightly etl");
    assert_eq!(
        listed[0].steps,
        vec!["SELECT 1".to_owned(), "SELECT 2".to_owned()],
        "the UI's steps are the definition's query steps"
    );

    // A restart — a fresh adapter over the same data directory — still
    // lists it (the completion standard of N13).
    let mut adapter = LiveAdapter::with_data_dir(
        Arc::new(FileConnectionRepository::open(&dir.join("connections.json")).unwrap()),
        &dir,
    );
    let listed = adapter.workflows().unwrap();
    assert_eq!(listed.len(), 1, "the workflow survived the restart");
    assert_eq!(
        listed[0].steps,
        vec!["SELECT 1".to_owned(), "SELECT 2".to_owned()]
    );

    // An edit replaces the stored steps; the list stays one workflow.
    adapter
        .save_workflow("nightly etl", &["SELECT 3".into()])
        .unwrap();
    let listed = adapter.workflows().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed[0].steps,
        vec!["SELECT 3".to_owned()],
        "the edit replaced the steps"
    );

    // The port's contract: an empty name is refused.
    assert!(adapter.save_workflow("   ", &[]).is_err());
}
