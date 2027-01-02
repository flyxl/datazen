use crate::support::catalog::TableMatch;
use datazen_ui_api::{native_column_stats::NativeColumnStats, AdapterJob, NativeStructureTarget};
use rune::{El, Tx};

use super::freeze::{column_header_lease, HeaderLease};
use crate::{
    components::data_table::column_stats_dialog::ColumnStatsDialog,
    hooks::use_column_stats::ColumnStatsHook,
    i18n::t,
    types::{Section, TableView},
    AppState,
};

const DIALOG: &str = "column-stats-dialog";

#[derive(Default)]
pub(crate) struct GridColumnStats {
    owner: Option<HeaderLease>,
    hook: ColumnStatsHook,
}

pub(super) fn table_target(state: &AppState) -> Option<NativeStructureTarget> {
    if state.active != Section::Workspace
        || state.table.table_view != TableView::Data
        || state.schema.er_schema.is_some()
        || state.table.table_read_error.is_some()
        || !state.table.active.grid.has_page()
    {
        return None;
    }
    let target = if let Some(bound) = state.selected_bound_table() {
        if !state.bound_structure_is_current(bound)
            || state.selected_bound_view()
            || state.table.active.grid.table_label() != bound.table
        {
            return None;
        }
        bound.clone()
    } else {
        let tab = state.tabs.selected_table()?;
        if state.table.active.grid.table_label() != tab.title {
            return None;
        }
        state.catalog_table_target(&tab.title, TableMatch::OneSchema)?
    };
    Some(target)
}

pub(super) fn target(state: &AppState) -> Option<NativeStructureTarget> {
    let target = table_target(state)?;
    state
        .desktop
        .supports_native_column_stats(&target)
        .then_some(target)
}

pub(super) fn open(state: &mut AppState, lease: HeaderLease, display: u32, tx: &mut Tx) {
    if column_header_lease(state) != Some(lease) {
        return;
    }
    let Some(target) = target(state) else {
        return;
    };
    let Some(column) = state
        .table.active.grid
        .displayed_raw(display)
        .and_then(|raw| state.table.active.grid.column_name(raw))
        .map(str::to_owned)
    else {
        return;
    };
    let revision = state.table.column_stats.hook.begin(&column);
    state.table.column_stats.owner = Some(lease);
    if !state.desktop.begin_job(AdapterJob::ReadColumnStats {
        revision,
        target,
        column,
    }) {
        state
            .table.column_stats
            .hook
            .finish_native(revision, Err(t("columnStats.error").to_owned()));
    }
    tx.focus(
        format!("{DIALOG}-close"),
        tx.by_keys() || tx.focus_visible(),
    );
}

fn current(state: &AppState) -> bool {
    state.table.column_stats.owner.is_some() && state.table.column_stats.owner == column_header_lease(state)
}

pub(crate) fn deliver(
    state: &mut AppState,
    revision: u64,
    result: Result<NativeColumnStats, String>,
) {
    if current(state) {
        state.table.column_stats.hook.finish_native(revision, result);
    }
}

fn dismiss(state: &mut AppState) {
    state.table.column_stats.owner = None;
    state.table.column_stats.hook.dismiss();
}

pub(crate) fn retire_stale(state: &mut AppState) -> bool {
    if state.table.column_stats.owner.is_some() && !current(state) {
        dismiss(state);
        return true;
    }
    false
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    if !current(state) {
        return;
    }
    let revision = state.table.column_stats.hook.revision();
    ColumnStatsDialog::new(DIALOG, state.table.column_stats.hook.state())
        .on_close_tx(revision, move |state: &mut AppState, tx| {
            if !current(state) || state.table.column_stats.hook.revision() != revision {
                return;
            }
            dismiss(state);
            tx.return_focus("data-grid-scroll", tx.by_keys() || tx.focus_visible());
        })
        .build(dark, layer);
}
