use super::*;
use datazen_ui_api::native_workflow_edit::{CreateInput, Input, StepKind};

#[test]
fn native_create_accepts_explicit_query_yaml_from_visual_editor_shape() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("workflows.json");
    let store = super::super::FileWorkflowStore::open(&path).unwrap();
    let source = "id: e2e-workflow\nname: e2e-workflow\ndescription: \"\"\nversion: \"1\"\nsteps:\n  - type: query\n    id: update_customer\n    sql: \"UPDATE customers SET customer_name='workflow-wrote' WHERE id=1\"\n";

    let preview = super::super::FileWorkflowStore::native_create_preview(CreateInput::Yaml(
        source.to_owned(),
    ))
    .unwrap();
    assert_eq!(preview.yaml, source);
    store
        .native_create(CreateInput::Yaml(source.to_owned()))
        .unwrap();
}

#[test]
fn visual_type_changes_preserve_opaque_fields_and_refuse_unsafe_rows() {
    let original = super::record("selected");
    let mut ai_draft = super::super::projection(&original.definition_yaml, &original.id).unwrap();
    let ai = ai_draft
        .steps
        .iter_mut()
        .find(|step| step.id == "consumer")
        .unwrap();
    ai.kind = StepKind::Ai;
    ai.sql.clear();
    ai.prompt = "Summarize the workflow result".into();
    ai.connection = None;
    ai.database = None;

    let (saved, yaml) =
        super::super::replacement(&original, Input::Visual(ai_draft.clone())).unwrap();
    assert_eq!(saved, ai_draft);
    let value: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
    let rows = value["steps"].as_sequence().unwrap();
    assert_eq!(rows[1]["type"].as_str(), Some("ai"));
    assert_eq!(
        rows[1]["prompt"].as_str(),
        Some("Summarize the workflow result")
    );
    assert_eq!(rows[0]["timeout_secs"].as_u64(), Some(13));
    assert_eq!(rows[0]["on_error"]["strategy"].as_str(), Some("skip"));
    assert_eq!(rows[0]["opaque_step"].as_str(), Some("keep"));
    assert_eq!(
        value["opaque_metadata"]["marker"].as_str(),
        Some("untouched")
    );

    let mut unsafe_draft =
        super::super::projection(&original.definition_yaml, &original.id).unwrap();
    let producer = unsafe_draft
        .steps
        .iter_mut()
        .find(|step| step.id == "producer")
        .unwrap();
    producer.kind = StepKind::Ai;
    producer.sql.clear();
    producer.prompt = "Cannot discard the opaque field".into();
    producer.connection = None;
    producer.database = None;
    assert_eq!(
        super::super::replacement(&original, Input::Visual(unsafe_draft)),
        Err(datazen_ui_api::native_workflow_edit::Error::Unsupported)
    );
}

#[test]
fn visual_command_conversion_round_trips_structured_input() {
    let original = super::record("selected");
    let mut command_draft =
        super::super::projection(&original.definition_yaml, &original.id).unwrap();
    let command = command_draft
        .steps
        .iter_mut()
        .find(|step| step.id == "third")
        .unwrap();
    command.kind = StepKind::Command;
    command.sql.clear();
    command.command = Some("query.select".into());
    command.input.insert("limit".into(), serde_json::json!(25));
    command.database = Some("archive".into());
    command
        .input
        .insert("database".into(), serde_json::json!("archive"));

    let (_, yaml) = super::super::replacement(&original, Input::Visual(command_draft)).unwrap();
    let value: serde_yaml::Value = serde_yaml::from_str(&yaml).unwrap();
    let row = &value["steps"][2];
    assert_eq!(row["type"].as_str(), Some("command"));
    assert_eq!(row["command"].as_str(), Some("query.select"));
    assert_eq!(row["input"]["limit"].as_u64(), Some(25));
    assert_eq!(row["input"]["database"].as_str(), Some("archive"));
}
