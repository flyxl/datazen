//! Active ER metadata is a single scoped result, never the Structure cache.
use crate::AppState;
use datazen_ui_api::native_er_catalog::{Column, ForeignKey, Pending, Request, Table};
use std::{borrow::Cow, cell::Cell, collections::{BTreeMap, BTreeSet}, sync::mpsc::TryRecvError};

#[derive(Default)]
pub(crate) enum State {
    #[default]
    Legacy,
    Pending(Request, Pending),
    Ready(Request, BTreeMap<String, Table>, Cell<bool>),
    Unavailable,
}

fn matches(state: &AppState, req: &Request) -> bool {
    state.er_schema.as_ref().is_some_and(|(db, schema)| db == &req.database && schema == &req.display_schema)
        && state.desktop_connection.as_ref() == Some(&req.attachment.connection)
        && state.connect_loading.is_none()
        && state.desktop_catalog.as_ref()
            .and_then(|catalog| catalog.databases.iter().find(|db| db.name == req.database))
            .and_then(|db| db.schemas.iter().find(|schema| schema.name == req.display_schema))
            .is_some_and(|schema| schema.tables == req.tables)
        && state.desktop.native_navigator_objects_attachment().as_ref() == Some(&req.attachment)
}

pub(crate) fn begin(state: &mut AppState, tables: &[String]) -> bool {
    state.er_metadata = State::Legacy;
    if !state.desktop.supports_native_er_catalog() {
        if state.desktop_connection.is_some() && state.selected_bound_table().is_some() {
            // Stock ER's bare-name Structure requests cannot load siblings
            // under a selected bound table. Refuse instead of spinning/hijacking.
            state.er_metadata = State::Unavailable;
            return true;
        }
        return false;
    }
    let request = state.er_schema.as_ref().zip(state.desktop.native_navigator_objects_attachment())
        .map(|((database, schema), attachment)| Request {
            attachment, epoch: state.er_graph_epoch,
            database: database.clone(), display_schema: schema.clone(), tables: tables.to_vec(),
        });
    state.er_metadata = request.filter(|req| matches(state, req)).and_then(|request| {
        state.desktop.begin_native_er_catalog(request.clone()).ok()
            .map(|pending| State::Pending(request, pending))
    }).unwrap_or(State::Unavailable);
    true
}

fn complete(request: &Request, output: Vec<Table>) -> Option<BTreeMap<String, Table>> {
    let expected: BTreeSet<_> = request.tables.iter().map(String::as_str).collect();
    let actual: BTreeSet<_> = output.iter().map(|t| t.name.as_str()).collect();
    if output.len() != expected.len() || actual != expected || expected.len() != request.tables.len()
        || output.iter().any(|table| table.columns.is_empty() ||
            table.foreign_keys.iter().any(|fk| fk.columns.len() != fk.target_columns.len())) {
        return None;
    }
    Some(output.into_iter().map(|table| (table.name.clone(), table)).collect())
}

pub(crate) fn poll(state: &mut AppState, tx: &mut rune::Tx) -> bool {
    if let State::Ready(req, _, _) = &state.er_metadata {
        if !matches(state, req) {
            // Retire this receipt permanently; a later manifest that happens
            // to cycle back cannot resurrect the old metadata.
            state.er_metadata = State::Unavailable;
            return true;
        }
        return false;
    }
    let State::Pending(req, receive) = &state.er_metadata else { return false; };
    if !matches(state, req) || state.er_graph_epoch != req.epoch {
        state.er_metadata = State::Unavailable;
        return true;
    }
    match receive.try_recv() {
        Err(TryRecvError::Empty) => {
            tx.wake_after(std::time::Duration::from_millis(20));
            false
        }
        Ok(reply) if &reply.request == req => {
            let request = reply.request;
            let epoch = request.epoch;
            let tables = request.tables.len();
            state.er_metadata = reply.result.ok().and_then(|result| complete(&request, result))
                .map(|output| State::Ready(request, output, Cell::new(false))).unwrap_or(State::Unavailable);
            #[cfg(not(target_arch = "wasm32"))]
            if matches!(state.er_metadata, State::Ready(..)) {
                log_timing("ui_metadata_accepted", epoch, tables, 0);
            }
            let _ = (epoch, tables);
            true
        }
        _ => {
            state.er_metadata = State::Unavailable;
            true
        }
    }
}

pub(crate) fn current(state: &AppState, tables: &[String]) -> bool {
    match &state.er_metadata {
        State::Ready(request, _, _) | State::Pending(request, _) => matches(state, request) && request.tables == tables,
        State::Legacy => true,
        State::Unavailable => false,
    }
}

pub(crate) fn bulk(state: &AppState) -> bool {
    matches!(state.er_metadata, State::Ready(..))
}

pub(crate) fn pending(state: &AppState) -> bool {
    matches!(state.er_metadata, State::Pending(..))
}

pub(crate) fn table<'a>(state: &'a AppState, name: &str) -> Result<Option<Cow<'a, Table>>, ()> {
    match &state.er_metadata {
        State::Ready(_, tables, _) => {
            tables.get(name).map(|table| Some(Cow::Borrowed(table))).ok_or(())
        }
        State::Pending(_, _) => Ok(None),
        State::Unavailable => Err(()),
        State::Legacy => match state.structures.get(name) {
            Some(entry) if entry.error.is_some() => Err(()),
            Some(entry) if !entry.loading => Ok(entry.data.as_ref().map(|source| Cow::Owned(Table {
                name: name.into(),
                columns: source.columns.iter().map(|column| Column {
                    name: column.name.clone(), sql_type: column.sql_type.clone(),
                }).collect(),
                primary_keys: source.primary_keys.clone(),
                foreign_keys: source.foreign_keys.iter().map(|fk| ForeignKey {
                    target_table: fk.target_table.clone(),
                    columns: fk.columns.clone(),
                    target_columns: fk.target_columns.iter().map(|value| Some(value.clone())).collect(),
                }).collect(),
            }))),
            _ => Ok(None),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn timing_enabled() -> bool {
    std::env::var_os("DATAZEN_ER_TIMING").as_deref() == Some(std::ffi::OsStr::new("1"))
}

#[cfg(not(target_arch = "wasm32"))]
fn log_timing(phase: &str, epoch: u64, nodes: usize, elapsed_us: u128) {
    use std::{io::Write, time::{SystemTime, UNIX_EPOCH}};
    if timing_enabled() {
        let wall_us = SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_micros());
        let mut stderr = std::io::stderr().lock();
        let _ = match wall_us {
            Some(wall_us) => writeln!(stderr, "datazen-er-timing phase={phase} epoch={epoch} tables={nodes} elapsed_us={elapsed_us} wall_us={wall_us}"),
            None => writeln!(stderr, "datazen-er-timing phase={phase} epoch={epoch} tables={nodes} elapsed_us={elapsed_us}"),
        };
    }
}

pub(crate) fn timing<T>(state: &AppState, phase: &str, nodes: usize, f: impl FnOnce() -> T) -> T {
    #[cfg(not(target_arch = "wasm32"))]
    if let State::Ready(request, _, sampled) = &state.er_metadata {
        use std::time::Instant;
        if timing_enabled() && !sampled.replace(true) {
            let start = Instant::now();
            let result = f();
            log_timing(phase, request.epoch, nodes, start.elapsed().as_micros());
            return result;
        }
    }
    let _ = (state, phase, nodes);
    f()
}

#[cfg(test)]
mod tests {
    #[test]
    fn incomplete_and_duplicate_payloads_never_mount_partial_metadata() {
        use super::*;
        let attachment = datazen_ui_api::native_navigator_objects::Attachment {
            connection: "synthetic".into(), generation: 2, attachment_token: "fixture".into(),
            engine: "sqlite".into(), quote_char: '"', default_database: Some("main".into()), object_kinds: vec![],
            object_databases: vec![], database_counts: false, relation_reads: true, batch_export: true,
            sqlite_csv_import: false, server_status: false, process_list: false, terminate_process: false,
        };
        let request = Request { attachment, epoch: 7, database: "main".into(), display_schema: "main".into(),
            tables: vec!["left".into(), "right".into()] };
        let row = |name: &str| Table { name: name.into(), columns: vec![Column { name: "id".into(),
            sql_type: "INTEGER".into() }], primary_keys: vec!["id".into()], foreign_keys: vec![] };
        assert!(complete(&request, vec![row("left")]).is_none());
        assert!(complete(&request, vec![row("left"), row("left")]).is_none());
        assert!(complete(&request, vec![row("left"), row("right")]).is_some());
    }
}
