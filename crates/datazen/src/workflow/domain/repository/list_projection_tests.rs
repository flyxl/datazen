use super::{decode_definition, into_list_item, list_item_for};

#[test]
fn owned_inventory_projection_preserves_wire_and_moves_each_allocation() {
    let definition = decode_definition(
        r#"
id: fixture
name: 独立工作流
description: 未转换
steps: []
variables:
  - name: options
    type: string
    description: 精确结构
    required: true
    default: {values: ['原始', 9223372036854775807, null]}
schedule: {enabled: true, interval_secs: 60}
"#,
    )
    .unwrap();
    let expected_wire = serde_json::to_vec(&list_item_for(&definition)).unwrap();
    let id = definition.id.as_ptr();
    let name = definition.name.as_ptr();
    let description = definition.description.as_ptr();
    let variables = definition.variables.as_ptr();
    let values = definition.variables[0].default.as_ref().unwrap()["values"]
        .as_array()
        .unwrap()
        .as_ptr();

    let projection = into_list_item(definition);
    assert_eq!(projection.id.as_ptr(), id);
    assert_eq!(projection.name.as_ptr(), name);
    assert_eq!(projection.description.as_ptr(), description);
    assert_eq!(projection.variables.as_ptr(), variables);
    let defaults = projection.variables[0].default.as_ref().unwrap();
    assert_eq!(defaults["values"].as_array().unwrap().as_ptr(), values);
    assert_eq!(defaults["values"][1].as_i64(), Some(i64::MAX));
    assert!(defaults["values"][2].is_null());
    assert!(projection.scheduled);
    assert_eq!(serde_json::to_vec(&projection).unwrap(), expected_wire);
}
