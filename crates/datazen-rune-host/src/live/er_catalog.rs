//! Metadata-only scoped ER worker, deliberately separate from the richer
//! Structure cache and the Query Builder's metadata contract.
use super::{navigator_objects, LiveSession};
use datazen_ui_api::native_er_catalog::{Column, Error, ForeignKey, Identity, Request, Table};
use std::{
    collections::BTreeSet,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_TABLES: usize = 512;

fn scope(live: &LiveSession, request: &Request) -> Option<Option<String>> {
    if !live.is_open()
        || live.kv_epoch.is_some()
        || request.database.is_empty()
        || navigator_objects::attachment(live).as_ref() != Some(&request.attachment)
        || (live.database.as_deref() != Some(request.database.as_str())
            && !request
                .attachment
                .object_databases
                .contains(&request.database))
        || request.tables.len() > MAX_TABLES
    {
        return None;
    }
    live.table_targets
        .er_schema(&request.database, &request.display_schema, &request.tables)
}

fn identity(value: datazen_driver_api::ErRelationIdentity) -> Identity {
    Identity {
        database: value.database,
        schema: value.schema,
        table: value.table,
    }
}

/// The caller holds the live session for the entire projection. Validate
/// the complete attachment once, then retain the existing bound-table,
/// physical-namespace, and non-view checks for every requested identity.
pub(super) fn table_targets(
    live: &LiveSession,
    attachment: &datazen_ui_api::native_navigator_objects::Attachment,
    database: &str,
    display_schema: &str,
    relations: &[&Identity],
) -> Option<Vec<Option<datazen_ui_api::NativeStructureTarget>>> {
    if relations.len() > MAX_TABLES
        || navigator_objects::attachment(live).as_ref() != Some(attachment)
    {
        return None;
    }
    Some(
        relations
            .iter()
            .map(|relation| {
                if relation.database != database {
                    return None;
                }
                let bound = datazen_ui_api::NativeStructureTarget {
                    connection: attachment.connection.clone(),
                    session: attachment.generation,
                    database: database.into(),
                    schema: display_schema.into(),
                    table: relation.table.clone(),
                };
                let exact = super::bound_structure::resolve(&bound, live)?;
                (!super::bound_structure::is_view(&bound, live) && exact.schema == relation.schema)
                    .then_some(bound)
            })
            .collect(),
    )
}

pub(super) async fn read(
    live: &Mutex<LiveSession>,
    request: &Request,
    queued_at: Instant,
) -> Result<Vec<Table>, Error> {
    let (driver, handle, schema) = {
        let live = live.lock().map_err(|_| Error::Unavailable)?;
        let schema = scope(&live, request).ok_or(Error::Stale)?;
        (
            live.driver.clone().ok_or(Error::Stale)?,
            live.handle.clone().ok_or(Error::Stale)?,
            schema,
        )
    };
    let read_started = Instant::now();
    let tables = tokio::time::timeout(
        Duration::from_secs(8),
        driver.read_er_catalog(
            &handle,
            &request.database,
            schema.as_deref(),
            &request.tables,
        ),
    )
    .await
    .map_err(|_| Error::Unavailable)?;
    let tables = match tables {
        Ok(tables) => tables,
        Err(datazen_driver_api::DriverError::Unsupported(_)) => {
            let live = live.lock().map_err(|_| Error::Unavailable)?;
            return Err(
                if scope(&live, request).as_ref() == Some(&schema)
                    && live
                        .driver
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &driver))
                {
                    Error::Unsupported
                } else {
                    Error::Stale
                },
            );
        }
        Err(_) => return Err(Error::Unavailable),
    };
    let read_ended = Instant::now();
    let expected: BTreeSet<_> = request.tables.iter().map(String::as_str).collect();
    let actual: BTreeSet<_> = tables
        .iter()
        .map(|table| table.relation.table.as_str())
        .collect();
    if actual != expected
        || tables.len() != expected.len()
        || tables.iter().any(|table| {
            table.relation.database != request.database || table.relation.schema != schema
        })
    {
        return Err(Error::Unavailable);
    }
    let projected = tables
        .into_iter()
        .map(|table| Table {
            prediction: match table.prediction {
                datazen_driver_api::ErPredictionMetadata::Unsupported => {
                    datazen_ui_api::native_er_catalog::PredictionMetadata::Unsupported
                }
                datazen_driver_api::ErPredictionMetadata::Incomplete => {
                    datazen_ui_api::native_er_catalog::PredictionMetadata::Incomplete
                }
                datazen_driver_api::ErPredictionMetadata::Complete { indexes } => {
                    datazen_ui_api::native_er_catalog::PredictionMetadata::Complete {
                        nullable: table
                            .columns
                            .iter()
                            .map(|col| (col.name.clone(), col.nullable))
                            .collect(),
                        indexes: indexes
                            .into_iter()
                            .map(|i| datazen_ui_api::native_er_catalog::PredictionIndex {
                                name: i.name,
                                unique: i.unique,
                                columns: i.columns,
                            })
                            .collect(),
                    }
                }
            },
            relation: identity(table.relation),
            columns: table
                .columns
                .into_iter()
                .map(|col| Column {
                    name: col.name,
                    sql_type: col.data_type,
                })
                .collect(),
            primary_keys: table.primary_keys,
            foreign_keys: table
                .foreign_keys
                .into_iter()
                .map(|fk| ForeignKey {
                    target: identity(fk.target),
                    columns: fk.columns,
                    target_columns: fk.target_columns,
                })
                .collect(),
        })
        .collect();
    {
        let live = live.lock().map_err(|_| Error::Unavailable)?;
        if scope(&live, request).as_ref() != Some(&schema)
            || !live
                .driver
                .as_ref()
                .is_some_and(|current| Arc::ptr_eq(current, &driver))
        {
            return Err(Error::Stale);
        }
    }
    if std::env::var_os("DATAZEN_ER_TIMING").as_deref() == Some(std::ffi::OsStr::new("1")) {
        use std::io::Write;
        let wall_us = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .ok()
            .map(|d| d.as_micros());
        let epoch = request.epoch;
        let tables = request.tables.len();
        let queue_us = read_started.duration_since(queued_at).as_micros();
        let read_us = read_ended.duration_since(read_started).as_micros();
        let project_us = read_ended.elapsed().as_micros();
        let mut stderr = std::io::stderr().lock();
        let prefix = format!(
            "datazen-er-timing phase=host_ready epoch={epoch} tables={tables} queue_us={queue_us} read_us={read_us} project_us={project_us}"
        );
        let _ = match wall_us {
            Some(wall_us) => writeln!(stderr, "{prefix} wall_us={wall_us}"),
            None => writeln!(stderr, "{prefix}"),
        };
    }
    Ok(projected)
}
