//! Browser jobs for the shared Rune connection list, workspace and query editor.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use datazen_ui_api::{
    AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, ConnectionDraft,
    ConnectionMutationStart, ConnectionProfile, DesktopAdapter, FilterCondition,
    NativeQueryDatabase, NativeQueryPage, NativeStructureTarget, QueryExecutionStats, TablePage,
};
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use serde::Deserialize;
use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};

use crate::AppState;

mod tables;
use tables::{Read, TableSession, display_cell};

const UNAVAILABLE: &str = "This operation is unavailable in Rune Web.";
const INVALID_RESULT: &str = "The server returned an invalid query result.";

#[derive(Default)]
struct Mailbox {
    deliveries: RefCell<Vec<AdapterDelivery>>,
    app: OnceCell<rune::AppHandle<AppState>>,
    tables: RefCell<Option<TableSession>>,
    latest_open: Cell<Option<u32>>,
    running: Cell<Option<u32>>,
    driver_catalog: RefCell<BTreeMap<String, Option<u16>>>,
    driver_catalog_pending: Cell<bool>,
}

struct WebAdapter {
    dispatch: Function,
    open_tool_tab: Function,
    initial_tool: Option<datazen_ui_api::native_transfer::MigrationOperation>,
    mailbox: Rc<Mailbox>,
    connections: Vec<ConnectionProfile>,
    listing_pending: bool,
}

impl WebAdapter {
    fn enqueue(
        &self,
        operation: &'static str,
        argument: String,
        deliver: impl FnOnce(Result<JsValue, String>) -> Option<AdapterDelivery> + 'static,
    ) {
        self.enqueue_value(operation, argument.into(), deliver);
    }

    fn enqueue_value(
        &self,
        operation: &'static str,
        argument: JsValue,
        deliver: impl FnOnce(Result<JsValue, String>) -> Option<AdapterDelivery> + 'static,
    ) {
        let dispatch = self.dispatch.clone();
        let mailbox = self.mailbox.clone();
        spawn_local(async move {
            let result = call(&dispatch, operation, &argument).await;
            if let Some(delivery) = deliver(result) {
                mailbox.push(delivery);
            }
        });
    }

    fn request_driver_catalog(&self) {
        if self.mailbox.driver_catalog_pending.replace(true) {
            return;
        }
        let dispatch = self.dispatch.clone();
        let mailbox = self.mailbox.clone();
        spawn_local(async move {
            let result = call(&dispatch, "listConnectionDrivers", &JsValue::UNDEFINED)
                .await
                .and_then(decode_driver_catalog);
            // Never offer stale capabilities after an authorization/fetch failure.
            *mailbox.driver_catalog.borrow_mut() = result.unwrap_or_default();
            mailbox.driver_catalog_pending.set(false);
            mailbox.push(AdapterDelivery::ConnectionDriverCatalogUpdated);
        });
    }

    fn read_table(
        &self,
        generation: u32,
        read: Read,
        target: Option<NativeStructureTarget>,
        filters: Vec<FilterCondition>,
        unsupported_value_search: bool,
    ) {
        let result = if unsupported_value_search {
            Err(UNAVAILABLE.into())
        } else {
            self.mailbox
                .tables
                .borrow()
                .as_ref()
                .ok_or_else(|| "Open a connection before reading a table.".to_owned())
                .and_then(|session| session.encode_read(&read, target.as_ref(), filters))
        };
        let deliver = move |page| match target {
            None => AdapterDelivery::NativeTablePage { generation, page },
            Some(target) => AdapterDelivery::BoundTable {
                generation,
                target,
                result: page,
            },
        };
        match result {
            Ok(body) => self.enqueue("readTable", body, move |result| {
                Some(deliver(
                    result
                        .and_then(reply_text)
                        .and_then(|text| read.decode(&text)),
                ))
            }),
            Err(error) => self.mailbox.push(deliver(Err(error))),
        }
    }
}

impl Mailbox {
    fn push(&self, delivery: AdapterDelivery) {
        self.deliveries.borrow_mut().push(delivery);
        self.wake();
    }

    fn wake(&self) {
        if let Some(app) = self.app.get() {
            app.wake();
        }
    }
}

async fn call(dispatch: &Function, operation: &str, argument: &JsValue) -> Result<JsValue, String> {
    let promise = dispatch
        .call2(&JsValue::UNDEFINED, &operation.into(), argument)
        .map_err(browser_error)?;
    JsFuture::from(Promise::resolve(&promise))
        .await
        .map_err(browser_error)
}

fn reply_text(reply: JsValue) -> Result<String, String> {
    reply
        .as_string()
        .ok_or_else(|| "The browser did not return a server response.".into())
}

fn browser_error(value: JsValue) -> String {
    value
        .dyn_ref::<js_sys::Error>()
        .and_then(|error| error.message().as_string())
        .unwrap_or_else(|| "The browser request failed.".into())
}

fn decode_driver_catalog(reply: JsValue) -> Result<BTreeMap<String, Option<u16>>, String> {
    const INVALID: &str = "The server returned invalid connection capabilities.";
    let object = reply.dyn_into::<Object>().map_err(|_| INVALID.to_owned())?;
    if Array::is_array(&object) {
        return Err(INVALID.into());
    }
    Object::entries(&object)
        .iter()
        .map(|entry| {
            let pair = Array::from(&entry);
            let key = pair.get(0).as_string().ok_or(INVALID)?;
            let value = pair.get(1);
            let port = if value.is_null() {
                None
            } else {
                let n = value
                    .as_f64()
                    .filter(|n| *n >= 1.0 && *n <= u16::MAX as f64 && n.fract() == 0.0)
                    .ok_or(INVALID)?;
                Some(n as u16)
            };
            Ok((key, port))
        })
        .collect()
}

fn confirmed(reply: JsValue) -> Result<(), String> {
    (reply.as_bool() == Some(true))
        .then_some(())
        .ok_or_else(|| "The server did not confirm the connection change.".into())
}

datazen_ui_api::default_desktop_ports!(WebAdapter, except ApplicationPort, QueryPort);

impl datazen_ui_api::ports::ApplicationPort for WebAdapter {
    fn supports_rune_web_tool_tabs(&self) -> bool {
        true
    }

    fn rune_web_tool_target(&self) -> Option<datazen_ui_api::native_transfer::MigrationOperation> {
        self.initial_tool
    }

    fn open_rune_web_tool_tab(
        &mut self,
        operation: datazen_ui_api::native_transfer::MigrationOperation,
    ) -> bool {
        self.open_tool_tab
            .call1(&JsValue::UNDEFINED, &operation.as_str().into())
            .ok()
            .and_then(|opened| opened.as_bool())
            .unwrap_or(false)
    }
}

impl datazen_ui_api::ports::ConnectionPort for WebAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(self.connections.clone())
    }

    fn begin_connection_list(&mut self) -> bool {
        self.request_driver_catalog();
        if !self.listing_pending {
            self.listing_pending = true;
            self.enqueue_value("listConnections", JsValue::UNDEFINED, |result| {
                Some(AdapterDelivery::ConnectionsListed(result.and_then(connection_profiles)))
            });
        }
        true
    }

    fn available_engines(&self) -> Vec<String> {
        self.mailbox
            .driver_catalog
            .borrow()
            .keys()
            .cloned()
            .collect()
    }

    fn default_connection_port(&self, engine: &str) -> Option<u16> {
        self.mailbox
            .driver_catalog
            .borrow()
            .get(engine)
            .copied()
            .flatten()
    }

    fn supports_connection_rename(&self) -> bool {
        true
    }

    fn start_connection_save(
        &mut self,
        request_id: u64,
        draft: &ConnectionDraft,
    ) -> ConnectionMutationStart<()> {
        if !self.mailbox.driver_catalog.borrow().contains_key(&draft.engine) {
            return ConnectionMutationStart::Complete(Err(
                "This connection driver is not offered by the current server.".into(),
            ));
        }
        let (host, port) = match draft.network_endpoint() {
            Ok(endpoint) => endpoint,
            Err(error) => return ConnectionMutationStart::Complete(Err(error.into())),
        };
        let argument = Array::new();
        for value in [
            draft.display_name().into(),
            draft.engine.as_str().into(),
            host.into(),
            port.map_or(JsValue::NULL, |value| JsValue::from_f64(value.into())),
            draft.username.trim().into(),
            draft.password.as_str().into(),
            draft.database.trim().into(),
        ] {
            argument.push(&value);
        }
        self.enqueue_value("createConnection", argument.into(), move |result| {
            Some(match result {
                Ok(reply) if reply.as_bool() == Some(true) => AdapterDelivery::ConnectionSaved {
                    request_id,
                    result: Ok(()),
                },
                Ok(_) => AdapterDelivery::ConnectionSaveUnconfirmed { request_id },
                Err(error) => AdapterDelivery::ConnectionSaved { request_id, result: Err(error) },
            })
        });
        ConnectionMutationStart::Pending
    }

    fn start_connection_rename(
        &mut self,
        request_id: u64,
        id: &str,
    ) -> ConnectionMutationStart<(String, String)> {
        let id = id.to_owned();
        self.enqueue("loadConnectionRename", id.clone(), move |result| {
            let result = result.and_then(|reply| {
                let invalid = || "The server returned an invalid connection revision.".to_owned();
                let values = reply.dyn_into::<Array>().map_err(|_| invalid())?;
                if values.length() != 2 {
                    return Err(invalid());
                }
                Ok((
                    values.get(0).as_string().ok_or_else(invalid)?,
                    values.get(1).as_string().ok_or_else(invalid)?,
                ))
            });
            Some(AdapterDelivery::ConnectionRenameLoaded {
                request_id,
                id,
                result,
            })
        });
        ConnectionMutationStart::Pending
    }

    fn submit_connection_rename(
        &mut self,
        request_id: u64,
        id: &str,
        token: &str,
        name: &str,
    ) -> ConnectionMutationStart<()> {
        let argument = Array::of3(&id.into(), &token.into(), &name.into());
        let (id, name) = (id.to_owned(), name.to_owned());
        self.enqueue_value("renameConnection", argument.into(), move |result| {
            Some(AdapterDelivery::ConnectionRenamed {
                request_id,
                id,
                name,
                result: result.and_then(confirmed),
            })
        });
        ConnectionMutationStart::Pending
    }

    fn begin_database_catalog_view(
        &mut self,
        connection: &str,
        generation: u32,
        database: &str,
    ) -> bool {
        let tables = self.mailbox.tables.borrow();
        let Some(session) = tables
            .as_ref()
            .and_then(|tables| tables.catalog_lease(connection, generation))
        else {
            return false;
        };
        let argument = Array::of2(&session.into(), &database.into());
        let (connection, database) = (connection.to_owned(), database.to_owned());
        let dispatch = self.dispatch.clone();
        let mailbox = self.mailbox.clone();
        spawn_local(async move {
            let reply = call(&dispatch, "readDatabaseCatalog", &argument)
                .await
                .and_then(reply_text);
            let result = mailbox.tables.borrow_mut().as_mut().and_then(|tables| {
                tables.finish_catalog(&connection, generation, &database, reply)
            });
            if let Some(result) = result {
                mailbox.push(AdapterDelivery::DatabaseCatalogLoaded {
                    connection,
                    generation,
                    database,
                    result,
                });
            }
        });
        true
    }

    fn release_workspace_session(&mut self) {
        self.mailbox.latest_open.set(None);
        self.mailbox.tables.borrow_mut().take();
        self.mailbox.running.set(None);
        self.enqueue("closeSession", String::new(), |_| None);
    }
}

impl datazen_ui_api::ports::TablePort for WebAdapter {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err(UNAVAILABLE.into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        Err(UNAVAILABLE.into())
    }
}

impl datazen_ui_api::ports::QueryPort for WebAdapter {
    fn supports_native_query_stop(&self) -> bool {
        true
    }

    fn supports_catalog_query_database_selection(&self) -> bool {
        true
    }

    fn native_from_catalog_target(&self) -> Option<NativeQueryDatabase> {
        self.mailbox.tables.borrow().as_ref()?.query_target()
    }

    fn begin_owned_native_query(
        &mut self,
        tab: u32,
        generation: u32,
        sql: String,
        target: NativeQueryDatabase,
        attachment: Option<datazen_ui_api::native_navigator_objects::Attachment>,
        script: bool,
    ) -> bool {
        if script || attachment.is_some() || self.mailbox.running.get().is_some() {
            return false;
        }
        let tables = self.mailbox.tables.borrow();
        let Some(session) = tables
            .as_ref()
            .and_then(|tables| tables.query_binding(&target))
        else {
            return false;
        };
        let argument = Array::of5(
            &generation.into(),
            &tab.into(),
            &session.into(),
            &target.database.into(),
            &sql.into(),
        );
        let dispatch = self.dispatch.clone();
        let mailbox = self.mailbox.clone();
        mailbox.running.set(Some(generation));
        spawn_local(async move {
            let response = call(&dispatch, "runQuery", &argument).await;
            if mailbox.running.get() != Some(generation) {
                return;
            }
            mailbox.running.set(None);
            let result = response.and_then(|reply| {
                let state = query_field(&reply, "state")?.as_string();
                if !matches!(state.as_deref(), Some("succeeded" | "failed" | "cancelled")) {
                    return Err(INVALID_RESULT.into());
                }
                mailbox.push(AdapterDelivery::QueryTerminal { generation });
                match state.as_deref() {
                    Some("failed") => Err("Query failed on DataZen Server.".into()),
                    Some("cancelled") => Err("Query cancelled.".into()),
                    _ if query_field(&reply, "artifactUnavailable")?.as_bool() == Some(true) => {
                        Err("The server result could not be read.".into())
                    }
                    _ => decode_query(reply),
                }
            });
            let (page, execution_stats) = match result {
                Ok((page, stats)) => (Ok(page), Some(stats)),
                Err(error) => (Err(error), None),
            };
            mailbox.push(AdapterDelivery::QueryPage {
                generation,
                page,
                execution_stats,
                artifact: None,
                published: None,
                native_block_reason: None,
            });
        });
        true
    }

    fn retire_native_query_transaction(&mut self, tab: u32) {
        let tables = self.mailbox.tables.borrow();
        let Some(tables) = tables.as_ref() else {
            return;
        };
        let argument = Array::of2(&tables.routing_scope().into(), &tab.into());
        let dispatch = self.dispatch.clone();
        spawn_local(async move {
            let _ = call(&dispatch, "retireQueryTab", &argument).await;
        });
    }

    fn request_native_query_stop(&mut self, generation: u32) -> bool {
        if self.mailbox.running.get() != Some(generation) {
            return false;
        }
        let dispatch = self.dispatch.clone();
        let mailbox = self.mailbox.clone();
        spawn_local(async move {
            let accepted = call(&dispatch, "stopQuery", &generation.into()).await;
            if accepted.ok().and_then(|value| value.as_bool()) != Some(true)
                && mailbox.running.get() == Some(generation)
            {
                mailbox.push(AdapterDelivery::QueryStopRejected { generation });
            }
        });
        true
    }
}

impl DesktopAdapter for WebAdapter {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        match job {
            AdapterJob::OpenConnection { generation, id } => {
                self.mailbox.latest_open.set(Some(generation));
                let profile = self.connections.iter().find(|profile| profile.id == id);
                let Some(profile) = profile.filter(|profile| !profile.uses_kv_workbench()) else {
                    self.mailbox.push(AdapterDelivery::ConnectionOpened {
                        generation,
                        id,
                        catalog: Err("Rune Web currently opens SQL connections.".into()),
                    });
                    return true;
                };
                let engine = profile.engine.clone();
                let mailbox = self.mailbox.clone();
                self.enqueue("openConnection", id.clone(), move |result| {
                    if mailbox.latest_open.get() != Some(generation) {
                        return None;
                    }
                    let catalog = result.and_then(reply_text).and_then(|reply| {
                        TableSession::parse(&reply, id.clone(), generation, engine)
                    });
                    Some(match catalog {
                        Ok((tables, catalog, unloaded_databases)) => {
                            mailbox.tables.replace(Some(tables));
                            AdapterDelivery::ConnectionOpenedDeferred {
                                generation,
                                id,
                                catalog,
                                unloaded_databases,
                            }
                        }
                        Err(error) => AdapterDelivery::ConnectionOpened {
                            generation,
                            id,
                            catalog: Err(error),
                        },
                    })
                });
            }
            AdapterJob::ReadTable {
                generation,
                table,
                page,
                page_size,
                sort,
                filter,
                structured,
            } => {
                self.read_table(
                    generation,
                    Read {
                        table,
                        page,
                        page_size,
                        sort,
                        filter,
                    },
                    None,
                    structured,
                    false,
                );
            }
            AdapterJob::ReadBoundTable {
                generation,
                target,
                page,
                page_size,
                sort,
                filter,
                structured,
                value_search,
            } => {
                let read = Read {
                    table: target.table.clone(),
                    page,
                    page_size,
                    sort,
                    filter,
                };
                self.read_table(
                    generation,
                    read,
                    Some(target),
                    structured,
                    value_search.is_some(),
                );
            }
            _ => return false,
        }
        true
    }

    fn poll_jobs(&mut self) -> Vec<AdapterDelivery> {
        let deliveries = self.mailbox.deliveries.take();
        for delivery in &deliveries {
            if let AdapterDelivery::ConnectionsListed(result) = delivery {
                self.listing_pending = false;
                if let Ok(connections) = result {
                    self.connections.clone_from(connections);
                }
            }
        }
        deliveries
    }
}

/// Read the already-decoded display projection into the existing shared DTO.
/// Reject malformed FFI values rather than inventing a connection identity.
fn connection_profiles(reply: JsValue) -> Result<Vec<ConnectionProfile>, String> {
    let invalid = || "The server returned an invalid connection list.".to_owned();
    let rows = reply.dyn_into::<Array>().map_err(|_| invalid())?;
    rows.iter()
        .map(|row| {
            let field = |name: &str| Reflect::get(&row, &name.into()).map_err(|_| invalid());
            let required = |name| field(name)?.as_string().ok_or_else(invalid);
            let host = field("host")?;
            Ok(ConnectionProfile {
                id: required("id")?,
                name: required("name")?,
                engine: required("engine")?,
                host: if host.is_null() || host.is_undefined() {
                    None
                } else {
                    Some(host.as_string().ok_or_else(invalid)?)
                },
            })
        })
        .collect()
}

#[derive(Deserialize)]
struct Column {
    name: String,
    #[serde(rename = "dataType")]
    data_type: String,
}

#[derive(Deserialize)]
struct Chunk {
    output: StatementOutput,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatementOutput {
    statement_index: u32,
    #[serde(default)]
    columns: Vec<Column>,
    #[serde(default)]
    rows: Vec<Vec<Value>>,
    #[serde(default)]
    truncated: bool,
}

fn query_field(reply: &JsValue, field: &str) -> Result<JsValue, String> {
    Reflect::get(reply, &field.into()).map_err(|_| INVALID_RESULT.into())
}

fn query_counter(reply: &JsValue, field: &str) -> Result<u32, String> {
    query_field(reply, field)?
        .as_f64()
        .filter(|n| *n >= 0.0 && *n <= f64::from(u32::MAX) && n.fract() == 0.0)
        .map(|n| n as u32)
        .ok_or_else(|| INVALID_RESULT.into())
}

fn decode_query(reply: JsValue) -> Result<(NativeQueryPage, QueryExecutionStats), String> {
    let chunks = query_field(&reply, "chunks")?
        .dyn_into::<Array>()
        .map_err(|_| INVALID_RESULT)?;
    if chunks.length() == 0 {
        return Err("The server did not publish a query result.".into());
    }
    let limit = query_counter(&reply, "limit")?;
    let elapsed_ms = u64::from(query_counter(&reply, "elapsedMs")?);
    let mut truncated = query_field(&reply, "truncated")?
        .as_bool()
        .ok_or(INVALID_RESULT)?;
    let mut columns = Vec::new();
    let mut rows = Vec::new();
    for chunk in chunks.iter() {
        let bytes = chunk.dyn_into::<Uint8Array>().map_err(|_| INVALID_RESULT)?;
        let chunk: Chunk = serde_json::from_slice(&bytes.to_vec()).map_err(|_| INVALID_RESULT)?;
        let output = chunk.output;
        if output.statement_index != 0 {
            return Err("Rune Web displays one SQL statement at a time.".into());
        }
        if !output.columns.is_empty() {
            columns = output.columns;
        }
        let remaining = (limit as usize).saturating_sub(rows.len());
        truncated |= output.truncated || output.rows.len() > remaining;
        rows.extend(output.rows.into_iter().take(remaining));
    }
    if columns.is_empty() {
        // Legacy providers can publish rows without a typed result header.
        columns = (0..rows.first().map_or(0, Vec::len))
            .map(|index| Column {
                name: format!("Column {}", index + 1),
                data_type: String::new(),
            })
            .collect();
    }
    if rows.iter().any(|row| row.len() != columns.len()) {
        return Err(INVALID_RESULT.into());
    }
    let total_rows = u32::try_from(rows.len()).map_err(|_| INVALID_RESULT)?;
    let rows = rows
        .into_iter()
        .map(|row| row.into_iter().map(display_cell).collect())
        .collect();
    let (columns, column_types) = columns
        .into_iter()
        .map(|col| (col.name, col.data_type))
        .unzip();
    Ok((
        NativeQueryPage {
            page: TablePage {
                table: "Result".into(),
                columns,
                rows,
                page: 0,
                page_size: limit,
                total_rows,
                sort: None,
                filter: None,
                primary_key: Vec::new(),
                read_only: Some("Rune Web query results are read-only.".into()),
            },
            column_types,
            // The untagged HTTP cells do not prove SQL NULL versus JSON null.
            null_cells: Vec::new(),
        },
        QueryExecutionStats {
            affected_rows: None,
            elapsed_ms,
            truncated_to: truncated.then_some(limit),
            native_chart_ready: false,
        },
    ))
}

#[wasm_bindgen]
pub fn start_web(
    dispatch: Function,
    open_tool_tab: Function,
    initial_tool: Option<String>,
) -> Result<(), JsError> {
    let initial_tool = match initial_tool.as_deref() {
        None => None,
        Some("schemaDiff") => Some(datazen_ui_api::native_transfer::MigrationOperation::SchemaDiff),
        Some("dataSync") => Some(datazen_ui_api::native_transfer::MigrationOperation::DataSync),
        Some("dataTransfer") => {
            Some(datazen_ui_api::native_transfer::MigrationOperation::DataTransfer)
        }
        Some(_) => return Err(JsError::new("This Rune Web tool link is invalid.")),
    };
    let mailbox = Rc::new(Mailbox::default());
    let adapter = Box::new(WebAdapter {
        dispatch,
        open_tool_tab,
        initial_tool,
        mailbox: mailbox.clone(),
        connections: Vec::new(),
        listing_pending: false,
    });
    let app = super::app_with_web_tool(adapter, initial_tool);
    let _ = mailbox.app.set(app.handle());
    app.try_run().map_err(|error| JsError::new(&error))
}
