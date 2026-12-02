//! Metadata-only scoped ER worker, deliberately separate from the richer
//! Structure cache and the Query Builder's metadata contract.
use super::{LiveSession, live_table_targets, navigator_objects};
use datazen_ui_api::{native_batch_export::Relation, native_er_catalog::{Column, Error, ForeignKey, Request, Table}};
use std::{collections::BTreeSet, sync::{Arc, Mutex}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

pub(super) fn supports(live: &LiveSession) -> bool {
    live.is_open() && live.kv.is_none()
        && live.driver.as_ref().is_some_and(|driver| driver.driver_type() == "sqlite")
}

fn owns(live: &LiveSession, request: &Request) -> bool {
    if !supports(live) || request.database != request.display_schema
        || request.database.is_empty()
        || navigator_objects::attachment(live).as_ref() != Some(&request.attachment)
        || (live.database.as_deref() != Some(request.database.as_str())
            && !request.attachment.object_databases.contains(&request.database))
        || request.tables.len() > 512
    {
        return false;
    }
    let expected: BTreeSet<_> = request.tables.iter().map(String::as_str).collect();
    expected.len() == request.tables.len()
        && live.table_targets.sqlite_er_tables(&request.database, &request.display_schema).as_ref() == Some(&expected)
        && request.tables.iter().all(|name| {
            live.table_targets.export_relation(&request.database, &Relation {
                schema: request.display_schema.clone(), name: name.clone(),
            }).is_some_and(|relation: &live_table_targets::ExportRelation|
                !relation.is_view && relation.physical_schema.is_none())
        })
}

pub(super) async fn read(
    live: &Mutex<LiveSession>, request: &Request, queued_at: Instant,
) -> Result<Vec<Table>, Error> {
    let (driver, handle) = {
        let live = live.lock().map_err(|_| Error::Unavailable)?;
        if !owns(&live, request) { return Err(Error::Stale); }
        (live.driver.clone().ok_or(Error::Stale)?, live.handle.clone().ok_or(Error::Stale)?)
    };
    let read_started = Instant::now();
    let tables = tokio::time::timeout(Duration::from_secs(8),
        driver.read_er_catalog(&handle, &request.database, None, &request.tables))
        .await.map_err(|_| Error::Unavailable)?.map_err(|_| Error::Unavailable)?;
    let read_ended = Instant::now();
    let expected: BTreeSet<_> = request.tables.iter().map(String::as_str).collect();
    let actual: BTreeSet<_> = tables.iter().map(|table| table.table_name.as_str()).collect();
    if actual != expected || tables.len() != expected.len() { return Err(Error::Unavailable); }
    let projected = tables.into_iter().map(|table| Table {
        name: table.table_name,
        columns: table.columns.into_iter().map(|col| Column { name: col.name, sql_type: col.data_type }).collect(),
        primary_keys: table.primary_keys,
        foreign_keys: table.foreign_keys.into_iter().map(|fk| ForeignKey {
            target_table: fk.target_table, columns: fk.columns, target_columns: fk.target_columns,
        }).collect(),
    }).collect();
    {
        let live = live.lock().map_err(|_| Error::Unavailable)?;
        if !owns(&live, request) || !live.driver.as_ref().is_some_and(|current| Arc::ptr_eq(current, &driver)) {
            return Err(Error::Stale);
        }
    }
    if std::env::var_os("DATAZEN_ER_TIMING").as_deref() == Some(std::ffi::OsStr::new("1")) {
        use std::io::Write;
        let wall_us = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_micros());
        let epoch = request.epoch;
        let tables = request.tables.len();
        let queue_us = read_started.duration_since(queued_at).as_micros();
        let read_us = read_ended.duration_since(read_started).as_micros();
        let project_us = read_ended.elapsed().as_micros();
        let mut stderr = std::io::stderr().lock();
        let prefix = format_args!("datazen-er-timing phase=host_ready epoch={epoch} tables={tables} queue_us={queue_us} read_us={read_us} project_us={project_us}");
        let _ = match wall_us {
            Some(wall_us) => writeln!(stderr, "{prefix} wall_us={wall_us}"),
            None => writeln!(stderr, "{prefix}"),
        };
    }
    Ok(projected)
}
