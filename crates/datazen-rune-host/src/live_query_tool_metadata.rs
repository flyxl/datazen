//! Live, worker-only reads for the neutral query workspace provider.
use super::LiveSession;
use datazen_driver_api::{validate_schema_target, SchemaScope, TableInfo, TableType};
use datazen_ui_api::native_query_tool_metadata::{
    Column, QualifiedRelation, ReadData, ReadError, ReadKind, ReadRequest, RelationKind,
};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub(super) fn supports(engine: &str) -> bool {
    matches!(engine, "postgresql" | "sqlite")
}

fn permits(session: &LiveSession, request: &ReadRequest) -> bool {
    session.is_open()
        && session.kv.is_none()
        && session.generation == request.live_generation
        && session.connection.as_deref() == Some(request.target.connection_id.as_str())
        && (session.database.as_deref() == Some(request.target.database.as_str())
            || session.allows_query_database(&request.target))
        && !request.target.database.is_empty()
}

fn exact_relation(table: TableInfo, database: &str) -> Option<QualifiedRelation> {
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

pub(super) async fn read(
    session: &Arc<Mutex<LiveSession>>,
    request: &ReadRequest,
) -> Result<ReadData, ReadError> {
    let (driver, handle) = {
        let current = session.lock().map_err(|_| ReadError::Unavailable)?;
        if !permits(&current, request) {
            return Err(ReadError::StaleSession);
        }
        (
            current.driver.clone().ok_or(ReadError::StaleSession)?,
            current.handle.clone().ok_or(ReadError::StaleSession)?,
        )
    };
    let engine = driver.driver_type();
    if !supports(&engine) {
        return Err(ReadError::Unavailable);
    }
    let database = &request.target.database;
    let result = tokio::time::timeout(Duration::from_secs(8), async {
        let schema = match &request.kind {
            ReadKind::Catalog => None,
            ReadKind::Columns(relation) => {
                let schema = relation.schema.as_deref();
                if &relation.database != database
                    || relation.name.is_empty()
                    || validate_schema_target(
                        driver.as_ref(),
                        database,
                        schema,
                        SchemaScope::ExactSchema,
                    )
                    .is_err()
                {
                    return Err(ReadError::UnknownRelation);
                }
                schema
            }
        };
        let catalog = driver
            .get_tables(&handle, database, schema)
            .await
            .map_err(|_| ReadError::Unavailable)?;
        let mut exact = BTreeMap::new();
        for relation in catalog
            .into_iter()
            .filter_map(|table| exact_relation(table, database))
        {
            let key = (relation.schema.clone(), relation.name.clone());
            if let Some(prior) = exact.insert(key, relation.clone()) {
                if prior != relation {
                    return Err(ReadError::AmbiguousRelation);
                }
            }
        }
        match &request.kind {
            ReadKind::Catalog => Ok(ReadData::Catalog(exact.into_values().collect())),
            ReadKind::Columns(relation) => {
                let key = (relation.schema.clone(), relation.name.clone());
                if exact.get(&key) != Some(relation) {
                    return Err(ReadError::UnknownRelation);
                }
                // PostgreSQL's existing get_columns takes a compatibility
                // table reference, not an opaque raw name. Reject inputs it
                // would reinterpret rather than returning a different object.
                if engine == "postgresql"
                    && (relation.name.contains('.')
                        || relation
                            .schema
                            .as_deref()
                            .is_none_or(|schema| schema.trim() != schema))
                {
                    return Err(ReadError::UnsupportedIdentity);
                }
                let (columns, primary_key) = driver
                    .get_columns(
                        &handle,
                        &relation.name,
                        database,
                        relation.schema.as_deref(),
                    )
                    .await
                    .map_err(|_| ReadError::Unavailable)?;
                if columns.is_empty() {
                    return Err(ReadError::UnknownRelation);
                }
                Ok(ReadData::Columns {
                    relation: relation.clone(),
                    columns: columns
                        .into_iter()
                        .map(|column| Column {
                            name: column.name,
                            data_type: column.data_type,
                            nullable: column.nullable,
                        })
                        .collect(),
                    primary_key,
                })
            }
        }
    })
    .await
    .map_err(|_| ReadError::TimedOut)?;
    let current = session.lock().map_err(|_| ReadError::Unavailable)?;
    if !permits(&current, request) {
        return Err(ReadError::StaleSession);
    }
    result
}
