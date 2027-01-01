use super::{read, set, set_plugin};
use crate::LiveAdapter;
use crate::store::FileConnectionRepository;
use datazen::workflow::domain::model::{WorkflowDefinition, WorkflowStep};
use std::path::Path;
use std::sync::Arc;

fn adapter(data_dir: &Path) -> LiveAdapter {
    let repository = Arc::new(
        FileConnectionRepository::open(&data_dir.join("connections.json"))
            .unwrap_or_else(|error| panic!("open isolated connection repository: {error}")),
    );
    // The registry deliberately refuses symlinks, including macOS's /var alias.
    LiveAdapter::with_data_dir(repository, &data_dir.canonicalize().unwrap())
}

fn workflow(id: &str) -> WorkflowDefinition {
    WorkflowDefinition {
        id: id.into(),
        name: "Isolated workflow".into(),
        description: "Test workflow selection".into(),
        version: None,
        author: None,
        variables: Vec::new(),
        connection: None,
        database: None,
        steps: vec![WorkflowStep::Query {
            id: "read".into(),
            sql: "SELECT 1".into(),
            connection: None,
            database: None,
            timeout_secs: None,
            on_error: None,
        }],
        blocks: Vec::new(),
        output: None,
        timeout_secs: None,
        error_handling: None,
        schedule: None,
        visibility: Default::default(),
    }
}

#[test]
fn selection_merges_settings_and_survives_a_fresh_adapter() {
    let directory = tempfile::tempdir()
        .unwrap_or_else(|error| panic!("create isolated workflow settings directory: {error}"));
    let mut host = adapter(directory.path());
    let scope = crate::dashboards::host_scope();
    futures_executor::block_on(host.workflows.save(&scope, &workflow("daily-read")))
        .unwrap_or_else(|error| panic!("save isolated workflow definition: {error}"));
    std::fs::write(
        crate::settings::settings_path(directory.path()),
        br#"{"unrelated":"keep"}"#,
    )
    .unwrap_or_else(|error| panic!("seed isolated settings: {error}"));

    assert!(
        read(&host)
            .expect("default workflow settings")
            .workflow_ids
            .is_empty()
    );
    let saved = set(&mut host, "daily-read", true).expect("enable visible workflow");
    assert_eq!(saved.workflow_ids, vec!["daily-read"]);
    let document: serde_json::Value = serde_json::from_slice(
        &std::fs::read(crate::settings::settings_path(directory.path()))
            .unwrap_or_else(|error| panic!("read saved settings: {error}")),
    )
    .unwrap_or_else(|error| panic!("parse saved settings: {error}"));
    assert_eq!(
        document["aiWorkflowToolIds"],
        serde_json::json!(["daily-read"])
    );
    assert_eq!(document["unrelated"], "keep");

    drop(host);
    let reopened = adapter(directory.path());
    assert_eq!(
        read(&reopened)
            .expect("workflow settings read after restart")
            .workflow_ids,
        vec!["daily-read"]
    );
}

#[test]
fn stale_workflow_id_is_refused_without_changing_the_settings_file() {
    let directory = tempfile::tempdir()
        .unwrap_or_else(|error| panic!("create isolated workflow settings directory: {error}"));
    let mut host = adapter(directory.path());
    let path = crate::settings::settings_path(directory.path());
    std::fs::write(&path, br#"{"aiWorkflowToolIds":["kept"],"future":true}"#)
        .unwrap_or_else(|error| panic!("seed isolated settings: {error}"));
    let before =
        std::fs::read(&path).unwrap_or_else(|error| panic!("read original settings: {error}"));

    assert!(set(&mut host, "deleted-workflow", true).is_err());
    assert_eq!(
        std::fs::read(&path).unwrap_or_else(|error| panic!("read settings after refusal: {error}")),
        before
    );
}

#[test]
fn plugin_selection_requires_an_enabled_declared_command_tool_and_persists() {
    let directory = tempfile::tempdir()
        .unwrap_or_else(|error| panic!("create isolated plugin settings directory: {error}"));
    let data_dir = directory
        .path()
        .canonicalize()
        .unwrap_or_else(|error| panic!("canonicalize isolated data directory: {error}"));
    let wapp = data_dir.join("wapps/acme.demo");
    std::fs::create_dir_all(&wapp)
        .unwrap_or_else(|error| panic!("create isolated Wapp directory: {error}"));
    std::fs::write(
        wapp.join("manifest.json"),
        br#"{"id":"acme.demo","name":"AI fixture","version":"1.0.0","apiVersion":2,"contributes":{},"permissions":["command:invoke"],"ai":{"tools":[{"name":"read_marker","readOnly":true,"command":"query","connection":"c1","inputSchema":{"type":"object"},"input":{"sql":"SELECT 1"}}]}}"#,
    )
    .unwrap_or_else(|error| panic!("write isolated Wapp manifest: {error}"));
    std::fs::write(wapp.join(".enabled"), b"1\n")
        .unwrap_or_else(|error| panic!("enable isolated Wapp: {error}"));
    datazen::workspace_apps::validate_wapp_dir(&wapp)
        .unwrap_or_else(|error| panic!("validate isolated Wapp manifest: {error}"));
    crate::wapp_listing::read_list(&data_dir)
        .unwrap_or_else(|error| panic!("securely list isolated Wapp: {error:?}"));
    std::fs::write(
        crate::settings::settings_path(&data_dir),
        br#"{"aiWorkflowToolIds":["keep-workflow"],"future":true}"#,
    )
    .unwrap_or_else(|error| panic!("seed isolated plugin settings: {error}"));

    let mut host = adapter(&data_dir);
    let saved = set_plugin(&mut host, "acme.demo", true).expect("enable declared plugin tool");
    assert_eq!(saved.plugin_ids, vec!["acme.demo"]);
    assert_eq!(saved.workflow_ids, vec!["keep-workflow"]);
    assert_eq!(saved.plugins.len(), 1);
    assert_eq!(saved.plugins[0].id, "acme.demo");

    let path = crate::settings::settings_path(&data_dir);
    let before = std::fs::read(&path).expect("read plugin settings");
    assert!(set_plugin(&mut host, "missing.plugin", true).is_err());
    assert_eq!(std::fs::read(&path).expect("read after refusal"), before);
    drop(host);

    let reopened = adapter(&data_dir);
    let settings = read(&reopened).expect("read bridge settings after reopen");
    assert_eq!(settings.plugin_ids, vec!["acme.demo"]);
    assert_eq!(settings.plugins[0].ai_tools.as_ref().map(Vec::len), Some(1));
}

#[test]
fn actual_tool_selection_dedups_appends_and_preserves_other_ids_and_fields() {
    let directory = tempfile::tempdir().expect("isolated settings directory");
    let path = crate::settings::settings_path(directory.path());
    std::fs::write(
        &path,
        br#"{
        "aiWorkflowToolIds":["a","b","b","unknown-retain",7,""],
        "aiPluginToolIds":["other-plugin"],
        "future":{"opaque":[1,2,3]}
    }"#,
    )
    .expect("seed disposable settings");
    let mut host = adapter(directory.path());
    let scope = crate::dashboards::host_scope();
    for id in ["a", "b", "c"] {
        let mut definition = workflow(id);
        definition.name = format!("Fixture workflow {id}");
        futures_executor::block_on(host.workflows.save(&scope, &definition))
            .expect("save disposable workflow");
    }
    for (id, enabled, expected) in [
        ("c", true, vec!["a", "b", "unknown-retain", "c"]),
        ("a", true, vec!["b", "unknown-retain", "c", "a"]),
        ("a", false, vec!["b", "unknown-retain", "c"]),
        ("a", false, vec!["b", "unknown-retain", "c"]),
    ] {
        let saved = set(&mut host, id, enabled).expect("authorized visible workflow");
        assert_eq!(saved.workflow_ids, expected);
        assert_eq!(saved.plugin_ids, vec!["other-plugin"]);
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(raw["aiWorkflowToolIds"], serde_json::json!(expected));
        assert_eq!(raw["future"], serde_json::json!({"opaque":[1,2,3]}));
    }
    let before = std::fs::read(&path).unwrap();
    assert!(set(&mut host, "missing-workflow", true).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), before);
}
