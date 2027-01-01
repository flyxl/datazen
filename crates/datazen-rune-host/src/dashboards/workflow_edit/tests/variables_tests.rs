use super::*;

fn query_with_variables() -> Draft {
    let mut draft = new_query();
    draft.variables = vec![
        Variable {
            name: "min_id".into(),
            kind: "number".into(),
            description: "Minimum ID".into(),
            required: true,
        },
        Variable {
            name: "customer".into(),
            kind: "string".into(),
            description: "中文客户名".into(),
            required: false,
        },
    ];
    draft.steps[1].sql = "SELECT {{steps.upstream.rows.0.value}} WHERE id >= {{min_id}} AND name = '{{customer}}'".into();
    draft
}

#[test]
fn native_create_variables_visual_yaml_preserves_types_and_exact_saved_source() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEAF);
    let packed = serde_json::to_string_pretty(&record("peer")).unwrap();
    let peer = format!(r#"{{"future_field": {{ "n": 3 }}, {}"#, &packed[1..]);
    let before = format!("[{peer}]");
    fs::write(&path, &before).unwrap();
    let store = FileWorkflowStore::open(&path).unwrap();
    let draft = query_with_variables();

    let visual = FileWorkflowStore::native_create_preview(CreateInput::Visual {
        id: "typed".into(),
        draft: draft.clone(),
    })
    .unwrap();
    assert_eq!(visual.draft, Some(draft.clone()));
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    let parsed = yaml(&visual.yaml).unwrap();
    assert_eq!(parsed["variables"][0]["type"].as_str(), Some("number"));
    assert_eq!(parsed["variables"][0]["required"].as_bool(), Some(true));
    assert_eq!(parsed["variables"][1]["type"].as_str(), Some("string"));
    assert_eq!(parsed["variables"][1]["required"].as_bool(), Some(false));
    assert_eq!(
        parsed["variables"][1]["description"].as_str(),
        Some("中文客户名")
    );
    assert!(parsed["variables"][0].get("default").is_none());

    let exact = format!("# Preserved source\n{}\n", visual.yaml);
    let preview =
        FileWorkflowStore::native_create_preview(CreateInput::Yaml(exact.clone())).unwrap();
    assert_eq!(preview.draft.as_ref(), Some(&draft));
    assert_eq!(preview.yaml, exact);
    store
        .native_create(CreateInput::Yaml(exact.clone()))
        .unwrap();

    let raw: Vec<Box<RawValue>> = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(raw.len(), 2);
    assert_eq!(raw[0].get(), peer);
    let reopened = FileWorkflowStore::open(&path).unwrap();
    let saved = reopened.native_edit_open("typed").unwrap();
    assert_eq!(saved.draft.as_ref(), Some(&draft));
    assert_eq!(saved.yaml, exact);
    let unchanged = reopened
        .native_edit_preview("typed", &saved.revision, Input::Visual(draft.clone()))
        .unwrap();
    assert_eq!(unchanged.yaml, exact);
    let mut changed_variable = draft;
    changed_variable.variables[0].required = false;
    assert!(saved.editable_variable_metadata);
    let updated = reopened
        .native_edit_preview(
            "typed",
            &saved.revision,
            Input::Visual(changed_variable.clone()),
        )
        .unwrap();
    assert_eq!(updated.draft, Some(changed_variable));
    assert_eq!(reopened.native_edit_open("typed").unwrap().yaml, exact);
}

#[test]
fn saved_variable_metadata_preserves_defaults_opaque_rows_and_rejects_stale_or_unrepresented_edits(
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEAF);
    let peer = to_raw(&record("peer")).unwrap();
    let peer_text = peer.get().to_owned();
    let mut selected = record("selected");
    let raw_yaml = selected.definition_yaml.replace("default: untouched",
        "default: untouched\n    future_flag: [keep, 7]\n  - name: n\n    type: number\n    description: num\n    default: 42");
    let raw_yaml = raw_yaml.replace("{{steps.producer.rows[0].picked_id}}", "{{n}}");
    selected.definition_yaml = raw_yaml.clone();
    fs::write(
        &path,
        serde_json::to_vec(&[peer, to_raw(&selected).unwrap()]).unwrap(),
    )
    .unwrap();
    let store = FileWorkflowStore::open(&path).unwrap();
    let open = store.native_edit_open("selected").unwrap();
    assert!(open.editable_variable_metadata);
    let before = fs::read(&path).unwrap();
    let mut draft = open.draft.unwrap();
    draft.variables[0].description = "已保存的说明".into();
    draft.variables[1].required = true;
    let preview = store
        .native_edit_preview("selected", &open.revision, Input::Visual(draft.clone()))
        .unwrap();
    assert_eq!(preview.draft, Some(draft.clone()));
    assert_eq!(fs::read(&path).unwrap(), before);
    let mut expected = yaml(&raw_yaml).unwrap();
    expected["variables"][0]["description"] = string("已保存的说明");
    expected["variables"][1]["required"] = Value::Bool(true);
    assert_eq!(yaml(&preview.yaml).unwrap(), expected);
    for tamper in [
        preview.yaml.replace("default: 42", "default: 99"),
        preview.yaml.replace("future_flag:", "new_flag:"),
        preview.yaml.replace("name: n\n", "name: x\n"),
    ] {
        assert_ne!(tamper, preview.yaml);
        assert!(store
            .native_edit_save("selected", &open.revision, Input::Yaml(tamper))
            .is_err());
        assert_eq!(fs::read(&path).unwrap(), before);
    }
    let mut reordered = draft.clone();
    reordered.variables.swap(0, 1);
    assert!(store
        .native_edit_save("selected", &open.revision, Input::Visual(reordered))
        .is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    store
        .native_edit_save(
            "selected",
            &open.revision,
            Input::Yaml(preview.yaml.clone()),
        )
        .unwrap();
    let after = fs::read(&path).unwrap();
    let saved_records: Vec<Box<RawValue>> = serde_json::from_slice(&after).unwrap();
    assert_eq!(saved_records[0].get(), peer_text);
    assert_eq!(
        store.native_edit_save("selected", &open.revision, Input::Visual(draft.clone())),
        Err(Error::Changed)
    );
    assert_eq!(fs::read(&path).unwrap(), after);
    let fresh = FileWorkflowStore::open(&path)
        .unwrap()
        .native_edit_open("selected")
        .unwrap();
    assert_eq!(fresh.draft, Some(draft));
    assert_eq!(fresh.yaml, preview.yaml);
}

#[test]
fn saved_rename_is_single_unused_binding_only_without_changing_other_records_or_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEAF);
    let peer = to_raw(&record("neighbor")).unwrap();
    let peer_exact = peer.get().to_owned();
    let mut selected = record("selected");
    selected.definition_yaml = "id: selected
name: Same title
description: synthetic
version: '1'
variables:
  - {name: bound, type: number, description: used, default: 42}
  - {name: unused, type: string, default: '007', description: keep, required: false}
steps:
  - {type: query, id: read, sql: 'SELECT {{bound}} AS n'}
"
    .into();
    fs::write(
        &path,
        serde_json::to_vec(&[peer, to_raw(&selected).unwrap()]).unwrap(),
    )
    .unwrap();
    let store = FileWorkflowStore::open(&path).unwrap();
    let open = store.native_edit_open("selected").unwrap();
    let untouched = fs::read(&path).unwrap();
    let parsed = yaml(&selected.definition_yaml).unwrap();
    let projected = projection(&selected.definition_yaml, "selected").unwrap();
    assert!(validate(&projected).is_ok());
    assert!(validate_create_variables(&projected).is_ok());
    assert!(require_fields(&parsed, CREATE_FIELDS).is_ok());
    assert_eq!(unused_rename_slots(&parsed, &projected), vec![1]);
    assert_eq!(open.renamable_variable_rows, vec![1]);
    let old = open.draft.clone().unwrap();
    for (index, name) in [(0, "fresh"), (1, "bound"), (1, "current_time")] {
        let mut bad = old.clone();
        bad.variables[index].name = name.into();
        assert!(store
            .native_edit_save("selected", &open.revision, Input::Visual(bad))
            .is_err());
    }
    // Can't conceal a formerly used binding by rewriting its SQL too.
    let mut rewritten = old.clone();
    rewritten.variables[0].name = "fresh".into();
    rewritten.steps[0].sql = "SELECT {{fresh}}".into();
    assert!(store
        .native_edit_save("selected", &open.revision, Input::Visual(rewritten))
        .is_err());
    let mut rename = old;
    rename.variables[1].name = "fresh".into();
    let preview = store
        .native_edit_preview("selected", &open.revision, Input::Visual(rename.clone()))
        .unwrap();
    assert_eq!(fs::read(&path).unwrap(), untouched);
    let mut expected = yaml(&open.yaml).unwrap();
    expected["variables"][1]["name"] = string("fresh");
    assert_eq!(yaml(&preview.yaml).unwrap(), expected);
    let mut opaque = yaml(&open.yaml).unwrap();
    set(&mut opaque, "future_binding", string("unused")).unwrap();
    assert!(unused_rename_slots(&opaque, open.draft.as_ref().unwrap()).is_empty());
    let mut forged = expected.clone();
    forged["variables"][0]["default"] = Value::Number(99.into());
    assert!(store
        .native_edit_save(
            "selected",
            &open.revision,
            Input::Yaml(serde_yaml::to_string(&forged).unwrap())
        )
        .is_err());
    assert_eq!(fs::read(&path).unwrap(), untouched);
    store
        .native_edit_save(
            "selected",
            &open.revision,
            Input::Yaml(preview.yaml.clone()),
        )
        .unwrap();
    let after = fs::read(&path).unwrap();
    assert_eq!(
        store.native_edit_save("selected", &open.revision, Input::Visual(rename)),
        Err(Error::Changed)
    );
    assert_eq!(fs::read(&path).unwrap(), after);
    let records: Vec<Box<RawValue>> = serde_json::from_slice(&after).unwrap();
    assert_eq!(records[0].get(), peer_exact);
    let reopened = FileWorkflowStore::open(&path)
        .unwrap()
        .native_edit_open("selected")
        .unwrap();
    assert_eq!(yaml(&reopened.yaml).unwrap(), expected);
}

#[test]
fn saved_unused_removal_requires_exact_visual_save_and_preserves_survivors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEAF);
    let mut selected = record("selected");
    selected.definition_yaml = "id: selected
name: Same title
description: synthetic
version: '1'
variables:
  - {name: used, type: number, description: bound}
  - {name: keep, type: string, description: defaulted, default: '007'}
  - {name: drop, type: string, description: removable}
steps:
  - {type: query, id: read, sql: 'SELECT {{used}}'}
"
    .into();
    let peer = to_raw(&record("peer")).unwrap();
    let peer_exact = peer.get().to_owned();
    let before = serde_json::to_vec(&[peer, to_raw(&selected).unwrap()]).unwrap();
    fs::write(&path, &before).unwrap();
    let store = FileWorkflowStore::open(&path).unwrap();
    let open = store.native_edit_open("selected").unwrap();
    assert_eq!(open.removable_variable_rows, vec![2]);
    let draft = open.draft.unwrap();
    for other in [0, 1] {
        let mut invalid = draft.clone();
        invalid.variables.remove(other);
        assert!(store
            .native_edit_save("selected", &open.revision, Input::Visual(invalid))
            .is_err());
    }
    let mut valid = draft;
    valid.variables.remove(2);
    let mut changed = valid.clone();
    changed.steps[0].sql = "SELECT 1".into();
    assert!(store
        .native_edit_save("selected", &open.revision, Input::Visual(changed))
        .is_err());
    assert!(store
        .native_edit_preview("selected", &open.revision, Input::Visual(valid.clone()))
        .is_err());
    let mut expect = yaml(&open.yaml).unwrap();
    expect["variables"].as_sequence_mut().unwrap().remove(2);
    assert!(store
        .native_edit_save(
            "selected",
            &open.revision,
            Input::Yaml(serde_yaml::to_string(&expect).unwrap())
        )
        .is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    store
        .native_edit_save("selected", &open.revision, Input::Visual(valid.clone()))
        .unwrap();
    let after = fs::read(&path).unwrap();
    let rows: Vec<Box<RawValue>> = serde_json::from_slice(&after).unwrap();
    assert_eq!(rows[0].get(), peer_exact);
    assert_eq!(
        store.native_edit_save("selected", &open.revision, Input::Visual(valid)),
        Err(Error::Changed)
    );
    assert_eq!(fs::read(&path).unwrap(), after);
    let fresh = FileWorkflowStore::open(&path)
        .unwrap()
        .native_edit_open("selected")
        .unwrap();
    assert_eq!(yaml(&fresh.yaml).unwrap(), expect);
}

#[test]
fn saved_unused_type_change_requires_exact_visual_save_and_preserves_survivors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEAF);
    let mut selected = record("selected");
    selected.definition_yaml = "id: selected
name: Same title
description: synthetic
version: '1'
variables:
  - {name: used, type: number, description: bound}
  - {name: keep, type: string, description: defaulted, default: '007'}
  - {name: drop, type: string, description: removable}
steps:
  - {type: query, id: read, sql: 'SELECT {{used}}'}
"
    .into();
    let peer = to_raw(&record("peer")).unwrap();
    let peer_exact = peer.get().to_owned();
    let before = serde_json::to_vec(&[peer, to_raw(&selected).unwrap()]).unwrap();
    fs::write(&path, &before).unwrap();
    let store = FileWorkflowStore::open(&path).unwrap();
    let open = store.native_edit_open("selected").unwrap();
    assert_eq!(open.removable_variable_rows, vec![2]);
    let draft = open.draft.unwrap();
    for other in [0, 1] {
        let mut invalid = draft.clone();
        invalid.variables[other].kind = if other == 0 { "string" } else { "number" }.into();
        assert!(store
            .native_edit_save("selected", &open.revision, Input::Visual(invalid))
            .is_err());
    }
    let mut valid = draft;
    valid.variables[2].kind = "number".into();
    let mut invalid_kind = valid.clone();
    invalid_kind.variables[2].kind = "connection".into();
    assert!(store
        .native_edit_save("selected", &open.revision, Input::Visual(invalid_kind))
        .is_err());
    let mut changed = valid.clone();
    changed.steps[0].sql = "SELECT 1".into();
    assert!(store
        .native_edit_save("selected", &open.revision, Input::Visual(changed))
        .is_err());
    assert!(store
        .native_edit_preview("selected", &open.revision, Input::Visual(valid.clone()))
        .is_err());
    let mut expect = yaml(&open.yaml).unwrap();
    expect["variables"][2]["type"] = string("number");
    assert!(store
        .native_edit_save(
            "selected",
            &open.revision,
            Input::Yaml(serde_yaml::to_string(&expect).unwrap())
        )
        .is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    store
        .native_edit_save("selected", &open.revision, Input::Visual(valid.clone()))
        .unwrap();
    let after = fs::read(&path).unwrap();
    let rows: Vec<Box<RawValue>> = serde_json::from_slice(&after).unwrap();
    assert_eq!(rows[0].get(), peer_exact);
    assert_eq!(
        store.native_edit_save("selected", &open.revision, Input::Visual(valid)),
        Err(Error::Changed)
    );
    assert_eq!(fs::read(&path).unwrap(), after);
    let fresh = FileWorkflowStore::open(&path)
        .unwrap()
        .native_edit_open("selected")
        .unwrap();
    assert_eq!(yaml(&fresh.yaml).unwrap(), expect);
}

#[test]
fn saved_add_requires_exact_visual_save_and_never_captures_existing_binding() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEAF);
    let mut selected = record("selected");
    selected.definition_yaml = "id: selected
name: Same title
description: synthetic
version: '1'
variables:
  - {name: used, type: number, description: bound}
  - {name: keep, type: string, description: defaulted, default: '007'}
  - {name: drop, type: string, description: removable}
steps:
  - {type: query, id: read, sql: 'SELECT {{used}}'}
"
    .into();
    let peer = to_raw(&record("peer")).unwrap();
    let peer_exact = peer.get().to_owned();
    let before = serde_json::to_vec(&[peer, to_raw(&selected).unwrap()]).unwrap();
    fs::write(&path, &before).unwrap();
    let store = FileWorkflowStore::open(&path).unwrap();
    let open = store.native_edit_open("selected").unwrap();
    assert_eq!(open.removable_variable_rows, vec![2]);
    let draft = open.draft.unwrap();
    assert!(open.can_append_variable);
    let mut valid = draft;
    valid.variables.push(Variable {
        name: "added".into(),
        kind: "number".into(),
        description: "新数值".into(),
        required: true,
    });
    let mut invalid_kind = valid.clone();
    invalid_kind.variables[3].kind = "connection".into();
    assert!(store
        .native_edit_save("selected", &open.revision, Input::Visual(invalid_kind))
        .is_err());
    let mut duplicate = valid.clone();
    duplicate.variables[3].name = "USED".into();
    assert!(store
        .native_edit_save("selected", &open.revision, Input::Visual(duplicate))
        .is_err());
    let mut unresolved = valid.clone();
    unresolved.variables.pop();
    unresolved.steps[0].sql = "SELECT {{added}}".into();
    assert!(!can_append_variable(
        &yaml(&open.yaml).unwrap(),
        &unresolved
    ));
    let mut changed = valid.clone();
    changed.steps[0].sql = "SELECT 1".into();
    assert!(store
        .native_edit_save("selected", &open.revision, Input::Visual(changed))
        .is_err());
    assert!(store
        .native_edit_preview("selected", &open.revision, Input::Visual(valid.clone()))
        .is_err());
    let mut expect = yaml(&open.yaml).unwrap();
    expect["variables"].as_sequence_mut().unwrap().push(
        serde_yaml::from_str(
            "{name: added, type: number, description: 新数值, required: true}",
        )
        .unwrap(),
    );

    assert!(store
        .native_edit_save(
            "selected",
            &open.revision,
            Input::Yaml(serde_yaml::to_string(&expect).unwrap())
        )
        .is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
    store
        .native_edit_save("selected", &open.revision, Input::Visual(valid.clone()))
        .unwrap();
    let after = fs::read(&path).unwrap();
    let rows: Vec<Box<RawValue>> = serde_json::from_slice(&after).unwrap();
    assert_eq!(rows[0].get(), peer_exact);
    assert_eq!(
        store.native_edit_save("selected", &open.revision, Input::Visual(valid)),
        Err(Error::Changed)
    );
    assert_eq!(fs::read(&path).unwrap(), after);
    let fresh = FileWorkflowStore::open(&path)
        .unwrap()
        .native_edit_open("selected")
        .unwrap();
    assert_eq!(yaml(&fresh.yaml).unwrap(), expect);
}

#[test]
fn native_create_rejects_bad_variables_unresolved_templates_and_scope_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(LEAF);
    let store = FileWorkflowStore::open(&path).unwrap();
    let create = |draft| {
        store.native_create(CreateInput::Visual {
            id: "rejected".into(),
            draft,
        })
    };
    let mut duplicate = query_with_variables();
    duplicate.variables.push(duplicate.variables[0].clone());
    assert_eq!(create(duplicate), Err(Error::Invalid));
    for name in [
        "steps",
        "current_month",
        "current_date",
        "current_year",
        "current_time",
        "a.b",
        "1name",
        " ",
    ] {
        let mut draft = query_with_variables();
        draft.variables[0].name = name.into();
        draft.steps[1].sql = "SELECT 1".into();
        assert_eq!(create(draft), Err(Error::Invalid), "{name:?}");
    }
    let mut unsupported_kind = query_with_variables();
    unsupported_kind.variables[1].kind = "connection".into();
    assert_eq!(create(unsupported_kind), Err(Error::Unsupported));

    for (sql, expected) in [
        ("SELECT {{not_declared}}", Error::Unsupported),
        ("SELECT {{customer}}", Error::Invalid),
        ("SELECT column{{min_id}}", Error::Invalid),
        ("SELECT \"{{min_id}}\"", Error::Invalid),
        ("SELECT 1 -- {{min_id}}", Error::Invalid),
        ("SELECT {{min_id", Error::Dependency),
        ("SELECT {{steps.upstream..value}}", Error::Invalid),
    ] {
        let mut draft = query_with_variables();
        draft.steps[1].sql = sql.into();
        assert_eq!(create(draft), Err(expected), "{sql}");
    }

    let mut remove_in_use = query_with_variables();
    remove_in_use.variables.pop();
    assert_eq!(create(remove_in_use), Err(Error::Unsupported));
    let mut dynamic_connection = query_with_variables();
    dynamic_connection.connection = Some("{{customer}}".into());
    assert_eq!(create(dynamic_connection), Err(Error::Invalid));
    let mut dynamic_database = query_with_variables();
    dynamic_database.steps[0].database = Some("{{customer}}".into());
    assert_eq!(create(dynamic_database), Err(Error::Invalid));
    let mut scheduled = query_with_variables();
    scheduled.schedule_enabled = true;
    assert_eq!(create(scheduled), Err(Error::Unsupported));

    let sample_yaml = "id: rejected
name: New
description: test
steps: [{id: query, type: query, sql: SELECT 1}]
variables:
  - name: min_id
    type: number
    description: Minimum ID
";
    for field in [
        "    default: 42\n",
        "    default: null\n",
        "    kind: number\n",
        "    binding: profile-a\n",
    ] {
        assert_eq!(
            store.native_create(CreateInput::Yaml(format!("{sample_yaml}{field}"))),
            Err(Error::Unsupported)
        );
    }
    assert_eq!(
        store.native_create(CreateInput::Yaml(format!(
            "{sample_yaml}    required: null\n"
        ))),
        Err(Error::Invalid)
    );
    assert_eq!(
        store.native_create(CreateInput::Yaml(
            sample_yaml.replace("type: query", "type: command")
        )),
        Err(Error::Unsupported),
    );
    assert!(!path.exists());
}
