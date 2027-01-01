//! Connection-owned create-table draft and driver preview in the workspace.
use crate::state_def::AppState;
use crate::structure_editor::{
    build_structure_change_request::{
        build_structure_change_request, BuildStructureChangeRequestParams,
    },
    draft_defaults::{default_create_columns, empty_column_draft, empty_index_draft},
    PlanStatement, StatementRisk, StructureCapabilities, StructureChangePlan,
    StructureEditorUiConfig,
};
use crate::ui::button::KeyedButton;
use crate::ui::layout::Flexible;
use crate::views::table_structure_editor::{
    self as editor, StructureEditorAction, StructureEditorActionFn, StructureEditorVm,
};
use crate::worker_reply;
use datazen_ui_api::{
    native_create_table::{Column, Index, Preview, Reply, Request, SetupReply},
    NativeQueryToolTarget, TabKind,
};
use rune::{El, Tx};
use std::rc::Rc;

#[derive(Default)]
pub(crate) struct CreateTable {
    pub tab: Option<u32>,
    origin: Option<u32>,
    target: Option<NativeQueryToolTarget>,
    draft: StructureEditorVm,
    schemas: Vec<String>,
    requested_schema: Option<String>,
    schema: Option<String>,
    setup: Option<SetupReply>,
    preview: Option<Reply>,
    submit: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    /// The discard confirmation for a draft that carries user content.
    pub(crate) confirm: crate::hooks::confirm_dialog::ConfirmDialogState,
}

/// Whether the draft carries user content worth confirming before it is
/// lost. A fresh editor starts with the default `id` primary key, one empty
/// column, no table name and no indexes.
pub(crate) fn draft_has_content(draft: &StructureEditorVm) -> bool {
    !draft.table_name.trim().is_empty()
        || !draft.indexes.is_empty()
        || draft.columns.len() > 2
        || draft
            .columns
            .first()
            .is_some_and(|column| column.name != "id")
        || draft
            .columns
            .iter()
            .skip(1)
            .any(|column| !column.name.trim().is_empty())
}

/// Whether the given tab is this flow's editor with a content-bearing draft.
pub(crate) fn tab_draft_has_content(state: &AppState, tab: u32) -> bool {
    state.create_table.tab == Some(tab) && draft_has_content(&state.create_table.draft)
}

/// Ask before the draft is discarded, mirroring React's unsaved-edit guards
/// (`useConfirmDialog`).
pub(crate) fn open_discard_confirmation(
    confirm: &mut crate::hooks::confirm_dialog::ConfirmDialogState,
) {
    confirm.open(crate::hooks::confirm_dialog::ConfirmOptionsVm {
        title: crate::i18n::t("newTable.closeTitle").to_owned(),
        message: crate::i18n::t("newTable.closeMessage").to_owned(),
        confirm_label: Some(crate::i18n::t("common.discard").to_owned()),
        cancel_label: Some(crate::i18n::t("common.cancel").to_owned()),
        ..Default::default()
    });
}

/// The confirmation's promise continuation: only the pending request's id
/// resolves (the host's `answer` contract); `true` discards the draft and
/// closes the tab, `false` keeps editing and returns focus to Cancel.
pub(crate) fn resolve_table_draft_confirmation(
    state: &mut AppState,
    id: u64,
    result: bool,
    tx: &mut Tx,
) {
    if state.create_table.confirm.answer(id, result) != Some(true) {
        return;
    }
    if result {
        if let Some(tab) = state.create_table.tab {
            close(state, tab);
        }
    } else {
        tx.focus("struct-editor-cancel", tx.by_keys() || tx.focus_visible());
    }
}

/// Paint the pending discard confirmation into the workspace's overlay layer.
pub(crate) fn mount_table_draft_confirmation(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    use crate::hooks::confirm_dialog::ConfirmDialogHost;
    let flow = &state.create_table;
    if flow.tab.is_none() || !flow.confirm.is_open() {
        return;
    }
    let id = flow.confirm.pending_id;
    ConfirmDialogHost::<AppState>::new(&flow.confirm)
        .on_resolved_tx(move |state: &mut AppState, result, tx| {
            resolve_table_draft_confirmation(state, id, result, tx);
        })
        .build(dark, layer);
}

pub(crate) fn available(state: &AppState) -> bool {
    state.connect_loading.is_none()
        && state
            .desktop
            .native_query_tool_target()
            .is_some_and(|target| !target.connection_read_only)
}

pub(crate) fn tab_connection(state: &AppState, id: u32) -> Option<&str> {
    if state.create_table.tab != Some(id) {
        return None;
    }
    state
        .create_table
        .target
        .as_ref()
        .map(|target| target.current.connection_id.as_str())
}

pub(crate) fn navigator_available(state: &AppState, database: &str, schema: Option<&str>) -> bool {
    available(state)
        && state
            .desktop
            .native_query_tool_target()
            .is_some_and(|target| {
                target.current.database == database
                    && state.desktop_connection.as_deref() == Some(&target.current.connection_id)
            })
        && state.desktop_catalog.as_ref().is_some_and(|catalog| {
            catalog.databases.iter().any(|entry| {
                entry.name == database
                    && schema.is_none_or(|name| entry.schemas.iter().any(|item| item.name == name))
            })
        })
}

pub(crate) fn open_from_navigator(state: &mut AppState, database: &str, schema: Option<String>) {
    if !navigator_available(state, database, schema.as_deref()) {
        return;
    }
    // The file catalog uses its database name as a display namespace,
    // not as a schema qualifier for the driver.
    let schema = schema.filter(|name| {
        name != database
            || !state
                .desktop
                .native_query_tool_target()
                .is_some_and(|target| state.file_catalog(&target.engine).is_some())
    });
    open_editor(state, schema);
}

pub(crate) fn open(state: &mut AppState) {
    open_editor(state, None);
}

fn open_editor(state: &mut AppState, requested_schema: Option<String>) {
    if !available(state) || state.create_table.draft.executing {
        return;
    }
    let Some(target) = state.desktop.native_query_tool_target() else {
        return;
    };
    if state.create_table.target.as_ref() == Some(&target)
        && state.create_table.requested_schema == requested_schema
    {
        if let Some(tab) = state.create_table.tab {
            if state.select_tab(tab) {
                return;
            }
        }
    }
    if let Some(tab) = state.create_table.tab {
        state.close_tab_now(tab);
    }
    let Ok(setup) = state.desktop.begin_native_create_table(target.clone()) else {
        return;
    };
    let origin = state.tabs.selected().map(|tab| tab.id);
    let Some(tab) = state
        .tabs
        .open(TabKind::Object, crate::i18n::t("common.newTable"))
    else {
        return;
    };
    state.create_table = CreateTable {
        tab: Some(tab),
        origin,
        draft: StructureEditorVm {
            database: Some(target.current.database.clone()),
            ui_config: Some(StructureEditorUiConfig {
                enabled: Some(true),
                default_column_type: "INTEGER".into(),
            }),
            loading: true,
            require_preview: true,
            ..Default::default()
        },
        target: Some(target),
        requested_schema,
        setup: Some(setup),
        ..Default::default()
    };
    state.select_tab(tab);
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let flow = &mut state.create_table;
    let Some(tab) = flow.tab else {
        return false;
    };
    if flow.target != state.desktop.native_query_tool_target() {
        return state.close_tab_now(tab);
    }
    if let Some(result) = worker_reply::structure(&mut flow.setup, tx) {
        flow.draft.loading = false;
        match result {
            Ok(setup) => {
                flow.schemas = setup.schemas;
                if let Some(requested) = &flow.requested_schema {
                    if !flow.schemas.contains(requested) {
                        flow.draft.error = crate::i18n::t("schemaDiff.selectSchema").to_owned();
                        return true;
                    }
                    flow.schemas.retain(|schema| schema == requested);
                }
                if flow.schemas.len() == 1 {
                    flow.schema = flow.schemas.first().cloned();
                }
                flow.draft.caps = Some(StructureCapabilities {
                    create_table: true,
                    alter_primary_key: setup.primary_key,
                    create_index: setup.unique,
                    index_type: !setup.index_methods.is_empty(),
                    index_methods: setup.index_methods,
                    comment: setup.comment,
                    ..Default::default()
                });
                if let Some(config) = &flow.draft.ui_config {
                    flow.draft.columns = default_create_columns(config);
                }
            }
            Err(message) => flow.draft.error = message,
        };
        return true;
    }
    if let Some(result) = worker_reply::structure(&mut flow.submit, tx) {
        match result {
            Ok(()) => {
                let name = flow.draft.table_name.trim().to_owned();
                close(state, tab);
                state.show_result_message(crate::ui::result_message::MessageKind::Success, name);
            }
            Err(message) => {
                flow.draft.executing = false;
                flow.draft.preview_plan = None;
                flow.draft.error = message;
            }
        }
        return true;
    }
    if let Some(result) = worker_reply::structure(&mut flow.preview, tx) {
        flow.draft.previewing = false;
        match result {
            Ok(plan) => {
                flow.draft.preview_plan = Some(StructureChangePlan {
                    statements: plan
                        .statements
                        .into_iter()
                        .map(|sql| PlanStatement {
                            sql,
                            summary: crate::i18n::t("structEditor.createTable").to_owned(),
                            risk: StatementRisk::Additive,
                        })
                        .collect(),
                    warnings: Some(plan.warnings),
                })
            }
            Err(message) => flow.draft.error = message,
        };
        return true;
    }
    false
}

fn close(state: &mut AppState, tab: u32) {
    let origin = state.create_table.origin;
    if state.close_tab_now(tab) {
        if let Some(origin) = origin {
            state.select_tab(origin);
        }
    }
}

fn action(state: &mut AppState, action: StructureEditorAction) {
    let flow = &mut state.create_table;
    match action {
        StructureEditorAction::Cancel | StructureEditorAction::Back if !flow.draft.executing => {
            // A draft with user content asks before it is discarded; a fresh
            // editor closes outright.
            if draft_has_content(&flow.draft) {
                open_discard_confirmation(&mut flow.confirm);
            } else if let Some(tab) = flow.tab {
                close(state, tab);
            }
        }
        StructureEditorAction::AddColumn if flow.draft.can_add_column() => {
            if let Some(config) = &flow.draft.ui_config {
                flow.draft.preview_plan = None;
                flow.draft
                    .columns
                    .push(empty_column_draft(&config.default_column_type));
            }
        }
        StructureEditorAction::AddIndex if flow.draft.can_add_index() => {
            let method = flow
                .draft
                .caps
                .as_ref()
                .and_then(|caps| caps.index_methods.first())
                .map_or("", String::as_str);
            flow.draft.indexes.push(empty_index_draft(method));
            flow.draft.preview_plan = None;
        }
        StructureEditorAction::ClosePreview => flow.draft.preview_plan = None,
        StructureEditorAction::Preview | StructureEditorAction::Execute
            if (action == StructureEditorAction::Preview && flow.draft.can_preview())
                || (action == StructureEditorAction::Execute && flow.draft.can_execute()) =>
        {
            let Some(target) = flow.target.clone() else {
                return;
            };
            if !flow.schemas.is_empty() && flow.schema.is_none() {
                flow.draft.error = crate::i18n::t("schemaDiff.selectSchema").to_owned();
                return;
            }
            if state.desktop.native_query_tool_target().as_ref() != Some(&target) {
                return;
            }
            let draft = build_structure_change_request(BuildStructureChangeRequestParams {
                mode: crate::structure_editor::StructureChangeMode::Create,
                table: flow.draft.table_name.clone(),
                schema: flow.schema.clone(),
                original_columns: Vec::new(),
                current_columns: flow.draft.columns.clone(),
                original_indexes: Vec::new(),
                current_indexes: flow.draft.indexes.clone(),
            });
            let request = Request {
                target,
                table: draft.table,
                schema: draft.schema,
                indexes: draft
                    .current_indexes
                    .into_iter()
                    .map(|index| Index {
                        name: index.name,
                        columns: index.columns,
                        unique: index.is_unique,
                        method: index.index_type,
                    })
                    .collect(),
                columns: draft
                    .current_columns
                    .into_iter()
                    .map(|column| Column {
                        name: column.name,
                        data_type: column.data_type,
                        nullable: column.nullable,
                        default_value: column.default_value,
                        comment: column.comment,
                        primary_key: column.is_primary_key,
                        auto_increment: column.is_auto_increment,
                        unique: column.is_unique,
                    })
                    .collect(),
            };
            flow.draft.error.clear();
            if action == StructureEditorAction::Execute {
                let Some(plan) = &flow.draft.preview_plan else {
                    return;
                };
                let reviewed = Preview {
                    statements: plan
                        .statements
                        .iter()
                        .map(|part| part.sql.clone())
                        .collect(),
                    warnings: plan.warnings.clone().unwrap_or_default(),
                };
                match state.desktop.submit_native_create_table(request, reviewed) {
                    Ok(reply) => {
                        flow.draft.executing = true;
                        flow.submit = Some(reply);
                    }
                    Err(message) => flow.draft.error = message,
                }
                return;
            }
            match state.desktop.preview_native_create_table(request) {
                Ok(reply) => {
                    flow.draft.previewing = true;
                    flow.preview = Some(reply);
                }
                Err(message) => flow.draft.error = message,
            };
        }
        _ => {}
    }
}

pub(crate) fn view(state: &AppState, dark: bool) -> Option<El> {
    let flow = &state.create_table;
    let tab = flow.tab?;
    if state.tabs.selected().map(|tab| tab.id) != Some(tab) {
        return None;
    }
    let k = crate::ui::kit::kit(dark);
    let mut schemas = crate::ui::layout::full_row("create-table-schemas")
        .gap(4.0)
        .flex_wrap();
    for schema in &flow.schemas {
        let id = schema.clone();
        schemas = schemas.child(
            crate::ui::button::regular(
                schema.clone(),
                if flow.schema.as_ref() == Some(schema) {
                    rune_kit::ButtonVariant::Neutral
                } else {
                    rune_kit::ButtonVariant::Ghost
                },
            )
            .disabled(flow.draft.previewing || flow.draft.executing)
            .on_press(move |state: &mut AppState| {
                if state.create_table.tab == Some(tab) && !state.create_table.draft.previewing {
                    state.create_table.schema = Some(id.clone());
                    state.create_table.draft.preview_plan = None;
                    state.create_table.draft.error.clear();
                }
            })
            .build_keyed(k, format!("create-table-schema-{schema}")),
        );
    }
    let on_action: Option<StructureEditorActionFn<AppState>> =
        Some(Rc::new(move |state, event| {
            if state.create_table.tab == Some(tab) {
                action(state, event);
            }
        }));
    let mut views = Vec::new();
    editor::build(
        &flow.draft,
        &on_action,
        Some(Rc::new(|state: &mut AppState| {
            &mut state.create_table.draft
        })),
        dark,
        &mut views,
    );
    Some(
        crate::ui::layout::full_column("native-create-table")
            .fit_height()
            .children((!flow.schemas.is_empty()).then_some(schemas))
            .children(views),
    )
}

#[cfg(test)]
mod tests;
