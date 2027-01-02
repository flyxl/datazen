use super::LiveSession;
use datazen_driver_api::{validate_schema_target, SchemaScope};
use datazen_ui_api::native_query_tool_metadata::{
    Column, ReadData, ReadError, ReadKind, ReadRequest,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[path = "live_query_tool_metadata/projection.rs"]
mod projection;
use projection::{catalog_rows, verify_column_identity};

fn permits(session: &LiveSession, request: &ReadRequest) -> bool {
    session.is_open()
        && session.kv_epoch.is_none()
        && session.generation == request.live_generation
        && session.connection.as_deref() == Some(request.target.connection_id.as_str())
        && (session.database.as_deref() == Some(request.target.database.as_str())
            || session.allows_query_database(&request.target))
        && !request.target.database.is_empty()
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
    let editor = driver.query_editor().ok_or(ReadError::Unavailable)?;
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
        match &request.kind {
            ReadKind::Catalog => catalog_rows(catalog, database).map(ReadData::Catalog),
            ReadKind::Columns(relation) => {
                verify_column_identity(&catalog, database, relation)?;
                drop(catalog);
                if !(editor.accepts_column_target)(relation.schema.as_deref(), &relation.name) {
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

#[cfg(test)]
#[path = "live_query_tool_metadata/tests.rs"]
mod tests;
