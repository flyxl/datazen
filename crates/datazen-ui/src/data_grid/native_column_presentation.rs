//! The Native table header/detail entry for the shared column display dialog.

use std::rc::Rc;

use datazen_ui_api::NativeStructureTarget;
use rune::{El, Tx};

use crate::components::data_table::column_presentation_dialog as dialog;
use crate::components::data_table::column_presentation_dialog_state::{
    ColumnPresentationDialogConfig, ColumnPresentationEnableRequest, ColumnPresentationSaveRequest,
};
use crate::components::data_table::column_presentation_dialog_view::ColumnPresentationDialog;
use crate::components::data_table::column_presentation_plan::ColumnSource;
use crate::components::data_table::column_presentation_rules::ValuePresentationRegistry;
use crate::hooks::use_value_presentation::{SourceIdentity, ValuePresentationHookState};
use crate::support::value_presentation::column_presentation_session::ColumnPresentationSession;
use crate::support::value_presentation::contracts::PresentationResult;
use crate::support::value_presentation::presentation_plan::{
    resolve_presentation_environment, PresentationPlanColumn,
};
use crate::support::value_presentation::settings::{
    build_value_presentation_snapshot, parse_stored_value_presentation_settings,
    StoredValuePresentationSettings,
};
use crate::{types::Section, AppState};

use super::freeze::{column_header_lease, HeaderLease};

const MENU: &str = "native-column-presentation";
const DIALOG: &str = "column-presentation-dialog";

pub(crate) struct GridColumnPresentation {
    owner: Option<HeaderLease>,
    dialog: crate::components::data_table::column_presentation_dialog_state::ColumnPresentationDialogState,
    pub(super) snapshot: dialog::ValuePresentationSnapshot,
    runtime_snapshot: Option<crate::support::value_presentation::presentation_plan::ValuePresentationSnapshot>,
    snapshot_revision: u64,
    runtime_plans: ValuePresentationHookState,
    pub(super) registry: ValuePresentationRegistry,
    session: ColumnPresentationSession,
    source: Option<ColumnSource>,
    stored: Option<StoredValuePresentationSettings>,
    focus_return_to: Option<String>,
    focus_pending: bool,
}

impl Default for GridColumnPresentation {
    fn default() -> Self {
        Self {
            owner: None,
            dialog: crate::components::data_table::column_presentation_dialog_state::ColumnPresentationDialogState::new(
                ColumnPresentationDialogConfig::new(String::new()),
            ),
            snapshot: dialog::ValuePresentationSnapshot::default(),
            runtime_snapshot: None,
            snapshot_revision: 0,
            runtime_plans: ValuePresentationHookState::new(),
            registry: super::native_column_presentation_snapshot::default_registry(),
            session: ColumnPresentationSession::new(),
            source: None,
            stored: None,
            focus_return_to: None,
            focus_pending: false,
        }
    }
}

pub(super) fn menu_item(nonce: u64) -> crate::ui::menu::Item<AppState> {
    crate::ui::menu::Item::new(crate::i18n::t("dataTable.columnPresentation")).on_select_tx(
        move |state: &mut AppState, tx| {
            super::freeze::open_column_presentation(state, nonce, tx);
        },
    )
}

pub(super) fn target(state: &AppState) -> Option<NativeStructureTarget> {
    crate::data_grid::native_column_stats::table_target(state)
}

pub(crate) fn initialize(state: &mut AppState) {
    let stored_json = state
        .desktop
        .read_native_value_presentation_settings()
        .unwrap_or_else(|_| serde_json::json!({ "version": 1, "renderers": {} }));
    let stored = parse_stored_value_presentation_settings(&stored_json);
    refresh_snapshots(state, &stored);
    state.column_presentation.stored = Some(stored);
}

pub(super) fn dialog_source(state: &AppState) -> Option<ColumnSource> {
    target(state).map(source)
}

pub(super) fn present_cell(state: &AppState, row: u32, raw: u32) -> Option<String> {
    let column_name = state.grid.column_name(raw)?;
    let plan = state
        .column_presentation
        .runtime_plans
        .plan_by_column(column_name)?;
    let value = match state.grid.detail_value(row, raw) {
        crate::components::data_table::detail_panel::OwnedValue::Text(value)
        | crate::components::data_table::detail_panel::OwnedValue::StagedText(value) => {
            serde_json::Value::String(value.to_owned())
        }
        crate::components::data_table::detail_panel::OwnedValue::Scalar(value) => {
            serde_json::from_str(value)
                .unwrap_or_else(|_| serde_json::Value::String(value.to_owned()))
        }
        crate::components::data_table::detail_panel::OwnedValue::Null
        | crate::components::data_table::detail_panel::OwnedValue::BinarySize(_)
        | crate::components::data_table::detail_panel::OwnedValue::Unavailable => return None,
    };
    match plan.present(&value) {
        PresentationResult::Text { text, .. } => Some(text),
        PresentationResult::Unchanged { .. } => None,
    }
}

pub(crate) fn refresh_from_stored_value(state: &mut AppState, stored_json: &serde_json::Value) {
    let stored = parse_stored_value_presentation_settings(stored_json);
    refresh_snapshots(state, &stored);
    state.column_presentation.stored = Some(stored);
}

fn refresh_snapshots(state: &mut AppState, stored: &StoredValuePresentationSettings) {
    let dialog_snapshot = super::native_column_presentation_snapshot::build(
        state,
        stored,
        &state.column_presentation.session,
    );
    let environment = resolve_presentation_environment(Some(state.builtin_language().code()));
    let revision = state.column_presentation.snapshot_revision.wrapping_add(1);
    let persisted = build_value_presentation_snapshot(
        stored,
        &environment,
        &state.value_presentation_registry,
        revision,
    );
    let runtime_snapshot = state
        .column_presentation
        .session
        .apply_session_column_overrides(&persisted);
    state.column_presentation.snapshot = dialog_snapshot;
    state.column_presentation.runtime_snapshot = Some(runtime_snapshot);
    state.column_presentation.snapshot_revision = revision;
}

pub(crate) fn reconcile_grid_plans(state: &mut AppState) -> bool {
    let Some(snapshot) = state.column_presentation.runtime_snapshot.clone() else {
        return false;
    };
    let target = target(state);
    let columns = if target.is_some() {
        (0..state.grid.cols)
            .filter_map(|raw| {
                Some(PresentationPlanColumn {
                    name: state.grid.column_name(raw)?,
                    data_type: state.grid.column_type(raw),
                    cell_type: None,
                    hints: None,
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let source = target.as_ref().map(|target| SourceIdentity {
        connection_id: target.connection.as_str(),
        database: Some(target.database.as_str()),
        namespace: Some(target.schema.as_str()),
        table: target.table.as_str(),
    });
    state
        .column_presentation
        .runtime_plans
        .reconcile(columns, source, &snapshot)
}

pub(super) fn open_from_header(
    state: &mut AppState,
    lease: HeaderLease,
    display: u32,
    tx: &mut Tx,
) {
    if column_header_lease(state) != Some(lease) {
        return;
    }
    let Some(target) = target(state) else {
        return;
    };
    let Some(raw) = state.grid.displayed_raw(display) else {
        return;
    };
    let Some(column) = state.grid.column_name(raw).map(str::to_owned) else {
        return;
    };
    if open_for_column(
        state,
        lease,
        target,
        raw,
        column,
        "data-grid-scroll".to_owned(),
    ) {
        tx.focus(
            format!("{DIALOG}-close"),
            tx.by_keys() || tx.focus_visible(),
        );
    }
}

pub(super) fn open_from_detail(state: &mut AppState, lease: HeaderLease, column_name: &str) {
    if column_header_lease(state) != Some(lease) {
        return;
    }
    let Some(target) = target(state) else {
        return;
    };
    let raw = (0..state.grid.displayed_count()).find_map(|display| {
        let raw = state.grid.displayed_raw(display)?;
        (state.grid.column_name(raw) == Some(column_name)).then_some(raw)
    });
    let Some(raw) = raw else {
        return;
    };
    if open_for_column(
        state,
        lease,
        target,
        raw,
        column_name.to_owned(),
        format!("detail-field-presentation-{column_name}"),
    ) {
        state.column_presentation.focus_pending = true;
    }
}

fn source(target: NativeStructureTarget) -> ColumnSource {
    ColumnSource {
        connection_id: target.connection,
        database: Some(target.database),
        namespace: Some(target.schema),
        table: target.table,
    }
}

fn open_for_column(
    state: &mut AppState,
    lease: HeaderLease,
    target: NativeStructureTarget,
    raw: u32,
    column_name: String,
    focus_return_to: String,
) -> bool {
    if state.active != Section::Workspace
        || column_header_lease(state) != Some(lease)
        || state.grid.column_name(raw) != Some(column_name.as_str())
    {
        return false;
    }
    let stored_json = match state.desktop.read_native_value_presentation_settings() {
        Ok(stored) => stored,
        Err(error) => {
            state.desktop_error = Some(error);
            return false;
        }
    };
    let stored = parse_stored_value_presentation_settings(&stored_json);
    let column_source = source(target);
    let sample_value = sample_value(state, 0, raw);
    let mut config = ColumnPresentationDialogConfig::new(column_name.clone());
    config.column_type = state.grid.column_type(raw).map(str::to_owned);
    config.source = Some(column_source.clone());
    config.sample_value = sample_value;
    state.column_presentation.dialog.set_config(config);
    refresh_snapshots(state, &stored);
    state
        .column_presentation
        .dialog
        .open_dialog(&state.column_presentation.snapshot);
    state.column_presentation.owner = Some(lease);
    state.column_presentation.source = Some(column_source);
    state.column_presentation.stored = Some(stored);
    state.column_presentation.focus_return_to = Some(focus_return_to);
    state.column_presentation.focus_pending = false;
    true
}

fn sample_value(state: &AppState, row: u32, raw: u32) -> Option<serde_json::Value> {
    match state.grid.detail_value(row, raw) {
        crate::components::data_table::detail_panel::OwnedValue::Text(value)
        | crate::components::data_table::detail_panel::OwnedValue::StagedText(value) => {
            Some(serde_json::Value::String(value.to_owned()))
        }
        crate::components::data_table::detail_panel::OwnedValue::Scalar(value) => Some(
            serde_json::from_str(value)
                .unwrap_or_else(|_| serde_json::Value::String(value.to_owned())),
        ),
        crate::components::data_table::detail_panel::OwnedValue::Null => {
            Some(serde_json::Value::Null)
        }
        crate::components::data_table::detail_panel::OwnedValue::BinarySize(_)
        | crate::components::data_table::detail_panel::OwnedValue::Unavailable => None,
    }
}

fn current(state: &AppState) -> bool {
    state.column_presentation.owner.is_some()
        && state.column_presentation.owner == column_header_lease(state)
        && state.column_presentation.dialog.is_open()
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if !current(state) {
        return;
    }
    ColumnPresentationDialog::new(&state.column_presentation.dialog)
        .snapshot(&state.column_presentation.snapshot)
        .registry(&state.column_presentation.registry)
        .presenter(super::native_column_presentation_snapshot::timestamp_presenter())
        .is_known_time_zone(Rc::new(
            super::native_column_presentation_snapshot::is_known_time_zone,
        ))
        .host_mut(|state: &mut AppState| &mut state.column_presentation.dialog)
        .build(dark, layer);
}

pub(crate) fn retire_stale(state: &mut AppState) -> bool {
    if state.column_presentation.owner.is_some()
        && state.column_presentation.owner != column_header_lease(state)
    {
        dismiss(state);
        return true;
    }
    false
}

fn apply_stored(state: &mut AppState, stored_json: serde_json::Value) {
    let stored = parse_stored_value_presentation_settings(&stored_json);
    refresh_snapshots(state, &stored);
    state.column_presentation.stored = Some(stored);
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    if retire_stale(state) {
        return true;
    }
    let mut dirty = false;
    let save_requests = state.column_presentation.dialog.take_save_requests();
    for request in save_requests {
        match request {
            ColumnPresentationSaveRequest::Persist {
                source,
                column_name,
                column_override,
            } if current(state) && state.column_presentation.source.as_ref() == Some(&source) => {
                let Some(stored) = state.column_presentation.stored.clone() else {
                    state.column_presentation.dialog.save_failed();
                    dirty = true;
                    continue;
                };
                match super::native_column_presentation_save::save(
                    state.desktop.as_mut(),
                    &mut state.column_presentation.session,
                    &stored,
                    &source,
                    &column_name,
                    &column_override,
                ) {
                    Ok(receipt) => {
                        if let Some(receipt) = receipt {
                            apply_stored(state, receipt);
                        }
                        state.column_presentation.dialog.save_succeeded();
                    }
                    Err(_) => {
                        state.column_presentation.dialog.save_failed();
                        if let Some(stored) = state.column_presentation.stored.clone() {
                            refresh_snapshots(state, &stored);
                        }
                    }
                }
                dirty = true;
            }
            _ => {
                state.column_presentation.dialog.save_failed();
                dirty = true;
            }
        }
    }

    let enable_requests = state.column_presentation.dialog.take_enable_requests();
    for request in enable_requests {
        match request {
            ColumnPresentationEnableRequest::Persist { options } if current(state) => {
                let update = datazen_ui_api::NativeValuePresentationUpdate {
                    timestamp_renderer: Some(datazen_ui_api::NativeTimestampRendererUpdate {
                        enabled: true,
                        options: options.to_json(),
                    }),
                    rules: None,
                    column_override: None,
                };
                match state
                    .desktop
                    .update_native_value_presentation_settings(update)
                {
                    Ok(stored) => {
                        apply_stored(state, stored);
                        state.column_presentation.dialog.enable_succeeded();
                    }
                    Err(_) => state.column_presentation.dialog.enable_failed(),
                }
                dirty = true;
            }
            _ => {
                state.column_presentation.dialog.enable_failed();
                dirty = true;
            }
        }
    }

    if state.column_presentation.focus_pending && current(state) {
        state.column_presentation.focus_pending = false;
        tx.focus(
            format!("{DIALOG}-close"),
            tx.by_keys() || tx.focus_visible(),
        );
        dirty = true;
    }
    if state.column_presentation.owner.is_some() && !state.column_presentation.dialog.is_open() {
        let focus_target = state.column_presentation.focus_return_to.take();
        dismiss(state);
        if let Some(target) = focus_target {
            tx.return_focus(&target, tx.by_keys() || tx.focus_visible());
        }
        dirty = true;
    }
    dirty
}

fn dismiss(state: &mut AppState) {
    state.column_presentation.dialog.close();
    state.column_presentation.owner = None;
    state.column_presentation.source = None;
    state.column_presentation.stored = None;
    state.column_presentation.focus_return_to = None;
    state.column_presentation.focus_pending = false;
}
