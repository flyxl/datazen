use super::{catalog_rows, verify_column_identity};
use datazen_driver_api::{TableInfo, TableType};
use datazen_ui_api::native_query_tool_metadata::{QualifiedRelation, ReadError, RelationKind};
use std::collections::BTreeMap;

type ExactRows = BTreeMap<(Option<String>, String), QualifiedRelation>;
fn table(schema: Option<&str>, name: &str, kind: TableType, row_count: Option<i64>) -> TableInfo {
    TableInfo {
        name: name.into(),
        schema: schema.map(str::to_owned),
        table_type: kind,
        row_count,
    }
}

fn qualified(schema: Option<&str>, name: &str, kind: RelationKind) -> QualifiedRelation {
    QualifiedRelation {
        database: "db".into(),
        schema: schema.map(str::to_owned),
        name: name.into(),
        kind,
    }
}

fn old_relation_reference(table: TableInfo, database: &str) -> Option<QualifiedRelation> {
    if table.name.is_empty() {
        return None;
    }
    let kind = match table.table_type {
        TableType::Table => RelationKind::Table,
        TableType::View => RelationKind::View,
        TableType::MaterializedView => RelationKind::MaterializedView,
        TableType::SystemTable => RelationKind::SystemTable,
    };
    Some(QualifiedRelation {
        database: database.to_owned(),
        schema: table.schema,
        name: table.name,
        kind,
    })
}

fn old_projection_reference(
    catalog: Vec<TableInfo>,
    database: &str,
) -> Result<ExactRows, ReadError> {
    let mut exact = BTreeMap::new();
    for relation in catalog
        .into_iter()
        .filter_map(|table| old_relation_reference(table, database))
    {
        let key = (relation.schema.clone(), relation.name.clone());
        if let Some(prior) = exact.insert(key, relation.clone()) {
            if prior != relation {
                return Err(ReadError::AmbiguousRelation);
            }
        }
    }
    Ok(exact)
}

fn old_column_identity_reference(
    catalog: Vec<TableInfo>,
    relation: &QualifiedRelation,
) -> Result<(), ReadError> {
    let exact = old_projection_reference(catalog, "db")?;
    let key = (relation.schema.clone(), relation.name.clone());
    if exact.get(&key) != Some(relation) {
        return Err(ReadError::UnknownRelation);
    }
    Ok(())
}

fn unsorted_repeated_rows() -> Vec<TableInfo> {
    vec![
        table(Some("public"), "z", TableType::Table, Some(19)),
        table(None, "bar", TableType::Table, None),
        table(Some("archive"), "same", TableType::View, None),
        table(Some("public"), "same", TableType::MaterializedView, None),
        table(Some("public"), "z", TableType::Table, Some(42)),
        table(Some("public"), "", TableType::View, None),
        table(Some(""), "bar", TableType::SystemTable, None),
    ]
}

fn assert_catalog(rows: Vec<TableInfo>, expected: Result<Vec<QualifiedRelation>, ReadError>) {
    assert_eq!(
        old_projection_reference(rows.clone(), "db")
            .map(|exact| exact.into_values().collect::<Vec<_>>()),
        expected,
    );
    assert_eq!(catalog_rows(rows, "db"), expected);
}

fn assert_identity(
    rows: &[TableInfo],
    relation: &QualifiedRelation,
    expected: Result<(), ReadError>,
) {
    assert_eq!(
        old_column_identity_reference(rows.to_vec(), relation),
        expected
    );
    assert_eq!(verify_column_identity(rows, "db", relation), expected);
}

#[test]
fn old_projection_reference_keeps_sort_literal_namespace_and_same_kind_duplicates() {
    let expected = vec![
        qualified(None, "bar", RelationKind::Table),
        qualified(Some(""), "bar", RelationKind::SystemTable),
        qualified(Some("archive"), "same", RelationKind::View),
        qualified(Some("public"), "same", RelationKind::MaterializedView),
        qualified(Some("public"), "z", RelationKind::Table),
    ];
    let rows = unsorted_repeated_rows();
    assert_catalog(rows.clone(), Ok(expected.clone()));
    assert_catalog(rows.into_iter().rev().collect(), Ok(expected));
}

#[test]
fn old_column_identity_reference_needs_kind_schema_name_and_database() {
    let rows = unsorted_repeated_rows();
    let target = qualified(Some("public"), "same", RelationKind::MaterializedView);
    assert_identity(&rows, &target, Ok(()));
    for wrong in [
        QualifiedRelation {
            kind: RelationKind::Table,
            ..target.clone()
        },
        QualifiedRelation {
            schema: None,
            ..target.clone()
        },
        QualifiedRelation {
            name: "missing".into(),
            ..target.clone()
        },
        QualifiedRelation {
            database: "other".into(),
            ..target.clone()
        },
    ] {
        assert_identity(&rows, &wrong, Err(ReadError::UnknownRelation));
    }
    assert_identity(&rows, &qualified(None, "bar", RelationKind::Table), Ok(()));
    assert_identity(
        &rows,
        &qualified(Some(""), "bar", RelationKind::SystemTable),
        Ok(()),
    );
}

#[test]
fn old_projection_reference_fails_whole_schema_on_conflict_even_for_unrelated_column_target() {
    let mut rows = unsorted_repeated_rows();
    rows.push(table(Some("public"), "z", TableType::View, Some(42)));
    assert_catalog(rows.clone(), Err(ReadError::AmbiguousRelation));
    assert_catalog(
        rows.iter().rev().cloned().collect(),
        Err(ReadError::AmbiguousRelation),
    );
    for name in ["same", "missing"] {
        let target = qualified(Some("public"), name, RelationKind::MaterializedView);
        assert_identity(&rows, &target, Err(ReadError::AmbiguousRelation));
    }
}

#[test]
fn two_hundred_catalog_rows_match_frozen_reference_for_owned_and_borrowed_projection() {
    let rows = (0..200)
        .rev()
        .map(|i| {
            let schema = if i < 100 { "α" } else { "β" };
            let name = format!("t.{:03}\"", i % 100);
            let kind = match i % 4 {
                0 => TableType::Table,
                1 => TableType::View,
                2 => TableType::MaterializedView,
                _ => TableType::SystemTable,
            };
            table(Some(schema), &name, kind, Some(i))
        })
        .collect::<Vec<_>>();
    let expected = old_projection_reference(rows.clone(), "db")
        .unwrap()
        .into_values()
        .collect::<Vec<_>>();
    assert_eq!(expected.len(), 200);
    assert_catalog(rows.clone(), Ok(expected.clone()));
    for relation in &expected {
        assert_identity(&rows, relation, Ok(()));
    }
    assert_catalog(rows.into_iter().rev().collect(), Ok(expected));
}
