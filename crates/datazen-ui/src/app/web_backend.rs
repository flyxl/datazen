
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use datazen_ui_api::{
    AdapterDelivery, AdapterJob, ColumnFilter, ColumnSort, ConnectionDraft,
    ConnectionMutationStart, ConnectionProbeError, ConnectionProfile, DesktopAdapter,
    FilterCondition, NativeQueryDatabase, NativeQueryPage, NativeStructureTarget,
    QueryExecutionStats, TablePage,
};
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{spawn_local, JsFuture};

use super::web_inventory::{creation_catalog::CreationCatalog, decode_workflow_history, decode_workflow_inventory, decode_workflow_report, InventoryRequest};
use super::web_language_preference::LanguagePreference;
use super::web_query::{QueryCapture, INVALID_RESULT, NO_RESULT};
use crate::AppState;
use datazen_ui_api::ports::ConnectionDriverCatalogStatus;

mod dashboard_reads;
mod editor_preferences;
mod settings_identity;
mod language_preferences;
mod snippets;
mod tables;
use tables::{accept_opening, display_cell, Read, TableSession, INVALID_CATALOG};

const UNAVAILABLE: &str = "This operation is unavailable in Rune Web.";

#[derive(Default)]
struct Mailbox {
    deliveries: RefCell<Vec<AdapterDelivery>>,
    app: OnceCell<rune::AppHandle<AppState>>,
    tables: RefCell<Option<TableSession>>,
    latest_open: Cell<Option<u32>>,
    running: Cell<Option<u32>>,
    driver_catalog: RefCell<CreationCatalog>,
    language: RefCell<LanguagePreference>,
    snippets: RefCell<snippets::Flight>,
    editor: RefCell<super::web_editor_preferences::EditorPreference>,
}

struct WebAdapter {
    dispatch: Function,
    open_tool_tab: Function,
    initial_tool: Option<datazen_ui_api::native_transfer::MigrationOperation>,
    mailbox: Rc<Mailbox>,
    inventory_request: InventoryRequest,
    settings_identity: Rc<settings_identity::Identity>,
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
        self.enqueue_raw(operation, argument, move |result| deliver(result.map_err(browser_error)));
    }

    fn enqueue_raw(
        &self,
        operation: &'static str,
        argument: JsValue,
        deliver: impl FnOnce(Result<JsValue, JsValue>) -> Option<AdapterDelivery> + 'static,
    ) {
        let dispatch = self.dispatch.clone();
        let mailbox = self.mailbox.clone();
        spawn_local(async move {
            let result = call_raw(&dispatch, operation, &argument).await;
            if let Some(delivery) = deliver(result) {
                mailbox.push(delivery);
            }
        });
    }

    fn request_connection_inventory(&mut self, refresh: bool) {
        if self.inventory_request.begin(refresh) {
            self.enqueue_value("listConnections", JsValue::UNDEFINED, |result| {
                Some(AdapterDelivery::ConnectionsListed(
                    result.and_then(connection_profiles),
                ))
            });
        }
    }

    fn request_driver_catalog(&self, epoch: Option<u64>) {
        if !self.mailbox.driver_catalog.borrow_mut().begin(epoch) {
            return;
        }
        let Some(epoch) = epoch else { return };
        let dispatch = self.dispatch.clone();
        let mailbox = self.mailbox.clone();
        spawn_local(async move {
            let result = call(&dispatch, "listConnectionDrivers", &JsValue::UNDEFINED)
                .await
                .and_then(decode_driver_catalog);
            if mailbox.driver_catalog.borrow_mut().finish(epoch, result) {
                mailbox.push(AdapterDelivery::ConnectionDriverCatalogUpdated { epoch });
            }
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
                        .and_then(read_reply_bytes)
                        .and_then(|bytes| read.decode(&bytes)),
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
    call_raw(dispatch, operation, argument).await.map_err(browser_error)
}

async fn call_raw(dispatch: &Function, operation: &str, argument: &JsValue) -> Result<JsValue, JsValue> {
    let promise = dispatch.call2(&JsValue::UNDEFINED, &operation.into(), argument)?;
    JsFuture::from(Promise::resolve(&promise)).await
}

fn catalog_blocks(value: JsValue) -> Result<impl Iterator<Item = Result<Vec<u8>, String>>, String> {
    let chunks = value.dyn_into::<Array>().map_err(|_| INVALID_CATALOG)?;
    Ok((0..chunks.length()).map(move |index| {
        chunks
            .get(index)
            .dyn_into::<Uint8Array>()
            .map(|bytes| bytes.to_vec())
            .map_err(|_| INVALID_CATALOG.into())
    }))
}

fn decode_opening(
    reply: JsValue,
    connection: String,
    generation: u32,
) -> Result<(TableSession, datazen_ui_api::Catalog, Vec<String>), String> {
    let fields = reply.dyn_into::<Array>().map_err(|_| INVALID_CATALOG)?;
    if fields.length() != 5 {
        return Err(INVALID_CATALOG.into());
    }
    let scope = fields.get(0).as_string().ok_or(INVALID_CATALOG)?;
    let driver = fields.get(1).as_string().ok_or(INVALID_CATALOG)?;
    let default = fields.get(2);
    let default = if default.is_null() { None } else {
        Some(default.as_string().ok_or(INVALID_CATALOG)?)
    };
    let databases = fields.get(3).dyn_into::<Array>().map_err(|_| INVALID_CATALOG)?;
    let databases = databases.iter().map(|name| name.as_string().ok_or_else(|| INVALID_CATALOG.to_owned()))
        .collect::<Result<Vec<_>, _>>()?;
    let catalog = fields.get(4);
    let catalog = if catalog.is_null() { None } else { Some(catalog_blocks(catalog)?) };
    TableSession::from_raw_open(connection, generation, scope, driver, default, databases, catalog)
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

datazen_ui_api::default_desktop_ports!(WebAdapter, except ApplicationPort, QueryPort, PreferencesPort, WorkflowPort, DashboardPort, SqlWorkspacePort);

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

fn profile_argument(draft: &ConnectionDraft, host: &str, port: Option<u16>) -> JsValue {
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
    argument.into()
}

impl datazen_ui_api::ports::ConnectionPort for WebAdapter {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Err(datazen_ui_api::DESKTOP_NOT_IMPLEMENTED.into())
    }

    fn begin_connection_list(&mut self) -> bool {
        self.request_connection_inventory(false);
        true
    }

    fn refresh_connection_list(&mut self) -> bool {
        self.request_connection_inventory(true);
        true
    }

    fn set_connection_driver_catalog_scope(&mut self, epoch: Option<u64>) {
        self.request_driver_catalog(epoch);
    }

    fn connection_driver_catalog_status(&self) -> ConnectionDriverCatalogStatus {
        self.mailbox.driver_catalog.borrow().status()
    }

    fn available_engines(&self) -> Vec<String> {
        self.mailbox
            .driver_catalog
            .borrow()
            .ports()
            .map_or_else(Vec::new, |ports| ports.keys().cloned().collect())
    }

    fn default_connection_port(&self, engine: &str) -> Option<u16> {
        self.mailbox
            .driver_catalog
            .borrow()
            .ports()?
            .get(engine)
            .copied()
            .flatten()
    }

    fn supports_connection_rename(&self) -> bool {
        true
    }

    fn begin_connection_probe(
        &mut self,
        request_id: u64,
        draft: &ConnectionDraft,
    ) -> Result<(), ConnectionProbeError> {
        if !self
            .mailbox
            .driver_catalog
            .borrow()
            .ports()
            .is_some_and(|ports| ports.contains_key(&draft.engine))
        {
            return Err(ConnectionProbeError::Unavailable);
        }
        if draft.address.trim().is_empty() {
            return Err(ConnectionProbeError::MissingAddress);
        }
        let (host, port) = draft
            .network_endpoint()
            .map_err(|_| ConnectionProbeError::InvalidAddress)?;
        if host.is_empty() || port == Some(0) {
            return Err(ConnectionProbeError::InvalidAddress);
        }
        let argument = profile_argument(draft, host, port);
        self.enqueue_value("probeConnection", argument, move |reply| {
            let outcome = reply.ok().and_then(|value| value.as_string());
            let result = match outcome.as_deref() {
                Some("succeeded") => Ok(()),
                Some("authenticationFailed") => Err(ConnectionProbeError::AuthenticationFailed),
                Some("timedOut") => Err(ConnectionProbeError::TimedOut),
                Some("cannotConnect") => Err(ConnectionProbeError::CannotConnect),
                _ => Err(ConnectionProbeError::Unavailable),
            };
            Some(AdapterDelivery::ConnectionProbed { request_id, result })
        });
        Ok(())
    }

    fn start_connection_save(
        &mut self,
        request_id: u64,
        draft: &ConnectionDraft,
    ) -> ConnectionMutationStart<()> {
        if !self
            .mailbox
            .driver_catalog
            .borrow()
            .ports()
            .is_some_and(|ports| ports.contains_key(&draft.engine))
        {
            return ConnectionMutationStart::Complete(Err(
                "This connection driver is not offered by the current server.".into(),
            ));
        }
        let (host, port) = match draft.network_endpoint() {
            Ok(endpoint) => endpoint,
            Err(error) => return ConnectionMutationStart::Complete(Err(error.into())),
        };
        let argument = profile_argument(draft, host, port);
        self.enqueue_value("createConnection", argument, move |result| {
            Some(match result {
                Ok(reply) if reply.as_bool() == Some(true) => AdapterDelivery::ConnectionSaved {
                    request_id,
                    result: Ok(()),
                },
                Ok(_) => AdapterDelivery::ConnectionSaveUnconfirmed { request_id },
                Err(error) => AdapterDelivery::ConnectionSaved {
                    request_id,
                    result: Err(error),
                },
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
                .and_then(catalog_blocks);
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

impl datazen_ui_api::ports::WorkflowPort for WebAdapter {
    fn workflow_read_only(&self) -> bool {
        true
    }

    fn supports_workflow_history_read(&self) -> bool {
        true
    }

    fn begin_workflow_inventory(&mut self, generation: u64) -> bool {
        self.enqueue_value("listWorkflowInventory", JsValue::UNDEFINED, move |response| {
            Some(AdapterDelivery::WorkflowInventory {
                generation,
                result: response.and_then(read_reply_bytes).and_then(|bytes| decode_workflow_inventory(&bytes)),
            })
        });
        true
    }

    fn begin_workflow_history(&mut self, generation: u64) -> bool {
        self.enqueue_value("listWorkflowHistory", JsValue::UNDEFINED, move |response| {
            Some(AdapterDelivery::WorkflowHistory {
                generation,
                result: response.and_then(read_reply_bytes).and_then(|bytes| decode_workflow_history(&bytes)),
            })
        });
        true
    }

    fn begin_workflow_report(
        &mut self,
        generation: u64,
        history_id: &str,
        workflow_id: &str,
    ) -> bool {
        let argument = Object::new();
        if Reflect::set(&argument, &"historyId".into(), &history_id.into()).ok() != Some(true)
            || Reflect::set(&argument, &"workflowId".into(), &workflow_id.into()).ok() != Some(true)
        {
            return false;
        }
        self.enqueue_value("getWorkflowReport", argument.into(), move |response| {
            Some(AdapterDelivery::WorkflowReport {
                generation,
                result: response.and_then(read_reply_bytes).and_then(|bytes| decode_workflow_report(&bytes)),
            })
        });
        true
    }
}

fn read_reply_bytes(response: JsValue) -> Result<Vec<u8>, String> {
    response
        .dyn_into::<Uint8Array>()
        .map(|bytes| bytes.to_vec())
        .map_err(|_| "The browser did not return response bytes.".into())
}

impl datazen_ui_api::ports::TablePort for WebAdapter {
    fn supports_bound_table_read_preview(&self, target: &NativeStructureTarget) -> bool {
        self.mailbox
            .tables
            .borrow()
            .as_ref()
            .is_some_and(|session| session.has_target(target))
    }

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
        let scope = session.to_owned();
        drop(tables);
        let argument = Array::of5(
            &generation.into(),
            &tab.into(),
            &scope.as_str().into(),
            &target.database.as_str().into(),
            &sql.into(),
        );
        let dispatch = self.dispatch.clone();
        let mailbox = self.mailbox.clone();
        mailbox.running.set(Some(generation));
        spawn_local(async move {
            let capture = Rc::new(RefCell::new(QueryCapture::default()));
            let callback_capture = Rc::clone(&capture);
            let callback_mailbox = Rc::clone(&mailbox);
            let callback_target = target.clone();
            let callback_scope = scope.clone();
            let sink = Closure::wrap(Box::new(move |bytes: JsValue, limit: JsValue| {
                let Ok(mut receipt) = callback_capture.try_borrow_mut() else {
                    return false;
                };
                if !query_receiver_current(&callback_mailbox, generation, &callback_target, &callback_scope) {
                    *receipt = QueryCapture::default();
                    return false;
                }
                receipt.accept(query_u32(&limit), || {
                    bytes.dyn_into::<Uint8Array>()
                        .map(|bytes| bytes.to_vec())
                        .map_err(|_| INVALID_RESULT.to_owned())
                });
                true
            }) as Box<dyn FnMut(JsValue, JsValue) -> bool>);
            argument.push(sink.as_ref());
            let response = call(&dispatch, "runQuery", &argument).await;
            drop(sink);
            if mailbox.running.get() != Some(generation) {
                return;
            }
            let current = query_receiver_current(&mailbox, generation, &target, &scope);
            mailbox.running.set(None);
            let captured = std::mem::take(&mut *capture.borrow_mut());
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
                    _ if !current => Err("The selected query session changed. Reopen the query.".into()),
                    _ => decode_query(reply, captured),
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
                let dispatch = self.dispatch.clone();
                let mailbox = self.mailbox.clone();
                spawn_local(async move {
                    let candidate = Rc::new(RefCell::new(None));
                    let callback_candidate = Rc::clone(&candidate);
                    let callback_mailbox = Rc::clone(&mailbox);
                    let callback_id = id.clone();
                    let validator = Closure::wrap(Box::new(move |reply: JsValue| {
                        let Ok(mut receipt) = callback_candidate.try_borrow_mut() else {
                            return false;
                        };
                        accept_opening(
                            || callback_mailbox.latest_open.get() == Some(generation),
                            &mut receipt,
                            || decode_opening(reply, callback_id.clone(), generation),
                        )
                    }) as Box<dyn FnMut(JsValue) -> bool>);
                    let argument = Array::of2(&id.clone().into(), validator.as_ref());
                    let result = call(&dispatch, "openConnection", &argument).await;
                    drop(validator);
                    if mailbox.latest_open.get() != Some(generation) {
                        return;
                    }
                    let decoded = candidate.borrow_mut().take();
                    let catalog = match (decoded, result) {
                        (_, Err(error)) | (Some(Err(error)), _) => Err(error),
                        (Some(Ok(parts)), Ok(scope))
                            if scope.as_string().as_deref() == Some(parts.0.routing_scope()) => Ok(parts),
                        _ => Err(INVALID_CATALOG.into()),
                    };
                    mailbox.push(match catalog {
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
                    });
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
            AdapterJob::PreviewTableRead {
                epoch,
                table,
                bound: Some(target),
                page,
                page_size,
                sort,
                filter,
                structured,
                raw_preview: None,
            } => {
                let read = Read {
                    table,
                    page,
                    page_size,
                    sort,
                    filter,
                };
                let body = self
                    .mailbox
                    .tables
                    .borrow()
                    .as_ref()
                    .ok_or_else(|| UNAVAILABLE.into())
                    .and_then(|session| session.encode_read(&read, Some(&target), structured));
                match body {
                    Ok(body) => self.enqueue("previewTableRead", body, move |result| {
                        Some(AdapterDelivery::TableReadPreview {
                            epoch,
                            result: result.and_then(read_reply_bytes).and_then(|bytes| {
                                serde_json::from_slice(&bytes).map_err(|_| {
                                    "The server returned an invalid SQL preview.".into()
                                })
                            }),
                        })
                    }),
                    Err(error) => self.mailbox.push(AdapterDelivery::TableReadPreview {
                        epoch,
                        result: Err(error),
                    }),
                }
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
        let mut deliveries = self.mailbox.deliveries.take();
        if deliveries
            .iter()
            .any(|delivery| matches!(delivery, AdapterDelivery::ConnectionsListed(_)))
            && self.inventory_request.finish()
        {
            deliveries
                .retain(|delivery| !matches!(delivery, AdapterDelivery::ConnectionsListed(_)));
            self.request_connection_inventory(false);
        }
        deliveries
    }
}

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

fn query_field(reply: &JsValue, field: &str) -> Result<JsValue, String> {
    Reflect::get(reply, &field.into()).map_err(|_| INVALID_RESULT.into())
}

fn query_u32(value: &JsValue) -> Option<u32> {
    value.as_f64()
        .filter(|n| *n >= 0.0 && *n <= f64::from(u32::MAX) && n.fract() == 0.0)
        .map(|n| n as u32)
}

fn query_counter(reply: &JsValue, field: &str) -> Result<u32, String> {
    query_u32(&query_field(reply, field)?).ok_or_else(|| INVALID_RESULT.into())
}

fn query_receiver_current(mailbox: &Mailbox, generation: u32, target: &NativeQueryDatabase, scope: &str) -> bool {
    mailbox.running.get() == Some(generation) && mailbox.tables.try_borrow().ok().is_some_and(|tables| {
        tables.as_ref().and_then(|tables| tables.query_binding(target)) == Some(scope)
    })
}

fn decode_query(reply: JsValue, captured: QueryCapture) -> Result<(NativeQueryPage, QueryExecutionStats), String> {
    if !captured.has_chunks() {
        return Err(NO_RESULT.into());
    }
    let limit = query_counter(&reply, "limit")?;
    let elapsed_ms = u64::from(query_counter(&reply, "elapsedMs")?);
    let truncated = query_field(&reply, "truncated")?
        .as_bool()
        .ok_or(INVALID_RESULT)?;
    let (columns, rows, truncated) = captured.finish(limit, truncated)?;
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
    organization_id: String,
    principal_id: String,
    settings_login_current: Function,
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
    let mut adapter = WebAdapter {
        dispatch,
        open_tool_tab,
        initial_tool,
        mailbox: mailbox.clone(),
        inventory_request: InventoryRequest::default(),
        settings_identity: Rc::new(settings_identity::Identity::new(
            organization_id,
            principal_id,
            settings_login_current,
        )),
    };
    datazen_ui_api::ports::PreferencesPort::refresh_async_language_preference(&mut adapter);
    datazen_ui_api::ports::PreferencesPort::refresh_async_editor_preferences(&mut adapter);
    let app = super::app_with_web_tool(Box::new(adapter), initial_tool);
    let _ = mailbox.app.set(app.handle());
    app.try_run().map_err(|error| JsError::new(&error))
}
