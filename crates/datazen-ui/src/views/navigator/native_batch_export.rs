use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::{atomic::Ordering, mpsc::TryRecvError};
use std::time::Duration;

use datazen_ui_api::native_batch_export::{Job, Outcome, Relation, Request, Spec};
use datazen_ui_api::native_navigator_objects::Attachment;
use datazen_ui_api::NativeStructureTarget;
use rune::{El, FileDialogOptions, FileDialogResult, PointerPress, Tx};

use crate::components::connection::batch_export_dialog::{
    BatchExportDialog, BatchExportStatus, BatchExportVm, ExportProgress, ExportRequest,
};
use crate::i18n::t;
use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::{
    kit::kit,
    menu::{context_menu, Item},
};

const POLL_INTERVAL: Duration = Duration::from_millis(25);
const DIALOG_KEY: &str = "batch-export-dialog";
const TOOLBAR_OPENER: &str = "conn-toolbar-export";

pub(crate) mod single;

#[derive(Clone)]
pub(crate) struct Scope {
    pub database: String,
    pub schema: Option<String>,
    pub table: Option<String>,
}

#[derive(Default)]
pub(crate) struct NativeBatchExport {
    vm: BatchExportVm,
    owner: Option<Attachment>,
    relations: HashMap<String, Relation>,
    selected_names: Vec<String>,
    job: Option<Job>,
    menu: Option<Menu>,
    epoch: u64,
    opener: Option<(String, bool)>,
    keyboard_submit: bool,
}

struct Menu {
    point: PointerPress,
    scope: Scope,
    owner: Attachment,
    lease: Rc<()>,
    opener: String,
}

fn owner(state: &AppState) -> Option<Attachment> {
    context_owner(state).filter(|owner| owner.batch_export)
}

fn context_owner(state: &AppState) -> Option<Attachment> {
    if state.active != Section::Workspace || state.query.sql_close_request.is_some() {
        return None;
    }
    state.connection.navigator_objects.current(state).cloned()
}

fn relations(state: &AppState, scope: &Scope) -> Vec<Relation> {
    let Some(database) = state.connection.desktop_catalog.as_ref().and_then(|catalog| {
        catalog
            .databases
            .iter()
            .find(|database| database.name == scope.database)
    }) else {
        return Vec::new();
    };
    let preferences = super::super::navigation::saved_object_filter::projection(state);
    if preferences
        .is_some_and(|prefs| !datazen_ui_api::should_show_database(&scope.database, prefs))
    {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    database
        .schemas
        .iter()
        .filter(|schema| {
            scope
                .schema
                .as_ref()
                .is_none_or(|value| value == &schema.name)
                && preferences
                    .is_none_or(|prefs| datazen_ui_api::should_show_schema(&schema.name, prefs))
        })
        .flat_map(|schema| {
            let clicked_view = scope
                .table
                .as_ref()
                .filter(|value| schema.views.contains(value));
            schema
                .tables
                .iter()
                .chain(clicked_view)
                .filter(|name| {
                    super::super::navigation::saved_object_filter::shows_relation(
                        state,
                        &scope.database,
                        &schema.name,
                        name,
                    )
                })
                .map(|name| Relation {
                    schema: schema.name.clone(),
                    name: name.clone(),
                })
        })
        .filter(|relation| seen.insert(relation.clone()))
        .collect()
}

pub(crate) fn available(state: &AppState, scope: &Scope) -> bool {
    owner(state).is_some() && !relations(state, scope).is_empty()
}

fn toolbar_scope(state: &AppState) -> Option<Scope> {
    let owner = owner(state)?;
    let catalog = state.connection.desktop_catalog.as_ref()?;
    if let Some(target) = state.selected_bound_table() {
        if !state.bound_structure_is_current(target) {
            return None;
        }
        return Some(Scope {
            database: target.database.clone(),
            schema: Some(target.schema.clone()),
            table: Some(target.table.clone()),
        });
    }
    if let Some(table) = state.selected_table() {
        let mut paths = super::port_host::relation_paths(catalog, &table);
        let (database, schema) = paths.next()?;
        if paths.next().is_some() {
            return None;
        }
        return Some(Scope {
            database: database.to_owned(),
            schema: Some(schema.to_owned()),
            table: Some(table.clone()),
        });
    }
    let database = state
        .query_database_target()
        .filter(|target| target.connection_id == owner.connection)
        .map(|target| target.database)
        .or(owner.default_database)?;
    Some(Scope {
        database,
        schema: None,
        table: None,
    })
}

pub(crate) fn toolbar_available(state: &AppState) -> bool {
    toolbar_scope(state).is_some_and(|scope| available(state, &scope))
}

pub(crate) fn open_toolbar(state: &mut AppState, tx: &mut Tx) {
    if let Some(scope) = toolbar_scope(state) {
        open(state, scope, TOOLBAR_OPENER, tx);
    }
}

pub(crate) fn open(state: &mut AppState, scope: Scope, opener: &str, tx: &mut Tx) {
    if active(state) || single::active(state) {
        return;
    }
    let Some(owner) = owner(state) else { return };
    let all = relations(state, &scope);
    if all.is_empty() {
        return;
    }
    let mut counts = HashMap::new();
    for relation in &all {
        *counts.entry(relation.name.clone()).or_insert(0u32) += 1;
    }
    let export = &mut state.connection.native_batch_export;
    let mut tables = Vec::with_capacity(all.len());
    let mut initial_selected = Vec::new();
    for relation in all {
        let raw = if counts.get(&relation.name) == Some(&1) {
            relation.name.clone()
        } else {
            format!("{} · {}", relation.schema, relation.name)
        };
        let mut key = raw.clone();
        let mut serial = 1;
        while export.relations.contains_key(&key) {
            serial += 1;
            key = format!("{raw} ({serial})");
        }
        if scope.table.as_ref() == Some(&relation.name)
            && (scope.schema.is_some() || counts.get(&relation.name) == Some(&1))
        {
            initial_selected.push(key.clone());
        }
        tables.push(key.clone());
        export.relations.insert(key, relation);
    }
    export.epoch = export.epoch.wrapping_add(1);
    export.vm = BatchExportVm {
        open: true,
        verified_sql_update_available: state.desktop.supports_verified_sql_update_export(),
        open_epoch: export.epoch,
        db_session_id: owner.attachment_token.clone(),
        database_type: Some(owner.engine.clone()),
        database: Some(scope.database),
        schema: scope.schema,
        tables,
        initial_selected,
        ..Default::default()
    };
    export.vm.reset_on_open();
    export.owner = Some(owner);
    export.menu = None;
    let ring = tx.by_keys() || tx.focus_visible();
    export.opener = Some((opener.to_owned(), ring));
    state.connection.navigator_connection_menu = None;
    state.connection.navigator_table_structure_menu = None;
    tx.focus(format!("{DIALOG_KEY}-close"), ring);
}

pub(crate) fn active(state: &AppState) -> bool {
    state.connection.native_batch_export.vm.open
}

pub(crate) fn clear(state: &mut AppState) {
    let export = &mut state.connection.native_batch_export;
    if let Some(job) = &export.job {
        job.cancel.store(true, Ordering::SeqCst);
    }
    let epoch = export.epoch.wrapping_add(1);
    *export = NativeBatchExport {
        epoch,
        ..Default::default()
    };
}

fn migration_scope_available(state: &AppState, scope: &Scope) -> bool {
    use super::super::navigation::{migration_menu, saved_object_filter};

    if scope.table.is_some() || !migration_menu::available(state) {
        return false;
    }
    let preferences = saved_object_filter::projection(state);
    if preferences
        .is_some_and(|prefs| !datazen_ui_api::should_show_database(&scope.database, prefs))
    {
        return false;
    }
    state.connection.desktop_catalog.as_ref().is_some_and(|catalog| {
        catalog.databases.iter().any(|database| {
            database.name == scope.database
                && scope.schema.as_ref().is_none_or(|name| {
                    preferences.is_none_or(|prefs| datazen_ui_api::should_show_schema(name, prefs))
                        && database.schemas.iter().any(|schema| schema.name == *name)
                })
        })
    })
}

fn create_table_available(state: &AppState, scope: &Scope) -> bool {
    scope.table.is_none()
        && crate::native_create_table::navigator_available(
            state,
            &scope.database,
            scope.schema.as_deref(),
        )
}

fn schema_er_available(state: &AppState, scope: &Scope) -> bool {
    scope.table.is_none()
        && scope
            .schema
            .as_ref()
            .is_some_and(|schema| state.navigator_schema_er_available(&scope.database, schema))
}

fn sql_file_target(
    state: &AppState,
    scope: &Scope,
    owner: &Attachment,
) -> Option<datazen_ui_api::WorkspaceSqlFileTarget> {
    if scope.table.is_some() {
        return None;
    }
    crate::app::native_workspace_sql_file::target(state, &owner.connection, &scope.database)
}

fn menu_available(state: &AppState, scope: &Scope) -> bool {
    available(state, scope)
        || migration_scope_available(state, scope)
        || create_table_available(state, scope)
        || schema_er_available(state, scope)
        || context_owner(state)
            .and_then(|owner| sql_file_target(state, scope, &owner))
            .is_some()
}

pub(crate) fn bind(state: &AppState, row: El, scope: Scope, opener: &str) -> El {
    if !menu_available(state, &scope) {
        return row;
    }
    let Some(shown) = context_owner(state) else {
        return row;
    };
    let opener = opener.to_owned();
    row.on_secondary_press(move |state: &mut AppState, point, _| {
        if context_owner(state).as_ref() == Some(&shown) && menu_available(state, &scope) {
            state.connection.navigator_connection_menu = None;
            state.connection.navigator_table_structure_menu = None;
            state.connection.native_batch_export.menu = Some(Menu {
                point,
                scope: scope.clone(),
                owner: shown.clone(),
                lease: Rc::new(()),
                opener: opener.clone(),
            });
        }
    })
}

pub(crate) fn menu_label() -> String {
    format!("{}…", t("batchExport.title"))
}

fn mount_menu(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(menu) = &state.connection.native_batch_export.menu else {
        return;
    };
    if context_owner(state).as_ref() != Some(&menu.owner) {
        return;
    }
    let export_available = available(state, &menu.scope);
    let migration_available = migration_scope_available(state, &menu.scope);
    let can_create_table = create_table_available(state, &menu.scope);
    let can_open_schema_er = schema_er_available(state, &menu.scope);
    let sql_file = sql_file_target(state, &menu.scope, &menu.owner);
    if !export_available
        && !migration_available
        && !can_create_table
        && !can_open_schema_er
        && sql_file.is_none()
    {
        return;
    }
    let choose = menu.lease.clone();
    let close = menu.lease.clone();
    let target = menu
        .scope
        .table
        .as_ref()
        .zip(menu.scope.schema.as_ref())
        .map(|(table, schema)| NativeStructureTarget {
            connection: menu.owner.connection.clone(),
            session: menu.owner.generation,
            database: menu.scope.database.clone(),
            schema: schema.clone(),
            table: table.clone(),
        })
        .filter(|target| {
            state
                .connection.desktop_catalog
                .as_ref()
                .is_some_and(|catalog| !target.is_view_in(catalog))
        });
    if target
        .as_ref()
        .is_some_and(|target| !single::available(state, target))
    {
        return;
    }
    let label = if target.is_some() {
        t("common.exportData").to_owned()
    } else {
        menu_label()
    };
    let anchor = rune::el().size(0.0, 0.0).a11y_hidden();
    let mut context =
        context_menu::<AppState>("navigator-batch-export-menu", anchor, Some(menu.point));
    if export_available {
        context = context.item(Item::<AppState>::new(label).on_select_tx(move |state, tx| {
            if state
                .connection.native_batch_export
                .menu
                .as_ref()
                .is_some_and(|menu| Rc::ptr_eq(&menu.lease, &choose))
            {
                if let Some(menu) = state.connection.native_batch_export.menu.take() {
                    if owner(state).as_ref() == Some(&menu.owner) {
                        if let Some(target) = &target {
                            single::open(state, target.clone(), menu.opener, tx);
                        } else {
                            open(state, menu.scope, &menu.opener, tx);
                        }
                    }
                }
            }
        }));
    }
    if let Some(target) = sql_file {
        let lease = menu.lease.clone();
        context = context.item(
            Item::<AppState>::new(t("common.executeSqlFile"))
                .lead(
                    rune::el()
                        .key("navigator-execute-sql-file")
                        .size(0.0, 0.0)
                        .a11y_hidden(),
                )
                .on_select_tx(move |state, tx| {
                    let valid = state.connection.native_batch_export.menu.as_ref().is_some_and(|menu| {
                        Rc::ptr_eq(&menu.lease, &lease)
                            && context_owner(state).as_ref() == Some(&menu.owner)
                            && sql_file_target(state, &menu.scope, &menu.owner).as_ref()
                                == Some(&target)
                    });
                    if !valid {
                        return;
                    }
                    let Some(menu) = state.connection.native_batch_export.menu.take() else {
                        return;
                    };
                    let Some(profile) = state.desktop_profile(&target.connection_id) else {
                        return;
                    };
                    crate::app::native_workspace_sql_file::open(
                        state,
                        tx,
                        &target,
                        profile.name.clone(),
                        menu.opener,
                    );
                }),
        );
    }
    if can_open_schema_er {
        let lease = menu.lease.clone();
        context = context.item(
            Item::<AppState>::new(t("schemaTree.viewErDiagram")).on_select_tx(move |state, tx| {
                let valid = state.connection.native_batch_export.menu.as_ref().is_some_and(|menu| {
                    Rc::ptr_eq(&menu.lease, &lease)
                        && context_owner(state).as_ref() == Some(&menu.owner)
                        && schema_er_available(state, &menu.scope)
                });
                if !valid {
                    return;
                }
                let Some(menu) = state.connection.native_batch_export.menu.take() else {
                    return;
                };
                let Some(schema) = menu.scope.schema else {
                    return;
                };
                if let Some(id) =
                    state.open_navigator_schema_er_tab(menu.scope.database, schema, menu.opener)
                {
                    tx.scroll_into_view_in("tab-strip", format!("tab-{id}"));
                    tx.focus(format!("tab-close-{id}"), tx.by_keys());
                }
            }),
        );
    }
    if can_create_table {
        let lease = menu.lease.clone();
        context = context.item(Item::<AppState>::new(t("common.newTable")).on_select(
            move |state| {
                let valid = state.connection.native_batch_export.menu.as_ref().is_some_and(|menu| {
                    Rc::ptr_eq(&menu.lease, &lease)
                        && context_owner(state).as_ref() == Some(&menu.owner)
                        && create_table_available(state, &menu.scope)
                });
                if valid {
                    if let Some(menu) = state.connection.native_batch_export.menu.take() {
                        crate::native_create_table::open_from_navigator(
                            state,
                            &menu.scope.database,
                            menu.scope.schema,
                        );
                    }
                }
            },
        ));
    }
    if migration_available {
        let lease = menu.lease.clone();
        context = context.items(super::super::navigation::migration_menu::items(
            state,
            move |state| {
                let valid = state.connection.native_batch_export.menu.as_ref().is_some_and(|menu| {
                    Rc::ptr_eq(&menu.lease, &lease)
                        && context_owner(state).as_ref() == Some(&menu.owner)
                        && migration_scope_available(state, &menu.scope)
                });
                if !valid {
                    return None;
                }
                let menu = state.connection.native_batch_export.menu.take()?;
                Some(crate::native_transfer_state::MigrationSource {
                    connection: menu.owner.connection,
                    database: menu.scope.database,
                    schema: menu.scope.schema,
                })
            },
        ));
    }
    let _ = context
        .on_close(move |state| {
            if state
                .connection.native_batch_export
                .menu
                .as_ref()
                .is_some_and(|menu| Rc::ptr_eq(&menu.lease, &close))
            {
                state.connection.native_batch_export.menu = None;
            }
        })
        .build(kit(dark), layer);
}

fn form(state: &mut AppState) -> &mut BatchExportVm {
    &mut state.connection.native_batch_export.vm
}

fn form_error(state: &mut AppState, error: String) {
    let vm = form(state);
    vm.status = BatchExportStatus::Form;
    vm.error = Some(error);
    vm.cancelling = false;
    vm.progress = None;
}

fn submit(state: &mut AppState, request: ExportRequest, tx: &mut Tx) {
    let export = &state.connection.native_batch_export;
    let Some(owner) = owner(state).filter(|owner| export.owner.as_ref() == Some(owner)) else {
        return;
    };
    if !export.vm.open
        || export.vm.status != BatchExportStatus::Form
        || request.selected_tables.is_empty()
        || (request.data_format == datazen_ui_api::native_batch_export::DataFormat::SqlUpdate
            && !export.vm.verified_sql_update_available)
    {
        return;
    }
    let Some(database) = export.vm.database.clone() else {
        return;
    };
    let Some(tables) = request
        .selected_tables
        .iter()
        .map(|name| export.relations.get(name).cloned())
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    let spec = Spec {
        owner,
        database,
        tables,
        columns: None,
        mode: request.mode,
        format: request.data_format,
        output: request.output_mode,
    };
    let destination = match state.desktop.native_batch_export_destination(&spec) {
        Ok(destination) => destination,
        Err(error) => {
            form_error(state, error);
            return;
        }
    };
    let export = &mut state.connection.native_batch_export;
    let epoch = export.epoch;
    export.keyboard_submit = tx.by_keys() || tx.focus_visible();
    export.selected_names = request.selected_tables;
    export.vm.status = BatchExportStatus::Exporting;
    export.vm.error = None;
    export.vm.format_open = false;
    export.vm.progress = Some(ExportProgress {
        total: export.selected_names.len(),
        ..Default::default()
    });
    let options = FileDialogOptions {
        title: t("batchExport.title").to_owned(),
        file_name: Some(destination.file_name),
        ..Default::default()
    }
    .filter("DataZen", &[destination.extension]);
    tx.save_file(options, move |state, result, tx| {
        picked(state, epoch, spec, result, tx)
    });
}

fn picked(state: &mut AppState, epoch: u64, spec: Spec, result: FileDialogResult, tx: &mut Tx) {
    if state.connection.native_batch_export.epoch != epoch || owner(state).as_ref() != Some(&spec.owner) {
        return;
    }
    let path = match result {
        Ok(Some(path)) => path,
        Ok(None) => {
            form(state).status = BatchExportStatus::Form;
            form(state).progress = None;
            focus_export(state, tx);
            return;
        }
        Err(_) => {
            form_error(state, t("common.exportFailed").to_owned());
            focus_export(state, tx);
            return;
        }
    };
    match state
        .desktop
        .begin_native_batch_export(Request { spec, path })
    {
        Ok(job) => {
            state.connection.native_batch_export.job = Some(job);
            tx.wake_after(POLL_INTERVAL);
        }
        Err(error) => {
            form_error(state, error);
            focus_export(state, tx);
        }
    }
}

fn focus_export(state: &AppState, tx: &mut Tx) {
    tx.focus(
        format!("{DIALOG_KEY}-footer-export"),
        state.connection.native_batch_export.keyboard_submit,
    );
}

fn close(state: &mut AppState, tx: &mut Tx) {
    let opener = state.connection.native_batch_export.opener.take();
    clear(state);
    if let Some((key, ring)) = opener {
        tx.return_focus(key, ring || tx.by_keys() || tx.focus_visible());
    }
}

fn cancel(state: &mut AppState) {
    if let Some(job) = &state.connection.native_batch_export.job {
        job.cancel.store(true, Ordering::SeqCst);
        form(state).cancelling = true;
    }
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    if !active(state) {
        return false;
    }
    if owner(state).as_ref() != state.connection.native_batch_export.owner.as_ref() {
        clear(state);
        return true;
    }
    let export = &mut state.connection.native_batch_export;
    let Some(job) = export.job.as_ref() else {
        return false;
    };
    let mut changed = false;
    for progress in job.progress.try_iter() {
        export.vm.progress = Some(ExportProgress {
            current: progress.current,
            total: export.selected_names.len(),
            table_name: progress
                .current
                .checked_sub(1)
                .and_then(|index| export.selected_names.get(index))
                .cloned(),
            rows_written: Some(progress.rows_written),
        });
        changed = true;
    }
    let outcome = match job.result.try_recv() {
        Ok(outcome) => outcome,
        Err(TryRecvError::Disconnected) => Outcome::Failed(t("common.exportFailed").to_owned()),
        Err(TryRecvError::Empty) => {
            tx.wake_after(POLL_INTERVAL);
            return changed;
        }
    };
    export.job = None;
    export.vm.cancelling = false;
    match outcome {
        Outcome::Saved => export.vm.status = BatchExportStatus::Success,
        Outcome::Aborted => {
            export.vm.status = BatchExportStatus::Aborted;
            export.vm.partial_deleted = true;
        }
        Outcome::Failed(error) => {
            form_error(state, error);
            focus_export(state, tx);
            return true;
        }
    }
    tx.focus(format!("{DIALOG_KEY}-footer-close"), export.keyboard_submit);
    true
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    mount_menu(state, dark, layer);
    BatchExportDialog::new(DIALOG_KEY, &state.connection.native_batch_export.vm)
        .on_close_tx(close)
        .on_toggle_table(|state, table| {
            let vm = form(state);
            if vm.selected.contains(&table) {
                vm.selected.retain(|selected| selected != &table);
            } else {
                vm.selected.push(table);
            }
        })
        .on_select_all(|state| {
            let vm = form(state);
            vm.selected.clone_from(&vm.tables);
        })
        .on_clear_all(|state| form(state).selected.clear())
        .on_mode(|state, mode| form(state).mode = mode)
        .on_data_format(|state, format| {
            let vm = form(state);
            vm.data_format = format;
            vm.format_open = false;
        })
        .on_format_open(|state| {
            let vm = form(state);
            vm.format_open = !vm.format_open;
        })
        .on_format_close(|state| form(state).format_open = false)
        .on_output_mode(|state, output| form(state).output_mode = output)
        .on_export_tx(submit)
        .on_cancel_export(cancel)
        .build(dark, layer);
}
