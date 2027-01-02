//! Live Table Detail and Grid Quick Look ownership, opening, cancellation and staged text writes.
use super::{eligible, owns, quick_look, FieldOwner, HeaderLease, Source, Ticket};
use crate::{
    components::data_table::detail_panel::owned_quick_look_key, data_grid::model::QuickLookWrite,
    AppState,
};
use rune::Tx;

pub(super) fn current_field(state: &AppState, field: FieldOwner) -> Option<HeaderLease> {
    if matches!(
        field.source,
        Source::Grid { .. } | Source::GridMiddle { .. }
    ) {
        return quick_look::table_lease(state).filter(|lease| eligible(state) == Some(*lease));
    }
    if !owns(state, state.table_detail.lease?, field.drawer_epoch)
        || state.table_detail.visibility != field.visibility_epoch
    {
        return None;
    }
    let needle = state.table_detail.panel.query_text().trim().to_lowercase();
    if !state
        .grid
        .column_name(field.raw)?
        .to_lowercase()
        .contains(&needle)
    {
        return None;
    }
    quick_look::table_lease(state)
}

pub(crate) fn blocks_grid_keys(state: &AppState) -> bool {
    let Some(field) = state.table_detail.look_field else {
        return false;
    };
    current_field(state, field)
        .and_then(|lease| quick_look::live(&state.grid, lease, field))
        .is_some_and(|live| state.table_detail.look.current(&live).is_some())
}

fn write_origin(
    state: &AppState,
    field: FieldOwner,
    replacement: Option<&str>,
) -> Option<QuickLookWrite> {
    let lease = current_field(state, field)?;
    if !state.desktop.supports_native_cell_preview() {
        return None;
    }
    quick_look::live(&state.grid, lease, field)?;
    let origin = if matches!(field.source, Source::GridMiddle { .. }) {
        QuickLookWrite::Clicked
    } else {
        if !matches!(field.source, Source::Detail)
            && (state.grid.focus() != (field.row, field.raw) || state.grid.is_row_selection())
        {
            return None;
        }
        let (row, revision) = state.grid.detail_row_owner()?;
        if row != field.row {
            return None;
        }
        QuickLookWrite::Selected(revision)
    };
    let name = state.grid.column_name(field.raw)?;
    let crate::components::data_table::detail_panel::OwnedValue::Text(text) =
        state.grid.detail_value(field.row, field.raw)
    else {
        return None;
    };
    state
        .grid
        .can_stage_owned_text(
            field.row,
            origin,
            field.raw,
            name,
            text,
            replacement.unwrap_or(text),
        )
        .then_some(origin)
}

pub(super) fn can_edit(state: &AppState, field: FieldOwner, replacement: Option<&str>) -> bool {
    write_origin(state, field, replacement).is_some()
}

pub(super) fn look_edit_target(state: &mut AppState, ticket: Ticket) -> &mut rune::TextEdit {
    if let Some(field) = state.table_detail.look_field {
        if can_edit(state, field, None) {
            if let Some(live) = current_field(state, field)
                .and_then(|lease| quick_look::live(&state.grid, lease, field))
            {
                if let Some(edit) = state.table_detail.look.edit_mut(ticket, &live) {
                    return edit;
                }
            }
        }
    }
    state.table_detail.detached_look_edit = rune::TextEdit::new(String::new());
    &mut state.table_detail.detached_look_edit
}

pub(super) fn save_look(state: &mut AppState, ticket: Ticket, tx: &mut Tx) {
    let Some(field) = state.table_detail.look_field else {
        return;
    };
    let Some(lease) = current_field(state, field) else {
        return;
    };
    let Some(live) = quick_look::live(&state.grid, lease, field) else {
        return;
    };
    let Some(edit) = state.table_detail.look.edit(ticket, &live) else {
        return;
    };
    let replacement = edit.text.clone();
    let Some(origin) = write_origin(state, field, Some(&replacement)) else {
        return;
    };
    let Some(name) = state.grid.column_name(field.raw).map(str::to_owned) else {
        return;
    };
    let crate::components::data_table::detail_panel::OwnedValue::Text(text) =
        state.grid.detail_value(field.row, field.raw)
    else {
        return;
    };
    let expected = text.to_owned();
    let changed = replacement != expected;
    let Some(restore) = state.table_detail.look.close(ticket, &live, tx.by_keys()) else {
        return;
    };
    state.table_detail.look_field = None;
    // Nothing intervenes between revalidation and staging. This is the same
    // local draft map as Inline Edit, never Preview or Commit to the adapter.
    if !state.grid.stage_owned_quick_look_text(
        field.row,
        origin,
        field.raw,
        &name,
        &expected,
        replacement,
    ) {
        return;
    }
    if changed && matches!(field.source, Source::Detail) {
        // The original confirmed text is now superseded by a local draft;
        // its old view-only action may disappear. Keep focus on the opener's drawer.
        tx.focus("content-toolbar-detail-toggle", tx.by_keys());
    } else if let Some(key) = restore.key {
        tx.focus(&key, restore.visible);
    }
}

pub(super) fn open_look(
    state: &mut AppState,
    field: FieldOwner,
    name: &str,
    ty: &str,
    snapshot: &quick_look::Snapshot,
    tx: &mut Tx,
) {
    let Some(lease) = current_field(state, field) else {
        return;
    };
    if state.grid.column_name(field.raw) != Some(name)
        || state.grid.column_type(field.raw) != Some(ty)
    {
        return;
    }
    let Some(live) = quick_look::live(&state.grid, lease, field) else {
        return;
    };
    if !live.matches_snapshot(snapshot) {
        return;
    }
    let editable = can_edit(state, field, None);
    if state.table_detail.look.open(live, editable).is_some() {
        state.table_detail.look_field = Some(field);
        let opener = owned_quick_look_key(
            field.drawer_epoch,
            field.row,
            field.row_revision,
            field.visibility_epoch,
            field.raw,
        );
        tx.focus(&opener, tx.by_keys() || tx.focus_visible());
    }
}

pub(super) fn close_look(state: &mut AppState, ticket: Ticket, tx: &mut Tx) {
    let Some(field) = state.table_detail.look_field else {
        return;
    };
    let Some(lease) = current_field(state, field) else {
        return;
    };
    let Some(live) = quick_look::live(&state.grid, lease, field) else {
        return;
    };
    if let Some(restore) = state.table_detail.look.close(ticket, &live, tx.by_keys()) {
        state.table_detail.look_field = None;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            state.table_detail.picker = None;
            state.table_detail.binary_feedback = None;
        }
        if let Some(key) = restore.key {
            tx.focus(&key, restore.visible);
        }
    }
}

pub(super) fn apply_look_intent(
    state: &mut AppState,
    ticket: Ticket,
    intent: super::super::quick_look_structured::Intent,
) {
    let Some(field) = state.table_detail.look_field else {
        return;
    };
    let Some(lease) = current_field(state, field) else {
        return;
    };
    let Some(live) = quick_look::live(&state.grid, lease, field) else {
        return;
    };
    state.table_detail.look.apply_intent(ticket, &live, intent);
}

fn grid_field(state: &AppState, row: u32, raw: u32, restore_grid: bool) -> FieldOwner {
    FieldOwner {
        drawer_epoch: 0,
        row,
        row_revision: 0,
        visibility_epoch: 0,
        raw,
        source: Source::Grid {
            selected: state.grid.detail_row_owner(),
            restore_grid,
        },
    }
}

pub(in crate::data_grid) fn grid_offer(state: &AppState, row: u32, raw: u32) -> bool {
    quick_look::can_open(&state.grid, grid_field(state, row, raw, false))
}

pub(in crate::data_grid) fn open_grid_look(
    state: &mut AppState,
    lease: HeaderLease,
    row: u32,
    display: u32,
    raw: u32,
    restore_before_popup: bool,
    tx: &Tx,
) {
    if eligible(state) != Some(lease)
        || quick_look::table_lease(state) != Some(lease)
        || state.grid.displayed_raw(display) != Some(raw)
    {
        return;
    }
    let restore_grid = state.table_detail.grid_focus == Some(lease)
        && (restore_before_popup || tx.focused() == Some("data-grid-scroll"));
    let field = grid_field(state, row, raw, restore_grid);
    let Some(live) = quick_look::live(&state.grid, lease, field) else {
        return;
    };
    let editable = can_edit(state, field, None);
    if state.table_detail.look.open(live, editable).is_some() {
        state.table_detail.look_field = Some(field);
    }
}

/// Physical Middle claims the clicked source row from the painted cell,
/// but never asks the grid to select or edit it. HeaderLease spans the
/// table/read/projection and the focus owner must still be live.
pub(in crate::data_grid) fn open_grid_middle(
    state: &mut AppState,
    lease: HeaderLease,
    row: u32,
    display: u32,
    raw: u32,
    painted_selection: Option<(u32, u64)>,
    tx: &Tx,
) {
    if tx.button() != rune::PointerButton::Middle
        || eligible(state) != Some(lease)
        || quick_look::table_lease(state) != Some(lease)
        || state.grid.detail_row_owner() != painted_selection
        || state.grid.displayed_raw(display) != Some(raw)
        || !state.grid.has_loaded_cell(row, raw)
    {
        return;
    }
    let restore_grid =
        state.table_detail.grid_focus == Some(lease) && tx.focused() == Some("data-grid-scroll");
    let field = FieldOwner {
        drawer_epoch: 0,
        row,
        row_revision: 0,
        visibility_epoch: 0,
        raw,
        source: Source::GridMiddle {
            selected: painted_selection,
            restore_grid,
            display,
        },
    };
    let Some(live) = quick_look::live(&state.grid, lease, field) else {
        return;
    };
    // Includes bounded JSON syntax/type checks at the actual event.
    let editable = can_edit(state, field, None);
    if state.table_detail.look.open(live, editable).is_some() {
        state.table_detail.look_field = Some(field);
    }
}

pub(in crate::data_grid) fn grid_shortcut(
    state: &mut AppState,
    ev: &rune::KeyEvent,
    tx: &mut Tx,
) -> bool {
    use rune::{Chord, ChordKey, ChordMod};
    let chord = Chord::new(ChordKey::Char('l'))
        .with(ChordMod::Primary)
        .with(ChordMod::Shift);
    if !tx.by_keys()
        || tx.focused() != Some("data-grid-scroll")
        || !chord.matches_tx(ev, tx)
        || !state.grid.has_selection()
        || state.grid.is_row_selection()
    {
        return false;
    }
    let Some(lease) = eligible(state) else {
        return false;
    };
    if state.table_detail.grid_focus != Some(lease) {
        return false;
    }
    let (row, raw) = state.grid.focus();
    let Some(display) = state.grid.displayed_index(raw) else {
        return false;
    };
    if !grid_offer(state, row, raw) {
        return false;
    }
    if !tx.key_repeat() {
        open_grid_look(state, lease, row, display, raw, false, tx);
    }
    true
}
