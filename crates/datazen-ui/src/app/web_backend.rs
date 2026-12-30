//! Browser jobs for the shared Rune connection list, workspace and query editor.

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use datazen_ui_api::{
    AdapterDelivery, AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionProfile,
    DesktopAdapter, NativeQueryPage, QueryExecutionStats, TablePage,
};
use js_sys::{Function, Promise};
use serde::Deserialize;
use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{spawn_local, JsFuture};

use crate::AppState;

const UNAVAILABLE: &str = "This operation is unavailable in Rune Web.";
const INVALID_RESULT: &str = "The server returned an invalid query result.";

#[derive(Default)]
struct Mailbox {
    deliveries: RefCell<Vec<AdapterDelivery>>,
    app: OnceCell<rune::AppHandle<AppState>>,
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
        deliver: impl FnOnce(Result<String, String>) -> Option<AdapterDelivery> + 'static,
    ) {
        let dispatch = self.dispatch.clone();
        let mailbox = self.mailbox.clone();
        spawn_local(async move {
            let result = call(&dispatch, operation, &argument).await;
            if let Some(delivery) = deliver(result) {
                mailbox.deliveries.borrow_mut().push(delivery);
                if let Some(app) = mailbox.app.get() {
                    app.wake();
                }
            }
        });
    }
}

async fn call(dispatch: &Function, operation: &str, argument: &str) -> Result<String, String> {
    let promise = dispatch
        .call2(&JsValue::UNDEFINED, &operation.into(), &argument.into())
        .map_err(browser_error)?;
    let reply = JsFuture::from(Promise::resolve(&promise))
        .await
        .map_err(browser_error)?;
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

datazen_ui_api::default_desktop_ports!(WebAdapter, except ApplicationPort);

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
        if !self.listing_pending {
            self.listing_pending = true;
            self.enqueue("listConnections", String::new(), |result| {
                let result = result.and_then(|reply| {
                    serde_json::from_str::<Vec<ConnectionReply>>(&reply)
                        .map(|rows| rows.into_iter().map(ConnectionProfile::from).collect())
                        .map_err(|_| "The server returned an invalid connection list.".into())
                });
                Some(AdapterDelivery::ConnectionsListed(result))
            });
        }
        true
    }

    fn release_workspace_session(&mut self) {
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

impl DesktopAdapter for WebAdapter {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        match job {
            AdapterJob::OpenConnection { generation, id } => {
                let is_key_value = self
                    .connections
                    .iter()
                    .any(|profile| profile.id == id && profile.uses_kv_workbench());
                let id_arg = id.clone();
                if is_key_value {
                    self.mailbox
                        .deliveries
                        .borrow_mut()
                        .push(AdapterDelivery::ConnectionOpened {
                            generation,
                            id,
                            catalog: Err("Rune Web currently opens SQL connections.".into()),
                        });
                    return true;
                }
                self.enqueue("openConnection", id_arg, move |result| {
                    Some(AdapterDelivery::ConnectionOpened {
                        generation,
                        id,
                        // The server session is live. Catalog browsing is a separate capability.
                        catalog: result.map(|_| Catalog {
                            databases: Vec::new(),
                        }),
                    })
                });
            }
            AdapterJob::RunQuery { generation, sql } => {
                self.enqueue("runQuery", sql, move |result| {
                    let result = result.and_then(|reply| decode_query(&reply));
                    let (page, execution_stats) = match result {
                        Ok((page, stats)) => (Ok(page), Some(stats)),
                        Err(error) => (Err(error), None),
                    };
                    Some(AdapterDelivery::QueryPage {
                        generation,
                        page,
                        execution_stats,
                        artifact: None,
                        published: None,
                        native_block_reason: None,
                    })
                });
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

#[derive(Deserialize)]
struct ConnectionReply {
    id: String,
    name: String,
    engine: String,
    host: Option<String>,
}

impl From<ConnectionReply> for ConnectionProfile {
    fn from(reply: ConnectionReply) -> Self {
        Self {
            id: reply.id,
            name: reply.name,
            engine: reply.engine,
            host: reply.host,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct QueryReply {
    chunks: Vec<String>,
    elapsed_ms: u64,
    limit: u32,
    truncated: bool,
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

fn decode_query(reply: &str) -> Result<(NativeQueryPage, QueryExecutionStats), String> {
    let reply: QueryReply = serde_json::from_str(reply).map_err(|_| INVALID_RESULT)?;
    if reply.chunks.is_empty() {
        return Err("The server did not publish a query result.".into());
    }
    let mut columns = Vec::new();
    let mut rows = Vec::new();
    let mut truncated = reply.truncated;
    for chunk in reply.chunks {
        let chunk: Chunk = serde_json::from_str(&chunk).map_err(|_| INVALID_RESULT)?;
        let output = chunk.output;
        if output.statement_index != 0 {
            return Err("Rune Web displays one SQL statement at a time.".into());
        }
        if !output.columns.is_empty() {
            columns = output.columns;
        }
        let remaining = (reply.limit as usize).saturating_sub(rows.len());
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
    let null_cells = rows
        .iter()
        .map(|row| row.iter().map(Value::is_null).collect())
        .collect();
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
                page_size: reply.limit,
                total_rows,
                sort: None,
                filter: None,
                primary_key: Vec::new(),
                read_only: Some("Rune Web query results are read-only.".into()),
            },
            column_types,
            null_cells,
        },
        QueryExecutionStats {
            affected_rows: None,
            elapsed_ms: reply.elapsed_ms,
            truncated_to: truncated.then_some(reply.limit),
            native_chart_ready: false,
        },
    ))
}

fn display_cell(cell: Value) -> String {
    match cell {
        Value::String(text) => text,
        Value::Null => "NULL".into(),
        other => other.to_string(),
    }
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
