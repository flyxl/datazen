//! Preview a fresh SQLite read using the accepted table shape, never an editable draft.
use crate::{
    components::filter::filter_sql_preview_dialog::{CountStrategy, FilterSqlPreviewDialog, TableReadPreviewSql},
    components::filter_editor::preview_sql_button, state_def::AppState,
};
use datazen_ui_api::{AdapterJob, NativeAppliedTablePlan, NativeTablePlanCount};
use rune::El;
use std::rc::Rc;
use super::freeze::{header_lease, HeaderLease};

/// The plan belongs to the delivered page, not just a page with matching
/// filter text. Store that provenance at delivery, never lazily on click.
pub(crate) fn bind_delivery(state: &mut AppState) {
    state.grid.filter_sql_owner = if state.grid.applied_plan.is_some() {
        super::freeze::Owner::loaded(state).map(|o| (o.tab, o.session, state.read_generation))
    } else { None };
}

pub(super) fn panel_owner(s: &AppState) -> Option<(u32, u32)> {
    super::freeze::Owner::current(s).map(|owner| (owner.tab, owner.session))
}

pub(super) fn panel_open(s: &AppState) -> bool {
    panel_owner(s).is_some_and(|owner| s.grid.filter_panel_owner == Some(owner))
}

pub(super) fn set_panel(s: &mut AppState, owner: (u32, u32), open: bool) {
    if panel_owner(s) != Some(owner) || s.table_loading.is_some() { return; }
    if open && s.grid.filter_draft_owner != Some(owner) {
        s.grid.filter_draft_owner = Some(owner);
        s.grid.filter_panel_column = s.filter.as_ref()
            .and_then(|f| (0..s.grid.cols).find(|i| s.grid.column_name(*i) == Some(f.column.as_str())))
            .unwrap_or_default();
        s.grid.filter_panel_value = rune::TextEdit::new(s.filter.as_ref()
            .map(|f| f.contains.clone()).unwrap_or_default());
    }
    s.grid.filter_panel_owner = open.then_some(owner);
    if !open { s.grid.filter_sql_menu = None; }
}

pub(super) fn apply_panel(s: &mut AppState, owner: (u32, u32)) {
    if panel_owner(s) != Some(owner) || !panel_open(s) || s.table_loading.is_some() { return; }
    s.filter_column = s.grid.filter_panel_column;
    s.filter_editor = rune::TextEdit::new(s.grid.filter_panel_value.text.clone());
    s.apply_filter();
}

fn owned(state: &AppState) -> Option<(HeaderLease, &NativeAppliedTablePlan)> {
    if state.ai_chat_open || !panel_open(state) { return None; }
    let owner = super::freeze::Owner::current(state)?;
    if state.grid.filter_sql_owner != Some((owner.tab, owner.session, state.read_generation)) { return None; }
    let (applied, plan) = state.grid.applied_plan.as_ref()?;
    if state.filter.as_ref() != applied.as_ref() { return None; }
    Some((header_lease(state)?, plan))
}

fn alive(state: &AppState, lease: HeaderLease, epoch: u64) -> bool {
    state.grid.filter_sql_menu == Some((lease, epoch))
        && owned(state).is_some_and(|(current, _)| current == lease)
}

pub(crate) fn blocks_grid_keys(state: &AppState) -> bool {
    state.grid.filter_sql_menu.is_some_and(|(lease, epoch)| alive(state, lease, epoch))
}

pub(crate) fn retire_stale(state: &mut AppState, now: f64) -> bool {
    if state.grid.filter_sql_menu.is_some() && !blocks_grid_keys(state) {
        state.grid.filter_sql_menu = None;
        return true;
    }
    if state.grid.filter_sql_copied_until.is_some_and(|deadline| now >= deadline) {
        state.grid.filter_sql_copied_until = None;
        return true;
    }
    false
}

pub(super) fn trigger(state: &AppState, dark: bool) -> Option<El> {
    // A pending read must not leave a stale actionable preview. Keep the control
    // visible but disabled for the currently loaded ordinary SQLite table.
    super::freeze::Owner::current(state)?;
    let lease = owned(state).map(|(lease, _)| lease);
    Some(preview_sql_button(dark, lease.is_none(), Rc::new(move |s: &mut AppState| {
        let Some(lease) = lease else { return };
        if !owned(s).is_some_and(|(current, _)| current == lease) { return; }
        s.grid.filter_sql_copied_until = None;
        s.filter_sql_request_id = s.filter_sql_request_id.wrapping_add(1);
        let epoch = s.filter_sql_request_id;
        let table = s.grid.table_label().to_owned();
        let sort = s.manual_sort_for_table(&table).cloned();
        let request = AdapterJob::PreviewTableRead { epoch, table, page: s.table_page,
            page_size: s.table_page_size(), sort, filter: s.filter.clone() };
        s.grid.filter_sql_menu = Some((lease, epoch));
        s.grid.filter_sql_result = match s.desktop.begin_job(request) {
            true => None, // loading, never substitute the preceding read
            false => Some(Err(crate::i18n::t("tableData.loadFailed").into())),
        };
    })))
}

pub(crate) fn deliver(s: &mut AppState, epoch: u64, result: Result<NativeAppliedTablePlan, String>) {
    let Some((lease, active)) = s.grid.filter_sql_menu else { return; };
    if s.grid.filter_sql_result.is_none() && active == epoch && alive(s, lease, epoch) {
        s.grid.filter_sql_result = Some(result);
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some((lease, epoch)) = state.grid.filter_sql_menu else { return };
    if !alive(state, lease, epoch) { return; }
    let result = state.grid.filter_sql_result.as_ref();
    let error = result.and_then(|r| r.as_ref().err()).map(String::as_str);
    let preview = result.and_then(|r| r.as_ref().ok()).map(|plan| TableReadPreviewSql {
        data_sql: plan.data_sql.clone(),
        count_sql: plan.count_sql.clone(),
        exact_count_sql: plan.exact_count_sql.clone(),
        count_kind: match plan.count_kind {
            NativeTablePlanCount::Exact => CountStrategy::Exact,
            NativeTablePlanCount::Estimated => CountStrategy::Estimated,
            NativeTablePlanCount::Unsupported => CountStrategy::Unsupported,
        },
    });
    FilterSqlPreviewDialog::<AppState>::new()
        .open(true)
        .open_epoch(epoch)
        .preview(preview.as_ref())
        .error(error)
        .copied(state.grid.filter_sql_copied_until.is_some())
        .on_copy_tx(move |s, tx| {
            if alive(s, lease, epoch) {
                s.grid.filter_sql_copied_until = Some(tx.clock() + 1.5);
            }
        })
        .copy_guard(move |s| alive(s, lease, epoch))
        .on_close_tx(move |s, tx| {
            if alive(s, lease, epoch) {
                s.grid.filter_sql_result = None;
                s.grid.filter_sql_menu = None;
                tx.focus("filter-preview-sql", tx.by_keys());
            }
        })
        .build(dark, layer);
}
