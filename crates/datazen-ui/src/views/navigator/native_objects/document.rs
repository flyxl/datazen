use crate::ui::field::FieldFrame;
use std::rc::Rc;

use crate::ui::layout::Flexible;
use datazen_ui_api::{
    native_navigator_objects::{Attachment, DocumentChange, Operation, Pending, Reply},
    TabKind,
};
use rune::{El, Key, TextEdit};
use rune_kit::TextArea;
use serde_json::{Map, Value};

use super::{begin, receive, WORKER_STOPPED};
use crate::{
    hooks::confirm_dialog::{ConfirmDialogHost, ConfirmDialogState, ConfirmOptionsVm},
    i18n::t,
    state_def::AppState,
    ui::confirm_dialog::ConfirmKind,
    ui::field::TextField,
    views::document_connection_view::{
        build_body_with_filter, DocAction, DocResult, DocumentViewVm,
    },
};

pub(super) struct Panel {
    pub tab: u32,
    owner: Attachment,
    vm: DocumentViewVm,
    request: Option<Pending>,
    query_request: Option<(Pending, std::time::Instant)>,
    query_editor_height: f32,
    rows: Vec<Vec<Value>>,
    confirm: ConfirmDialogState,
    reviewed_id: Option<Value>,
}

fn collections(state: &AppState, database: &str) -> Vec<String> {
    state
        .connection.desktop_catalog
        .as_ref()
        .and_then(|catalog| catalog.databases.iter().find(|node| node.name == database))
        .into_iter()
        .flat_map(|node| &node.schemas)
        .flat_map(|schema| &schema.tables)
        .cloned()
        .collect()
}

pub(crate) fn open(state: &mut AppState, database: &str, collection: &str) -> bool {
    let Some(owner) = state
        .connection.navigator_objects
        .current(state)
        .filter(|owner| owner.document_reads)
        .cloned()
    else {
        return false;
    };
    let tables = collections(state, database);
    if !tables.iter().any(|name| name == collection) {
        return true;
    }
    if let Some(panel) = state.connection.navigator_objects.document.as_ref() {
        let id = panel.tab;
        if panel.owner == owner && state.select_tab(id) {
            choose(state, database, collection);
            return true;
        }
        state.close_tab_now(id);
    }
    let title = crate::i18n::with_language(state.builtin_language(), || {
        t("docView.documents").to_owned()
    });
    let Some(tab) = state.tabs.open(TabKind::Object, &title) else {
        return true;
    };
    let databases = state
        .connection.desktop_catalog
        .as_ref()
        .map(|catalog| {
            catalog
                .databases
                .iter()
                .map(|node| node.name.clone())
                .collect()
        })
        .unwrap_or_default();
    let connection_name = state
        .visible_profile(&owner.connection)
        .map(|profile| profile.name.clone())
        .unwrap_or_default();
    state.connection.navigator_objects.document_filter = TextEdit::new("{}");
    state.connection.navigator_objects.document_query = TextEdit::new("");
    state.connection.navigator_objects.document = Some(Panel {
        tab,
        vm: DocumentViewVm {
            connection_name,
            database_type: owner.engine.clone(),
            host_read_only: !owner.document_writes,
            databases,
            ..Default::default()
        },
        owner,
        request: None,
        query_request: None,
        query_editor_height: 84.0,
        rows: Vec::new(),
        confirm: ConfirmDialogState::default(),
        reviewed_id: None,
    });
    state.select_tab(tab);
    choose(state, database, collection);
    true
}

fn choose(state: &mut AppState, database: &str, collection: &str) {
    let tables = collections(state, database);
    let Some(panel) = state.connection.navigator_objects.document.as_mut() else {
        return;
    };
    if panel.vm.mutating || panel.confirm.is_open() {
        return;
    }
    panel.vm.select_db(database.to_owned());
    panel.vm.collections = tables;
    panel.rows.clear();
    panel.query_request = None;
    panel.vm.query = Default::default();
    panel.request = None;
    panel.vm.docs_loading = false;
    if panel.vm.collections.iter().any(|table| table == collection) {
        panel.vm.select_collection(collection.to_owned());
        load(state);
    }
}

fn load(state: &mut AppState) {
    let Some(panel) = state.connection.navigator_objects.document.as_mut() else {
        return;
    };
    if panel.vm.mutating || panel.confirm.is_open() {
        return;
    }
    let (Some(database), Some(collection)) = (
        panel.vm.selected_db.clone(),
        panel.vm.selected_collection.clone(),
    ) else {
        return;
    };
    let filter = state.connection.navigator_objects.document_filter.text.trim();
    let parsed = if filter.is_empty() {
        Ok(Map::new())
    } else {
        serde_json::from_str(filter)
    };
    let Ok(filter) = parsed else {
        panel.vm.filter_error = "Filter must be a JSON object.".into();
        return;
    };
    let pending = begin(
        state,
        Operation::FindDocuments {
            database,
            collection,
            filter,
            pipeline: None,
            limit: 50,
        },
    );
    if let Some(panel) = state.connection.navigator_objects.document.as_mut() {
        panel.vm.filter_error.clear();
        panel.vm.docs_error.clear();
        panel.vm.close_editor();
        panel.vm.result = None;
        panel.rows.clear();
        panel.vm.docs_loading = pending.is_ok();
        panel.vm.docs_error = pending.as_ref().err().cloned().unwrap_or_default();
        panel.request = pending.ok();
    }
}

pub(super) fn pending(panel: &Panel) -> bool {
    panel.request.is_some() || panel.query_request.is_some()
}

pub(super) fn poll(state: &mut AppState) -> bool {
    let Some(panel) = state.connection.navigator_objects.document.as_mut() else {
        return false;
    };
    let query_changed = poll_query(panel);
    let Some(reply) = panel.request.as_ref().and_then(receive) else {
        return query_changed;
    };
    panel.request = None;
    let mutation = std::mem::take(&mut panel.vm.mutating);
    match reply {
        Ok(Reply::Documents { columns, rows }) => {
            panel
                .vm
                .apply_documents(Ok(Some(display_result(columns, &rows))));
            panel.rows = rows;
        }
        Ok(Reply::DocumentChanged) if mutation => load(state),
        Err(error) if mutation => panel.vm.edit_error = error,
        Err(error) => panel.vm.apply_documents(Err(error)),
        _ => panel.vm.apply_documents(Err(WORKER_STOPPED.to_owned())),
    }
    true
}

fn display_result(columns: Vec<String>, rows: &[Vec<Value>]) -> DocResult {
    let rows = rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|value| {
                    value
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| value.to_string())
                })
                .collect()
        })
        .collect();
    DocResult {
        columns,
        rows,
        ids: Vec::new(),
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct DocumentQuery {
    database: Option<String>,
    collection: Option<String>,
    filter: Option<Map<String, Value>>,
    pipeline: Option<Vec<Map<String, Value>>>,
    limit: Option<u32>,
}

fn execute_query(state: &mut AppState) {
    let Some(panel) = state.connection.navigator_objects.document.as_mut() else {
        return;
    };
    let (Some(database), Some(collection)) = (
        panel.vm.selected_db.clone(),
        panel.vm.selected_collection.clone(),
    ) else {
        return;
    };
    if panel.query_request.is_some() {
        return;
    }
    panel.vm.query = Default::default();
    let text = state.connection.navigator_objects.document_query.text.trim();
    let Some(query) = serde_json::from_str::<Value>(text)
        .ok()
        .filter(Value::is_object)
        .and_then(|value| serde_json::from_value::<DocumentQuery>(value).ok())
    else {
        panel.vm.query.error = "Enter a MongoDB query as a JSON object.".into();
        return;
    };
    if query
        .database
        .as_ref()
        .is_some_and(|name| name != &database)
        || query
            .collection
            .as_ref()
            .is_some_and(|name| name != &collection)
    {
        panel.vm.query.error = "The query must use the selected database and collection.".into();
        return;
    }
    if query.filter.is_some() && query.pipeline.is_some() {
        panel.vm.query.error = "Use either a find filter or an aggregation pipeline.".into();
        return;
    }
    let limit = query.limit.unwrap_or(50);
    if !(1..=50).contains(&limit) {
        panel.vm.query.error = "The query limit must be between 1 and 50.".into();
        return;
    }
    let started = std::time::Instant::now();
    let request = begin(
        state,
        Operation::FindDocuments {
            database,
            collection,
            filter: query.filter.unwrap_or_default(),
            pipeline: query.pipeline,
            limit,
        },
    );
    if let Some(panel) = state.connection.navigator_objects.document.as_mut() {
        match request {
            Ok(request) => {
                panel.query_request = Some((request, started));
                panel.vm.query.running = true;
            }
            Err(error) => panel.vm.query.error = error,
        }
    }
}

fn poll_query(panel: &mut Panel) -> bool {
    let Some((request, started)) = panel.query_request.as_ref() else {
        return false;
    };
    let Some(reply) = receive(request) else {
        return false;
    };
    panel.vm.query.elapsed_ms = i64::try_from(started.elapsed().as_millis()).ok();
    panel.query_request = None;
    panel.vm.query.running = false;
    match reply {
        Ok(Reply::Documents { columns, rows }) => {
            panel.vm.query.results.push(display_result(columns, &rows));
        }
        Err(error) => panel.vm.query.error = error,
        _ => panel.vm.query.error = WORKER_STOPPED.to_owned(),
    }
    true
}

fn selected_document_id(panel: &Panel) -> Option<Value> {
    let id_column = panel
        .vm
        .result
        .as_ref()?
        .columns
        .iter()
        .position(|column| column == "_id")?;
    panel
        .rows
        .get(panel.vm.selected_row_idx?)?
        .get(id_column)
        .filter(|id| !id.is_null())
        .cloned()
}

fn submit(state: &mut AppState, change: DocumentChange) {
    let Some(panel) = state.connection.navigator_objects.document.as_ref() else {
        return;
    };
    if !panel.owner.document_writes || panel.request.is_some() {
        return;
    }
    let (Some(database), Some(collection)) = (
        panel.vm.selected_db.clone(),
        panel.vm.selected_collection.clone(),
    ) else {
        return;
    };
    let result = begin(
        state,
        Operation::MutateDocument {
            database,
            collection,
            change,
        },
    );
    if let Some(panel) = state.connection.navigator_objects.document.as_mut() {
        panel.vm.edit_error = result.as_ref().err().cloned().unwrap_or_default();
        panel.vm.mutating = result.is_ok();
        panel.request = result.ok();
    }
}

fn submit_draft(state: &mut AppState, insert: bool) {
    let Some(panel) = state.connection.navigator_objects.document.as_mut() else {
        return;
    };
    if !panel.owner.document_writes || panel.vm.insert_mode != insert {
        return;
    }
    let Ok(fields) =
        serde_json::from_str::<Map<String, Value>>(&state.connection.navigator_objects.document_editor.text)
    else {
        panel.vm.edit_error = "Document must be a JSON object.".into();
        return;
    };
    let change = if insert {
        DocumentChange::Insert(fields)
    } else {
        let Some(id) = selected_document_id(panel) else {
            return;
        };
        if fields.get("_id") != Some(&id) {
            panel.vm.edit_error = t("docView.idImmutable").to_owned();
            return;
        }
        let Ok(original) = serde_json::from_str::<Map<String, Value>>(&panel.vm.edit_text) else {
            panel.vm.edit_error = "The original document is unavailable.".into();
            return;
        };
        let fields: Map<_, _> = fields
            .into_iter()
            .filter(|(key, value)| key != "_id" && original.get(key) != Some(value))
            .collect();
        if fields.is_empty() {
            panel.vm.edit_error.clear();
            return;
        }
        DocumentChange::Update { id, fields }
    };
    submit(state, change);
}

pub(crate) fn confirmation_active(state: &AppState) -> bool {
    state
        .connection.navigator_objects
        .document
        .as_ref()
        .is_some_and(|panel| {
            panel.confirm.is_open()
                && state.tabs.selected().map(|item| item.id) == Some(panel.tab)
                && state.connection.navigator_objects.current(state) == Some(&panel.owner)
        })
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if !confirmation_active(state) {
        return;
    }
    let Some(panel) = state.connection.navigator_objects.document.as_ref() else {
        return;
    };
    let tab = panel.tab;
    let request = panel.confirm.pending_id;
    ConfirmDialogHost::new(&panel.confirm)
        .on_resolved(move |state, accepted| {
            if !confirmation_active(state) {
                return;
            }
            let Some(panel) = state.connection.navigator_objects.document.as_mut() else {
                return;
            };
            if panel.tab != tab || panel.confirm.answer(request, accepted).is_none() {
                return;
            }
            if let Some(id) = panel.reviewed_id.take().filter(|_| accepted) {
                submit(state, DocumentChange::Delete { id });
            }
        })
        .build(dark, layer);
}

pub(super) fn view(state: &AppState, dark: bool) -> Option<El> {
    let panel = state.connection.navigator_objects.document.as_ref()?;
    let tab = panel.tab;
    if state.tabs.selected()?.id != tab
        || state.connection.navigator_objects.current(state) != Some(&panel.owner)
    {
        return None;
    }
    let filter = TextField::standard("doc-view-filter", &state.connection.navigator_objects.document_filter)
        .width(220.0)
        .shrink()
        .on_edit(rune::edit_access(|state: &mut AppState| {
            &mut state.connection.navigator_objects.document_filter
        }))
        .build(dark);
    let editor = panel.owner.document_writes.then(|| {
        TextField::standard(
            "doc-view-detail-edit",
            &state.connection.navigator_objects.document_editor,
        )
        .height(200.0)
        .grow()
        .disabled(panel.vm.mutating)
        .on_edit(rune::edit_access(|state: &mut AppState| {
            &mut state.connection.navigator_objects.document_editor
        }))
        .build(dark)
    });
    let action = Rc::new(move |state: &mut AppState, action| {
        let Some(panel) = state.connection.navigator_objects.document.as_ref() else {
            return;
        };
        if state.tabs.selected().map(|item| item.id) != Some(tab)
            || panel.tab != tab
            || state.connection.navigator_objects.current(state) != Some(&panel.owner)
        {
            return;
        }
        if panel.vm.mutating || panel.confirm.is_open() {
            return;
        }
        match action {
            DocAction::SelectTab(tab) => {
                if let Some(panel) = state.connection.navigator_objects.document.as_mut() {
                    panel.vm.active_tab = tab;
                }
            }
            DocAction::QueryExecute => execute_query(state),
            DocAction::Refresh | DocAction::ApplyFilter => load(state),
            DocAction::SelectDb(database) if panel.vm.databases.contains(&database) => {
                choose(state, &database, "");
            }
            DocAction::SelectCollection(collection) => {
                if let Some(database) = panel.vm.selected_db.clone() {
                    choose(state, &database, &collection);
                }
            }
            DocAction::SelectRow(index) => {
                if let Some(panel) = state.connection.navigator_objects.document.as_mut() {
                    if let Some((row, result)) = panel.rows.get(index).zip(panel.vm.result.as_ref())
                    {
                        let document: Map<_, _> = result
                            .columns
                            .iter()
                            .cloned()
                            .zip(row.iter().cloned())
                            .collect();
                        panel.vm.edit_text =
                            serde_json::to_string_pretty(&document).unwrap_or_default();
                        state.connection.navigator_objects.document_editor =
                            TextEdit::new(panel.vm.edit_text.clone());
                        panel.vm.selected_row_idx = Some(index);
                    }
                }
            }
            DocAction::InsertNew if panel.owner.document_writes => {
                state.connection.navigator_objects.document_editor = TextEdit::new("{}");
                if let Some(panel) = state.connection.navigator_objects.document.as_mut() {
                    panel.vm.open_insert();
                }
            }
            DocAction::InsertDocument => submit_draft(state, true),
            DocAction::SaveDocument => submit_draft(state, false),
            DocAction::DeleteDocument if panel.owner.document_writes && panel.request.is_none() => {
                let (Some(id), Some(database), Some(collection)) = (
                    selected_document_id(panel),
                    &panel.vm.selected_db,
                    &panel.vm.selected_collection,
                ) else {
                    return;
                };
                let message = format!("{database}.{collection}\n_id {id}");
                if let Some(panel) = state.connection.navigator_objects.document.as_mut() {
                    panel.confirm.open(ConfirmOptionsVm {
                        title: t("common.delete").to_owned(),
                        message,
                        kind: ConfirmKind::Warning,
                        ..Default::default()
                    });
                    panel.reviewed_id = Some(id);
                }
            }
            DocAction::CloseEditor => {
                if let Some(panel) = state.connection.navigator_objects.document.as_mut() {
                    panel.vm.close_editor();
                }
            }
            _ => {}
        }
    });
    let execute = Rc::clone(&action);
    let scope = panel
        .vm
        .selected_db
        .as_deref()
        .zip(panel.vm.selected_collection.as_deref());
    let k = crate::ui::kit::kit(dark);
    let query_editor = rune::col()
        .fit_width()
        .h_frac(0.3)
        .min_h(100.0)
        .children(scope.map(|(database, collection)| {
            rune::text(format!("{database}.{collection}")).color(k.c.text_muted)
        }))
        .child(
            crate::ui::layout::pane("doc-view-query-editor-frame")
                .on_layout(move |state: &mut AppState, [_, _, _, height]| {
                    if let Some(panel) = state
                        .connection.navigator_objects
                        .document
                        .as_mut()
                        .filter(|panel| panel.tab == tab)
                    {
                        panel.query_editor_height = height;
                    }
                })
                .child(
                    TextArea::new(&state.connection.navigator_objects.document_query)
                        .rows(3)
                        .max_height(panel.query_editor_height)
                        .scroll_bar(true)
                        .placeholder(
                            r#"{"collection":"orders","filter":{"state":"paid"},"limit":20}"#,
                        )
                        .on_edit(rune::edit_access(|state: &mut AppState| {
                            &mut state.connection.navigator_objects.document_query
                        }))
                        .on_key(move |state: &mut AppState, event, _| {
                            if event.key != Key::Enter || !event.mods.cmd {
                                return false;
                            }
                            execute(state, DocAction::QueryExecute);
                            true
                        })
                        .plain()
                        .build(k)
                        .field_frame(k, state.connection.navigator_objects.document_query.focused)
                        .key("doc-view-query-editor")
                        .fit_width()
                        .grow(1.0),
                ),
        );

    let mut views = Vec::new();
    build_body_with_filter(
        &panel.vm,
        Some(action),
        Some(filter),
        editor,
        Some(query_editor),
        dark,
        &mut views,
    );
    views.pop()
}
