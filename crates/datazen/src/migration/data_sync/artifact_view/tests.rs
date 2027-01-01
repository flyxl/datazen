use super::*;
use crate::migration::data_sync::{
    job::artifact::{ColumnMeta, RelationIdentity},
    ChangeOperation, Endpoint, SyncSourceFilter, TableMapping,
};
use datazen_driver_api::Value;

fn relation(database: &str, schema: Option<&str>, table: &str) -> RelationIdentity {
    RelationIdentity {
        database: database.into(),
        schema: schema.map(str::to_owned),
        table: table.into(),
    }
}

fn block(relation: &RelationIdentity, key: i64) -> ChangeBlock {
    ChangeBlock {
        relation: relation.clone(),
        operation: ChangeOperation::Update,
        key: vec![Value::Integer(key)],
        before: Some(vec![Some(Value::Integer(key)), None]),
        after: Some(vec![
            Some(Value::Integer(key)),
            Some(Value::Bytes(vec![1, 2, 3])),
        ]),
        column_names: vec!["id".into(), "payload".into()],
        pk_columns: vec!["id".into()],
        changed_columns: vec!["payload".into()],
        source_table: "original-block-source".into(),
    }
}

fn meta(relation: &RelationIdentity, unchanged: usize) -> TableMeta {
    TableMeta {
        relation: relation.clone(),
        columns: vec![
            ColumnMeta {
                name: "id".into(),
                data_type: "BIGINT".into(),
            },
            ColumnMeta {
                name: "payload".into(),
                data_type: "BLOB".into(),
            },
        ],
        pk_columns: vec!["id".into()],
        unchanged_count: unchanged,
        source_filter: Some(SyncSourceFilter(serde_json::json!({"filters": []}))),
    }
}

fn artifact() -> ChangeSetArtifact {
    let a = relation("db", Some("schema-a"), "same");
    let b = relation("db", Some("schema-b"), "same");
    let c = relation("db-other", Some("schema-a"), "same");
    let unmapped = relation("db", None, "unmapped");
    let missing = relation("other", Some("ignored"), "ignored");
    let key = 9_007_199_254_740_993;
    ChangeSetArtifact {
        plan_id: "artifact".into(),
        source: Endpoint::new("source", "src", None),
        target: Endpoint::new("target", "dst", None),
        family: "fixture".into(),
        // Old projection deliberately selects the first mapping by target
        // name; duplicate names cannot turn that into a last-wins map.
        mappings: vec![
            TableMapping::mapped("first", "same"),
            TableMapping::mapped("later", "same"),
        ],
        blocks: vec![
            block(&a, key),
            block(&missing, key + 1),
            block(&b, key + 2),
            block(&a, key + 3),
            block(&c, key + 4),
            block(&b, key + 5),
        ],
        table_meta: vec![
            meta(&b, 1),
            meta(&a, 2),
            meta(&c, 3),
            meta(&unmapped, 4),
            meta(&a, 5),
        ],
        structure_fingerprint: "structure".into(),
        digest: "unchanged".into(),
        created_at: "2027-01-01T00:00:00Z".into(),
    }
}

#[test]
fn artifact_projection_keeps_exact_namespace_order_metadata_and_duplicate_mapping_rules() {
    let artifact = artifact();
    let result = comparison_from_artifact(&artifact);
    let key = 9_007_199_254_740_993;
    let indices: [&[usize]; 5] = [&[2, 5], &[0, 3], &[4], &[], &[0, 3]];
    assert_eq!(result.tables.len(), indices.len());
    for (index, (table, rows)) in result.tables.iter().zip(indices).enumerate() {
        let meta = &artifact.table_meta[index];
        assert_eq!(
            table.source_table,
            if index == 3 { "unmapped" } else { "first" }
        );
        assert_eq!(table.target_table, meta.relation.table);
        assert_eq!(table.unchanged_count, index + 1);
        assert_eq!(table.columns, ["id", "payload"]);
        assert_eq!(table.column_types, ["BIGINT", "BLOB"]);
        assert_eq!(table.primary_keys, ["id"]);
        assert_eq!(table.source_filter, meta.source_filter);
        assert_eq!(table.rows.len(), rows.len());
        for (projected, original) in table.rows.iter().zip(rows) {
            let block = &artifact.blocks[*original];
            assert_eq!(projected.key, vec![Value::Integer(key + *original as i64)]);
            assert_eq!(projected.operation, block.operation);
            assert_eq!(projected.source_row, block.after);
            assert_eq!(projected.target_row, block.before);
            assert_eq!(projected.changed_columns, block.changed_columns);
            assert!(projected.selected);
        }
    }
    let mut no_catalog = artifact;
    no_catalog.table_meta.clear();
    assert!(comparison_from_artifact(&no_catalog).tables.is_empty());
}
