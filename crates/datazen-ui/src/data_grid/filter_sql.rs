//! Preview an accepted, applied SQLite table filter, never an editable draft.
use crate::{
    components::filter::filter_sql_preview_dialog::{CountStrategy, FilterSqlPreviewDialog, TableReadPreviewSql},
    i18n::t, state_def::AppState, ui::kit::kit,
};
use datazen_ui_api::{NativeAppliedTablePlan, NativeTablePlanCount};
use rune::El;
use rune_kit::{Button, ButtonVariant, ControlSize};
use super::freeze::{header_lease, HeaderLease};

fn owned(state: &AppState) -> Option<(HeaderLease, &NativeAppliedTablePlan)> {
    if state.ai_chat_open { return None; }
    let (applied, plan) = state.grid.applied_plan.as_ref()?;
    if state.filter.as_ref() != Some(applied) { return None; }
    Some((header_lease(state)?, plan))
}

fn alive(state: &AppState, lease: HeaderLease, epoch: u64) -> bool {
    state.grid.filter_sql_menu == Some((lease, epoch))
        && owned(state).is_some_and(|(current, _)| current == lease)
}

pub(crate) fn blocks_grid_keys(state: &AppState) -> bool {
    state.grid.filter_sql_menu.is_some_and(|(lease, epoch)| alive(state, lease, epoch))
}

pub(crate) fn retire_stale(state: &mut AppState) -> bool {
    if state.grid.filter_sql_menu.is_some() && !blocks_grid_keys(state) {
        state.grid.filter_sql_menu = None;
        return true;
    }
    false
}

pub(super) fn trigger(state: &AppState, dark: bool) -> Option<El> {
    let (lease, _) = owned(state)?;
    Some(Button::new(t("filter.previewSqlTitle")).variant(ButtonVariant::Neutral)
        .control_size(ControlSize::Small)
        .build(kit(dark))
        .key("native-table-filter-preview-sql")
        .focus_highlight(kit(dark).c.hover)
        .on_press(move |s: &mut AppState| {
            if !owned(s).is_some_and(|(current, _)| current == lease) { return; }
            s.grid.filter_sql_epoch = s.grid.filter_sql_epoch.wrapping_add(1);
            s.grid.filter_sql_menu = Some((lease, s.grid.filter_sql_epoch));
        }))
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some((lease, epoch)) = state.grid.filter_sql_menu else { return };
    if !alive(state, lease, epoch) { return; }
    let Some((_, plan)) = owned(state) else { return };
    let preview = TableReadPreviewSql {
        data_sql: plan.data_sql.clone(),
        count_sql: plan.count_sql.clone(),
        exact_count_sql: plan.exact_count_sql.clone(),
        count_kind: match plan.count_kind {
            NativeTablePlanCount::Exact => CountStrategy::Exact,
            NativeTablePlanCount::Estimated => CountStrategy::Estimated,
            NativeTablePlanCount::Unsupported => CountStrategy::Unsupported,
        },
    };
    FilterSqlPreviewDialog::<AppState>::new()
        .open(true)
        .open_epoch(epoch)
        .preview(Some(&preview))
        .copy_guard(move |s| alive(s, lease, epoch))
        .on_close(move |s| {
            if alive(s, lease, epoch) { s.grid.filter_sql_menu = None; }
        })
        .build(dark, layer);
}
