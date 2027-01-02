//! Detail for the current ordinary Table Data, using its live selection.
mod binary;
mod inline;
mod look;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use binary::poll_binary;
use binary::{binary_can_pick, binary_feedback, request_binary_save};
pub(crate) use look::blocks_grid_keys;
use look::{
    apply_look_intent, can_edit, close_look, current_field, look_edit_target, open_look, save_look,
};
pub(super) use look::{grid_offer, grid_shortcut, open_grid_look, open_grid_middle};

use rune::{El, Tx};
use std::{cell::RefCell, rc::Rc};

use super::{
    freeze::{header_lease, HeaderLease},
    quick_look::{self, FieldOwner, Source, Ticket},
};
use crate::{
    components::data_table::detail_panel::{DetailPanel, DetailPanelState, OwnedField},
    AppState,
};

#[derive(Default)]
pub(crate) struct TableDetail {
    lease: Option<HeaderLease>,
    serial: u64,
    visibility: u64,
    panel: DetailPanelState,
    inline: inline::Slot,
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
        self.inline.cancel();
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

pub(super) fn owns_bulk_input(state: &AppState) -> bool {
    inline::owns_bulk_input(state)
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
    retired |= inline::poll(state, tx);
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
    let inline_allowed = grid.is_editable()
        && inline::allowed(state)
        && grid.detail_inline_keys_valid(row, row_revision);
    let single_row = grid.detail_row_owner() == Some((row, row_revision));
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
                quick_look: single_row && candidate(state, lease, owner).is_some(),
                editable_text: inline_allowed
                    && grid
                        .owned_inline_text_source(row, row_revision, raw)
                        .is_some(),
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
    // Display a real selected representative for multi-row Table Details.
    // The existing single-row owner remains the only export/Quick Look route.
    let owner = state.grid.table_detail_row();
    let visibility = state.table_detail.visibility;
    let fields = owner.and_then(|owner| selected_fields(state, lease, owner.row, owner.revision));
    let export = state.grid.detail_row_owner().and_then(|(row, _)| {
        super::native_export::trigger(
            state,
            dark,
            "detail-panel-export",
            crate::components::data_table::data_export_dialog_options::ExportScope::CurrentPage,
            Some(row),
        )
    });
    let time_display_current = owner.is_some() && state.time_display_paint_is_current();
    let display_label = |raw: u32, text: &str| {
        let row = owner?.row;
        super::native_column_presentation::table_cell_label(
            state,
            &state.grid,
            row,
            raw,
            text,
            time_display_current,
        )
        .map(super::native_column_presentation::PresentedCellLabel::into_text)
    };
    let mut panel = DetailPanel::<AppState>::new(&state.table_detail.panel)
        .open(true)
        .header_action(export)
        .owned_read_only(fields.as_deref(), serial)
        .row_index(owner.map(|owner| owner.row as usize))
        .selected_rows(owner.map_or(0, |owner| owner.count))
        .owned_display_label(&display_label)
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
    if super::native_column_presentation::target(state).is_some() {
        // The owned drawer already reads the actual grid's display label.
        // Only wire the real owner action; the shared dialog prepares its
        // own plan when mounted, not once per Detail render.
        panel = panel.on_open_column_presentation(move |state, column| {
            if owns(state, lease, serial) {
                super::native_column_presentation::open_from_detail(state, lease, column);
            }
        });
    }
    if let (Some(owner), Some(fields)) = (owner, fields.as_ref()) {
        let row = owner.row;
        let row_revision = owner.revision;
        panel = panel.on_owned_inline(inline::mount(state, dark), move |state, raw, tx| {
            inline::begin(
                state,
                lease,
                FieldOwner {
                    drawer_epoch: serial,
                    row,
                    row_revision,
                    visibility_epoch: visibility,
                    raw,
                    source: Source::Detail,
                },
                tx,
            );
        });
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

#[cfg(test)]
mod space_hint_tests;
