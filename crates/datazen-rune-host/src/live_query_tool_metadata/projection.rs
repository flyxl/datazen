use datazen_driver_api::{TableInfo, TableType};
use datazen_ui_api::native_query_tool_metadata::{QualifiedRelation, ReadError, RelationKind};
use std::collections::BTreeMap;

fn relation_kind(kind: &TableType) -> RelationKind {
    match kind {
        TableType::Table => RelationKind::Table,
        TableType::View => RelationKind::View,
        TableType::MaterializedView => RelationKind::MaterializedView,
        TableType::SystemTable => RelationKind::SystemTable,
    }
}

fn insert_kind<K: Ord>(
    exact: &mut BTreeMap<K, RelationKind>,
    key: K,
    kind: RelationKind,
) -> Result<(), ReadError> {
    if exact.insert(key, kind).is_some_and(|prior| prior != kind) {
        return Err(ReadError::AmbiguousRelation);
    }
    Ok(())
}

pub(super) fn catalog_rows(
    catalog: Vec<TableInfo>,
    database: &str,
) -> Result<Vec<QualifiedRelation>, ReadError> {
    let mut exact = BTreeMap::new();
    for table in catalog.into_iter().filter(|table| !table.name.is_empty()) {
        insert_kind(
            &mut exact,
            (table.schema, table.name),
            relation_kind(&table.table_type),
        )?;
    }
    Ok(exact
        .into_iter()
        .map(|((schema, name), kind)| QualifiedRelation {
            database: database.to_owned(),
            schema,
            name,
            kind,
        })
        .collect())
}

pub(super) fn verify_column_identity(
    catalog: &[TableInfo],
    database: &str,
    relation: &QualifiedRelation,
) -> Result<(), ReadError> {
    let mut exact = BTreeMap::new();
    for table in catalog.iter().filter(|table| !table.name.is_empty()) {
        insert_kind(
            &mut exact,
            (table.schema.as_deref(), table.name.as_str()),
            relation_kind(&table.table_type),
        )?;
    }
    let key = (relation.schema.as_deref(), relation.name.as_str());
    if relation.database != database || exact.get(&key) != Some(&relation.kind) {
        return Err(ReadError::UnknownRelation);
    }
    Ok(())
}
