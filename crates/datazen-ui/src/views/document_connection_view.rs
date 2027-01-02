
use std::rc::Rc;

use rune::El;

#[path = "document_connection_view_body.rs"]
mod body;

pub use body::build_body;
pub(crate) use body::build_body_with_filter;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocTab {
    #[default]
    Documents,
    Queries,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub ids: Vec<Option<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryVm {
    pub sql: String,
    pub running: bool,
    pub error: String,
    pub results: Vec<DocResult>,
    pub active_result_idx: usize,
    pub elapsed_ms: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DocumentViewVm {
    pub connection_name: String,
    pub db_session_id: String,
    pub connection_id: String,
    pub database_type: String,
    pub initial_database: Option<String>,

    pub active_tab: DocTab,
    pub host_read_only: bool,
    pub hide_queries: bool,
    pub databases: Vec<String>,
    pub loading_databases: bool,
    pub selected_db: Option<String>,
    pub collections: Vec<String>,
    pub collections_loading: bool,
    pub collection_filter: String,
    pub selected_collection: Option<String>,

    pub filter_text: String,
    pub filter_error: String,
    pub docs_loading: bool,
    pub docs_error: String,
    pub result: Option<DocResult>,
    pub selected_row_idx: Option<usize>,

    pub edit_text: String,
    pub edit_error: String,
    pub mutating: bool,
    pub insert_mode: bool,

    pub query: QueryVm,
}

impl DocumentViewVm {
    pub fn filtered_collections(&self) -> Vec<&String> {
        let needle = self.collection_filter.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return self.collections.iter().collect();
        }
        self.collections
            .iter()
            .filter(|name| name.to_ascii_lowercase().contains(&needle))
            .collect()
    }

    pub fn show_editor(&self) -> bool {
        self.insert_mode || self.selected_row_idx.is_some()
    }

    pub fn has_document_id(&self) -> bool {
        document_id(&self.edit_text).is_some()
    }

    pub fn doc_count(&self) -> usize {
        self.result.as_ref().map_or(0, |result| result.rows.len())
    }

    pub fn initial_database_choice(&self) -> Option<&str> {
        self.initial_database
            .as_deref()
            .filter(|db| self.databases.iter().any(|item| item == db))
            .or_else(|| self.databases.first().map(String::as_str))
    }
}

pub fn document_id(json: &str) -> Option<serde_json::Value> {
    let mut document: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(json).ok()?;
    document.remove("_id").filter(|id| !id.is_null())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocAction {
    Refresh,
    SelectTab(DocTab),
    SelectDb(String),
    SelectCollection(String),
    ApplyFilter,
    InsertNew,
    SaveDocument,
    InsertDocument,
    DeleteDocument,
    CloseEditor,
    SelectRow(usize),
    QueryExecute,
    QuerySqlChanged(String),
    SetActiveResult(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DocEvent {
    SchemaLoaded(Result<Vec<String>, String>),
    CollectionsLoaded(Result<Vec<String>, String>),
    DocumentsLoaded(Result<Option<DocResult>, String>),
    MutationDone(Result<(), String>),
    QueryExecuted(Result<Vec<DocResult>, String>),
}

impl DocumentViewVm {
    pub fn select_db(&mut self, db: String) {
        self.selected_db = Some(db);
        self.selected_collection = None;
        self.result = None;
        self.selected_row_idx = None;
        self.insert_mode = false;
        self.edit_text.clear();
        self.edit_error.clear();
        self.docs_error.clear();
    }

    pub fn select_collection(&mut self, name: String) {
        self.selected_collection = Some(name);
        self.insert_mode = false;
        self.edit_text.clear();
        self.edit_error.clear();
    }

    pub fn open_insert(&mut self) {
        self.selected_row_idx = None;
        self.insert_mode = true;
        self.edit_text = "{}".to_owned();
        self.edit_error.clear();
    }

    pub fn close_editor(&mut self) {
        self.selected_row_idx = None;
        self.insert_mode = false;
        self.edit_text.clear();
        self.edit_error.clear();
    }

    pub fn apply_documents(&mut self, answer: Result<Option<DocResult>, String>) {
        self.docs_loading = false;
        self.filter_error.clear();
        self.docs_error.clear();
        match answer {
            Ok(result) => {
                self.result = result;
                self.selected_row_idx = None;
                self.insert_mode = false;
                self.edit_text.clear();
                self.edit_error.clear();
            }
            Err(message) => {
                self.result = None;
                if message.contains("Filter must be") || message.contains("JSON") {
                    self.filter_error = message;
                } else {
                    self.docs_error = message;
                }
            }
        }
    }

    pub fn apply_event(&mut self, event: DocEvent) {
        match event {
            DocEvent::SchemaLoaded(Ok(databases)) => {
                self.loading_databases = false;
                self.databases = databases;
            }
            DocEvent::SchemaLoaded(Err(_)) => self.loading_databases = false,
            DocEvent::CollectionsLoaded(Ok(collections)) => {
                self.collections_loading = false;
                self.collections = collections;
            }
            DocEvent::CollectionsLoaded(Err(_)) => {
                self.collections_loading = false;
                self.collections.clear();
            }
            DocEvent::DocumentsLoaded(answer) => self.apply_documents(answer),
            DocEvent::MutationDone(Ok(())) => self.mutating = false,
            DocEvent::MutationDone(Err(message)) => {
                self.mutating = false;
                self.edit_error = message;
            }
            DocEvent::QueryExecuted(Ok(results)) => {
                self.query.running = false;
                self.query.error.clear();
                let len = results.len();
                self.query.results = results;
                if self.query.active_result_idx >= len {
                    self.query.active_result_idx = len.saturating_sub(1);
                }
            }
            DocEvent::QueryExecuted(Err(message)) => {
                self.query.running = false;
                self.query.error = message;
            }
        }
    }
}

pub fn build<S: 'static>(
    vm: &DocumentViewVm,
    on_action: Option<Rc<dyn Fn(&mut S, DocAction) + 'static>>,
    dark: bool,
    layer: &mut Vec<El>,
) {
    build_body::<S>(vm, on_action, dark, layer);
}
