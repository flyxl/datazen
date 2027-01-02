use super::*;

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
    for row in &rows {
        assert_eq!(
            exact_relation(row.clone(), "db"),
            old_relation_reference(row.clone(), "db"),
        );
    }
    assert_eq!(
        old_projection_reference(rows.clone(), "db")
            .unwrap()
            .into_values()
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(
        old_projection_reference(rows.into_iter().rev().collect(), "db")
            .unwrap()
            .into_values()
            .collect::<Vec<_>>(),
        expected
    );
}

#[test]
fn old_column_identity_reference_needs_kind_schema_name_and_database() {
    let rows = unsorted_repeated_rows();
    let target = qualified(Some("public"), "same", RelationKind::MaterializedView);
    assert_eq!(old_column_identity_reference(rows.clone(), &target), Ok(()));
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
        assert_eq!(
            old_column_identity_reference(rows.clone(), &wrong),
            Err(ReadError::UnknownRelation)
        );
    }
    assert_eq!(
        old_column_identity_reference(rows.clone(), &qualified(None, "bar", RelationKind::Table)),
        Ok(())
    );
    assert_eq!(
        old_column_identity_reference(rows, &qualified(Some(""), "bar", RelationKind::SystemTable)),
        Ok(())
    );
}

#[test]
fn old_projection_reference_fails_whole_schema_on_conflict_even_for_unrelated_column_target() {
    let mut rows = unsorted_repeated_rows();
    rows.push(table(Some("public"), "z", TableType::View, Some(42)));
    assert_eq!(
        old_projection_reference(rows.clone(), "db"),
        Err(ReadError::AmbiguousRelation)
    );
    assert_eq!(
        old_projection_reference(rows.iter().rev().cloned().collect(), "db"),
        Err(ReadError::AmbiguousRelation)
    );
    for name in ["same", "missing"] {
        let target = qualified(Some("public"), name, RelationKind::MaterializedView);
        assert_eq!(
            old_column_identity_reference(rows.clone(), &target),
            Err(ReadError::AmbiguousRelation)
        );
    }
}
