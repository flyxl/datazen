//! Detail for the current ordinary SQLite Table Data read only.
use rune::{El, Tx};
use std::{cell::RefCell, rc::Rc};

use super::{
    freeze::{header_lease, HeaderLease},
    model::QuickLookWrite,
    quick_look::{self, FieldOwner, Source, Ticket},
};
use crate::{
    components::data_table::detail_panel::{
        owned_quick_look_key, DetailPanel, DetailPanelState, OwnedField,
    },
    AppState,
};

#[derive(Default)]
pub(crate) struct TableDetail {
    lease: Option<HeaderLease>,
    serial: u64,
    visibility: u64,
    panel: DetailPanelState,
    detached_input: DetailPanelState,
    detached_look_edit: rune::TextEdit,
    look: quick_look::Slot,
    look_field: Option<FieldOwner>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    picker: Option<Ticket>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    binary_write: Option<(
        Ticket,
        std::sync::mpsc::Receiver<datazen_ui_api::NativeBinaryFileSaveOutcome>,
    )>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    binary_feedback: Option<(Ticket, &'static str)>,
    grid_focus: Option<HeaderLease>,
    retired_modal: Option<&'static str>,
    candidates: RefCell<FieldCandidates>,
}

impl TableDetail {
    fn retire_look(&mut self) {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            self.picker = None;
            self.binary_feedback = None;
        }
        if self.look.retire(None) {
            self.retired_modal = self
                .look_field
                .map(|field| quick_look::modal_key(field.source));
        }
        self.look_field = None;
    }

    pub(crate) fn dismiss(&mut self) {
        self.serial = self.serial.saturating_add(1);
        self.lease = None;
        self.retire_look();
        self.candidates.get_mut().clear();
        self.panel = DetailPanelState::default();
        self.detached_input = DetailPanelState::default();
    }
}

fn eligible(state: &AppState) -> Option<HeaderLease> {
    // The stock HeaderLease admits only TabKind::Table. The new Navigator
    // native_objects override owns distinct TabKind::Object tabs; do not
    // reach into its private state or construct its view to decide this.
    state
        .grid
        .has_detail_provenance()
        .then(|| header_lease(state))
        .flatten()
}

pub(crate) fn available(state: &AppState) -> bool {
    eligible(state).is_some()
}

/// Whether a Space hint is valid *when this grid receives keyboard focus*.
/// This is deliberately independent of the old focus stamp: only the key
/// event can prove current Rune focus, keyboard modality and key modifiers.
pub(crate) fn can_hint_space_when_focused(state: &AppState) -> bool {
    eligible(state).is_some()
        && state.grid.detail_row_owner().is_some()
        && state.table_detail.serial != u64::MAX
}

pub(crate) fn is_open(state: &AppState) -> bool {
    state.table_detail.lease.is_some() && state.table_detail.lease == eligible(state)
}

pub(crate) fn toggle_for(state: &AppState) -> Option<impl Fn(&mut AppState, &mut Tx) + 'static> {
    let lease = eligible(state)?;
    let serial = state.table_detail.serial;
    Some(move |s: &mut AppState, tx: &mut Tx| {
        if eligible(s) != Some(lease) || s.table_detail.serial != serial {
            return;
        }
        if toggle(s, lease) {
            if tx
                .focused()
                .is_some_and(|key| key.starts_with("detail-panel-"))
            {
                tx.focus(
                    "content-toolbar-detail-toggle",
                    tx.by_keys() || tx.focus_visible(),
                );
            }
        }
    })
}

fn toggle(state: &mut AppState, lease: HeaderLease) -> bool {
    if eligible(state) != Some(lease) || state.table_detail.serial == u64::MAX {
        return false;
    }
    let closing = is_open(state);
    state.table_detail.dismiss();
    if !closing {
        state.table_detail.lease = Some(lease);
    }
    closing
}

pub(super) fn focus_grid_from_cell(
    state: &mut AppState,
    lease: HeaderLease,
    row: u32,
    raw: u32,
    tx: &mut Tx,
) {
    if eligible(state) == Some(lease)
        && state.grid.has_loaded_cell(row, raw)
        && state.grid.displayed_index(raw).is_some()
    {
        state.table_detail.grid_focus = Some(lease);
        tx.focus("data-grid-scroll", false);
    }
}

pub(super) fn owns_grid_space(
    state: &AppState,
    lease: HeaderLease,
    ev: &rune::KeyEvent,
    tx: &Tx,
) -> bool {
    tx.by_keys()
        && tx.focused() == Some("data-grid-scroll")
        && state.table_detail.grid_focus == Some(lease)
        && ev.mods == rune::Mods::default()
        && matches!(&ev.key, rune::Key::Text(key) if key == " ")
        && eligible(state) == Some(lease)
        && state.grid.detail_row_owner().is_some()
}

pub(super) fn toggle_from_grid_space(state: &mut AppState, ev: &rune::KeyEvent, tx: &Tx) -> bool {
    let Some(lease) = eligible(state) else {
        return false;
    };
    if !owns_grid_space(state, lease, ev, tx) {
        return false;
    }
    if !tx.key_repeat() {
        toggle(state, lease);
    }
    true
}

fn owns(state: &AppState, lease: HeaderLease, serial: u64) -> bool {
    state.table_detail.serial == serial
        && state.table_detail.lease == Some(lease)
        && eligible(state) == Some(lease)
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let mut retired = state.table_detail.lease.is_some() && !is_open(state);
    if retired {
        state.table_detail.dismiss();
    }
    if state.table_detail.look.has_open() && !blocks_grid_keys(state) {
        state.table_detail.retire_look();
        retired = true;
    }
    if let Some(key) = state.table_detail.retired_modal.take() {
        if tx.focused().is_some_and(|focus| {
            focus == key
                || focus
                    .strip_prefix(key)
                    .is_some_and(|suffix| suffix.starts_with('-'))
        }) {
            tx.blur();
        }
    }
    if let Some(serial) = tx.focused().and_then(|key| {
        key.strip_prefix("detail-panel-search-input-")
            .or_else(|| key.strip_prefix("detail-panel-search-clear-"))
            .and_then(|serial| serial.parse::<u64>().ok())
    }) {
        if !is_open(state) || serial != state.table_detail.serial {
            tx.blur();
        }
    }
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        retired |= poll_binary(state, tx);
    }
    retired | state.table_detail.look.poll_image(tx)
}

fn search_target(state: &mut AppState, lease: HeaderLease, serial: u64) -> &mut DetailPanelState {
    if owns(state, lease, serial) {
        &mut state.table_detail.panel
    } else {
        state.table_detail.detached_input = DetailPanelState::default();
        &mut state.table_detail.detached_input
    }
}

// Kept at dismissal scope rather than inferred from a string value, so
// typing then restoring the same Search text still retires an old field action.
fn search_changed(state: &mut AppState, lease: HeaderLease, serial: u64) {
    if owns(state, lease, serial) {
        state.table_detail.visibility = state
            .table_detail
            .visibility
            .checked_add(1)
            .expect("finite committed Detail search edits");
    }
}

fn current_field(state: &AppState, field: FieldOwner) -> Option<HeaderLease> {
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

fn can_edit(state: &AppState, field: FieldOwner, replacement: Option<&str>) -> bool {
    write_origin(state, field, replacement).is_some()
}

fn look_edit_target(state: &mut AppState, ticket: Ticket) -> &mut rune::TextEdit {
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

fn save_look(state: &mut AppState, ticket: Ticket, tx: &mut Tx) {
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

fn open_look(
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

fn close_look(state: &mut AppState, ticket: Ticket, tx: &mut Tx) {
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

fn apply_look_intent(
    state: &mut AppState,
    ticket: Ticket,
    intent: super::quick_look_structured::Intent,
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

type CandidateOwner = (HeaderLease, u64, u32, u64, u64);
type Candidate = (u32, Rc<quick_look::Snapshot>, bool);

#[derive(Default)]
struct FieldCandidates {
    owner: Option<CandidateOwner>,
    bytes: usize,
    entries: Vec<Candidate>,
}

impl FieldCandidates {
    fn clear(&mut self) {
        *self = Self::default();
    }

    fn for_field(
        &mut self,
        owner: CandidateOwner,
        raw: u32,
        live: &quick_look::Live<'_>,
        admit: impl FnOnce() -> bool,
    ) -> Option<Rc<quick_look::Snapshot>> {
        if self.owner != Some(owner) {
            *self = Self {
                owner: Some(owner),
                ..Self::default()
            };
        }
        if let Some((_, snapshot, eligible)) = self.entries.iter().find(|entry| entry.0 == raw) {
            // These values should be immutable for one lease; fail closed if not.
            return (*eligible && live.matches_snapshot(snapshot)).then(|| Rc::clone(snapshot));
        }
        let size = live.byte_len();
        if size > 16 * 1024 || self.entries.len() == 64 || size > 128 * 1024 - self.bytes {
            return None;
        }
        let snapshot = Rc::new(live.snapshot());
        let allowed = admit();
        self.entries.push((raw, Rc::clone(&snapshot), allowed));
        self.bytes += size;
        allowed.then_some(snapshot)
    }
}

fn candidate(
    state: &AppState,
    lease: HeaderLease,
    field: FieldOwner,
) -> Option<Rc<quick_look::Snapshot>> {
    if current_field(state, field) != Some(lease) {
        return None;
    }
    let live = quick_look::live(&state.grid, lease, field)?;
    let owner = (
        lease,
        field.drawer_epoch,
        field.row,
        field.row_revision,
        field.visibility_epoch,
    );
    state
        .table_detail
        .candidates
        .borrow_mut()
        .for_field(owner, field.raw, &live, || {
            quick_look::can_open(&state.grid, field)
        })
}

fn selected_fields(
    state: &AppState,
    lease: HeaderLease,
    row: u32,
    row_revision: u64,
) -> Option<Vec<OwnedField<'_>>> {
    let grid = &state.grid;
    if !(0..grid.cols).any(|raw| grid.has_loaded_cell(row, raw)) {
        return None;
    }
    (0..grid.cols)
        .map(|raw| {
            let owner = FieldOwner {
                drawer_epoch: state.table_detail.serial,
                row,
                row_revision,
                visibility_epoch: state.table_detail.visibility,
                raw,
                source: Source::Detail,
            };
            Some(OwnedField {
                raw,
                name: grid.column_name(raw)?,
                declared_type: grid.column_type(raw),
                value: grid.detail_value(row, raw),
                quick_look: candidate(state, lease, owner).is_some(),
            })
        })
        .collect()
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) -> Option<El> {
    if let Some(field) = state.table_detail.look_field {
        if let Some(live) = current_field(state, field)
            .and_then(|lease| quick_look::live(&state.grid, lease, field))
        {
            let editable = can_edit(state, field, None);
            let save_enabled = editable
                && state
                    .table_detail
                    .look
                    .current(&live)
                    .and_then(|look| state.table_detail.look.edit(look.ticket(), &live))
                    .is_some_and(|edit| can_edit(state, field, Some(&edit.text)));
            quick_look::mount(
                &state.table_detail.look,
                &live,
                dark,
                layer,
                close_look,
                apply_look_intent,
                editable,
                save_enabled,
                look_edit_target,
                save_look,
                state.desktop.supports_owned_binary_file_save(),
                binary_can_pick(state),
                binary_feedback(state, &live),
                request_binary_save,
            );
        }
    }

    let lease = state.table_detail.lease?;
    let serial = state.table_detail.serial;
    if !owns(state, lease, serial) {
        return None;
    }
    let owner = state.grid.detail_row_owner();
    let visibility = state.table_detail.visibility;
    let fields = owner.and_then(|(row, revision)| selected_fields(state, lease, row, revision));
    let export = owner.and_then(|(row, _)| {
        super::native_export::trigger(
            state,
            dark,
            "detail-panel-export",
            crate::components::data_table::data_export_dialog_options::ExportScope::CurrentPage,
            Some(row),
        )
    });
    let presentation_source = super::native_column_presentation::dialog_source(state);
    let presentation_presenter = super::native_column_presentation_snapshot::timestamp_presenter();
    let mut panel = DetailPanel::<AppState>::new(&state.table_detail.panel)
        .open(true)
        .header_action(export)
        .owned_read_only(fields.as_deref(), serial)
        .host(move |state| search_target(state, lease, serial))
        .on_owned_search(
            move |state, _| search_changed(state, lease, serial),
            move |state, _| {
                if owns(state, lease, serial) && !state.table_detail.panel.query_text().is_empty() {
                    state.table_detail.panel.query = rune::TextEdit::new(String::new());
                    search_changed(state, lease, serial);
                }
            },
        );
    if let Some(source) = presentation_source.as_ref() {
        panel = panel
            .presentation_snapshot(&state.column_presentation.snapshot)
            .presentation_source(source)
            .presentation_registry(&state.column_presentation.registry)
            .presentation_presenter(&presentation_presenter)
            .on_open_column_presentation(move |state, column| {
                if owns(state, lease, serial) {
                    super::native_column_presentation::open_from_detail(state, lease, column);
                }
            });
    }
    if let (Some((row, row_revision)), Some(fields)) = (owner, fields.as_ref()) {
        let offered: Vec<_> = fields
            .iter()
            .filter_map(|field| {
                if !field.quick_look {
                    return None;
                }
                let owner = FieldOwner {
                    drawer_epoch: serial,
                    row,
                    row_revision,
                    visibility_epoch: visibility,
                    raw: field.raw,
                    source: Source::Detail,
                };
                let snapshot = candidate(state, lease, owner)?;
                Some((
                    field.raw,
                    field.name.to_owned(),
                    field.declared_type?.to_owned(),
                    snapshot,
                ))
            })
            .collect();
        if !offered.is_empty() {
            panel = panel.on_owned_quick_look(
                row,
                row_revision,
                visibility,
                move |state: &mut AppState, raw, tx| {
                    if let Some((_, name, ty, text)) = offered.iter().find(|entry| entry.0 == raw) {
                        open_look(
                            state,
                            FieldOwner {
                                drawer_epoch: serial,
                                row,
                                row_revision,
                                visibility_epoch: visibility,
                                raw,
                                source: Source::Detail,
                            },
                            name,
                            ty,
                            text,
                            tx,
                        );
                    }
                },
            );
        }
    }
    let aside = panel.build(dark, layer);
    aside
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

pub(super) fn grid_offer(state: &AppState, row: u32, raw: u32) -> bool {
    quick_look::can_open(&state.grid, grid_field(state, row, raw, false))
}

pub(super) fn open_grid_look(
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
pub(super) fn open_grid_middle(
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

pub(super) fn grid_shortcut(state: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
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

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn current_binary(state: &AppState, ticket: Ticket) -> Option<Vec<u8>> {
    let field = state.table_detail.look_field?;
    let live = quick_look::live(&state.grid, current_field(state, field)?, field)?;
    state
        .table_detail
        .look
        .current(&live)
        .filter(|look| look.ticket() == ticket)?;
    Some(live.binary_bytes()?.to_vec())
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn request_binary_save(state: &mut AppState, ticket: Ticket, tx: &mut Tx) {
    use super::binary_save;
    if !binary_can_pick(state) {
        return;
    }
    let Some(bytes) = current_binary(state, ticket) else {
        return;
    };
    let name = state
        .table_detail
        .look_field
        .and_then(|field| quick_look::live(&state.grid, current_field(state, field)?, field))
        .and_then(|live| state.table_detail.look.current(&live))
        .map(|look| {
            let stem = look
                .column
                .replace(|c: char| c.is_control() || c == '/' || c == '\\', "_");
            let ext = look.image.as_ref().map_or("bin", |image| image.extension);
            format!("{stem}.{ext}")
        });
    state.table_detail.picker = Some(ticket);
    state.table_detail.binary_feedback = None;
    let options = rune::FileDialogOptions {
        title: crate::i18n::with_language(state.builtin_language(), || {
            crate::i18n::t("detail.binarySaveFile").to_owned()
        }),
        file_name: name,
        ..Default::default()
    };
    tx.save_file(options, move |state: &mut AppState, answer, tx| {
        if state.table_detail.picker != Some(ticket) {
            return;
        }
        state.table_detail.picker = None;
        let current = current_binary(state, ticket);
        let path = match answer {
            Ok(choice) => match binary_save::approved_destination(
                choice.as_deref(),
                &bytes,
                current.as_deref(),
            ) {
                Ok(Some(path)) => path.to_path_buf(),
                Ok(None) => return,
                Err(()) => {
                    state.table_detail.binary_feedback =
                        Some((ticket, "detail.binaryPickerUnavailable"));
                    return;
                }
            },
            Err(_) => {
                state.table_detail.binary_feedback =
                    Some((ticket, "detail.binaryPickerUnavailable"));
                return;
            }
        };
        match state.desktop.begin_owned_binary_file_save(path, bytes) {
            Ok(receiver) => {
                state.table_detail.binary_write = Some((ticket, receiver));
                tx.wake_after(std::time::Duration::from_millis(25));
            }
            Err(_) => {
                state.table_detail.binary_feedback = Some((ticket, "detail.binarySaveUnavailable"))
            }
        }
    });
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn poll_binary(state: &mut AppState, tx: &mut Tx) -> bool {
    use datazen_ui_api::NativeBinaryFileSaveOutcome as Outcome;
    use std::sync::mpsc::TryRecvError;
    let Some((ticket, receiver)) = state.table_detail.binary_write.as_ref() else {
        return false;
    };
    let ticket = *ticket;
    let result = match receiver.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => {
            tx.wake_after(std::time::Duration::from_millis(25));
            return false;
        }
        Err(TryRecvError::Disconnected) => Outcome::PublishedDurabilityUnknown,
    };
    state.table_detail.binary_write = None;
    if current_binary(state, ticket).is_some() {
        state.table_detail.binary_feedback = Some((
            ticket,
            match result {
                Outcome::Saved => "detail.binaryFileSaved",
                Outcome::NotPublished => "detail.binarySaveFailed",
                Outcome::PublishedDurabilityUnknown => "detail.binaryFileDurabilityUnknown",
            },
        ));
    }
    true
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn binary_can_pick(state: &AppState) -> bool {
    state.desktop.supports_owned_binary_file_save()
        && state.table_detail.picker.is_none()
        && state.table_detail.binary_write.is_none()
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn binary_can_pick(_: &AppState) -> bool {
    false
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn binary_feedback(state: &AppState, live: &quick_look::Live<'_>) -> Option<&'static str> {
    state
        .table_detail
        .binary_feedback
        .filter(|(ticket, _)| {
            state
                .table_detail
                .look
                .current(live)
                .is_some_and(|look| look.ticket() == *ticket)
        })
        .map(|(_, status)| status)
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn binary_feedback(_: &AppState, _: &quick_look::Live<'_>) -> Option<&'static str> {
    None
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn request_binary_save(_: &mut AppState, _: Ticket, _: &mut Tx) {}

#[cfg(test)]
mod space_hint_tests {
    use super::*;
    use crate::types::{Section, TableView};
    use datazen_ui_api::{
        Catalog, ConnectionProfile, DatabaseNode, NativeCellCopyKind, NativeTablePage,
        NativeTableRowCount, SchemaNode, TabKind, TablePage,
    };

    #[test]
    fn space_hint_needs_live_detail_owner_and_one_selected_row_not_focus_memory() {
        let mut state = AppState::default();
        state.desktop = Box::new(crate::data_grid::tests::FileGrid);
        state.active = Section::Workspace;
        state.table_view = TableView::Data;
        state.desktop_connection = Some("fixture".into());
        state.navigator_value_search_session_generation = Some(10);
        state.desktop_connections = Some(vec![ConnectionProfile {
            id: "fixture".into(),
            name: "Fixture".into(),
            engine: "sqlite".into(),
            host: None,
        }]);
        state.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "db".into(),
                schemas: vec![SchemaNode {
                    name: "schema".into(),
                    tables: vec!["a".into()],
                    views: vec![],
                }],
            }],
        });
        state.tabs.open(TabKind::Table, "a").unwrap();
        state.grid.load_native_table_page(&NativeTablePage {
            page: TablePage {
                table: "a".into(),
                columns: vec!["name".into()],
                rows: vec![vec!["one".into()], vec!["two".into()]],
                page: 0,
                page_size: 25,
                total_rows: 2,
                sort: None,
                filter: None,
                primary_key: vec![],
                read_only: Some("read-only fixture".into()),
            },
            applied_plan: None,
            cell_copy_kinds: vec![
                vec![NativeCellCopyKind::Text],
                vec![NativeCellCopyKind::Text],
            ],
            column_types: vec![],
            row_count: NativeTableRowCount::Exact(2),
            bounded_offset: false,
        });

        assert!(available(&state));
        assert!(!can_hint_space_when_focused(&state));
        state.grid.select(0, 0);
        assert!(state.table_detail.grid_focus.is_none());
        assert!(can_hint_space_when_focused(&state));
        state.grid.click_cell(1, 0, true);
        assert!(!can_hint_space_when_focused(&state));
        state.grid.select(1, 0);
        assert!(can_hint_space_when_focused(&state));

        state.table_loading = Some(42);
        assert!(!can_hint_space_when_focused(&state));
        state.table_loading = None;
        state.table_detail.serial = u64::MAX;
        assert!(!can_hint_space_when_focused(&state));
        state.table_detail.serial = 0;
        state.tabs.open(TabKind::Query, "Query").unwrap();
        assert!(!can_hint_space_when_focused(&state));
    }
}
