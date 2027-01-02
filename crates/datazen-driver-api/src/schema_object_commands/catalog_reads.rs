//! Typed catalog reads shared by the authorized Core use cases and the dynamic commands.
use super::{parse_object_list, query_in_target_database};
use crate::{ConnectionHandle, DatabaseDriver, DatabaseObject, DriverError, ObjectKind};

pub(super) fn invalid_list_schema() -> DriverError {
    DriverError::InvalidConfig("schema must be a non-empty string or null".into())
}

/// Read the same schema-object catalog as `list_objects` without a wire round trip.
/// The dialect provider owns the SQL. A missing provider exposes an empty catalog.
/// A supplied schema is matched exactly; whitespace-only schemas are invalid.
pub async fn list_schema_objects<D: DatabaseDriver + ?Sized>(
    driver: &D,
    db_type: &str,
    handle: &ConnectionHandle,
    kind: ObjectKind,
    database: Option<&str>,
    schema: Option<&str>,
) -> Result<Vec<DatabaseObject>, DriverError> {
    if schema.is_some_and(|schema| schema.trim().is_empty()) {
        return Err(invalid_list_schema());
    }
    let Some(sql) = driver
        .schema_object_sql()
        .and_then(|provider| provider.list_objects_sql_for_database(kind, database))
    else {
        return Ok(Vec::new());
    };
    let result = query_in_target_database(driver, db_type, handle, &sql, database).await?;
    let mut objects = parse_object_list(&result, kind.as_str())?;
    if let Some(schema) = schema {
        objects.retain(|object| object.schema.as_deref() == Some(schema));
    }
    Ok(objects)
}
