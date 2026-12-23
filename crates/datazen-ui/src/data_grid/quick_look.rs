//! Quick Look for the owned table grid and row detail routes.

use rune::{col, text, text_input, El, TextEdit, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use super::{
    freeze::{blocks_grid_keys, header_lease, HeaderLease},
    DataGrid,
};
use crate::{
    components::data_table::detail_panel::{owned_quick_look_key, OwnedValue},
    i18n::t,
    ui::{
        dialog::{focused_enter, Dialog},
        kit::kit,
    },
    AppState,
};

use super::quick_look_structured::{Intent, Structured};

const MAX_BYTES: usize = 16 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FieldOwner {
    pub drawer_epoch: u64,
    pub row: u32,
    pub row_revision: u64,
    pub visibility_epoch: u64,
    pub raw: u32,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Source {
    Detail,
    Grid {
        selected: Option<(u32, u64)>,
        restore_grid: bool,
    },
    GridMiddle {
        selected: Option<(u32, u64)>,
        restore_grid: bool,
        display: u32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Owner {
    table: HeaderLease,
    field: FieldOwner,
}

pub(super) struct Live<'a> {
    owner: Owner,
    column: &'a str,
    declared_type: &'a str,
    delivered: Delivered<'a>,
}

#[derive(Clone, Copy)]
enum Delivered<'a> {
    Text(&'a str),
    Binary(&'a [u8]),
}

#[derive(PartialEq, Eq)]
pub(super) enum Snapshot {
    Text(String),
    Binary(Vec<u8>),
}

impl Delivered<'_> {
    fn snapshot(self) -> Snapshot {
        match self {
            Self::Text(text) => Snapshot::Text(text.to_owned()),
            Self::Binary(bytes) => Snapshot::Binary(bytes.to_vec()),
        }
    }
}

impl Live<'_> {
    pub(super) fn byte_len(&self) -> usize {
        match self.delivered {
            Delivered::Text(value) => value.len(),
            Delivered::Binary(value) => value.len(),
        }
    }

    pub(super) fn snapshot(&self) -> Snapshot {
        self.delivered.snapshot()
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub(super) fn binary_bytes(&self) -> Option<&[u8]> {
        match self.delivered {
            Delivered::Binary(bytes) => Some(bytes),
            Delivered::Text(_) => None,
        }
    }

    pub(super) fn matches_snapshot(&self, snapshot: &Snapshot) -> bool {
        match (self.delivered, snapshot) {
            (Delivered::Text(value), Snapshot::Text(raw)) => value == raw,
            (Delivered::Binary(value), Snapshot::Binary(raw)) => value == raw.as_slice(),
            _ => false,
        }
    }
}

/// Requires the caller to resolve the exact currently active Detail owner.
/// The live table and its loaded source selection are independently checked.
pub(super) fn table_lease(state: &AppState) -> Option<HeaderLease> {
    if blocks_grid_keys(state) {
        return None;
    }
    header_lease(state)
}

// Acquire table_lease before borrowing the grid and modal slot separately;
// callers must not carry it across await, frame or state changes.
pub(super) fn live(grid: &DataGrid, table: HeaderLease, field: FieldOwner) -> Option<Live<'_>> {
    let (column, declared_type, delivered) = delivered(grid, field)?;
    Some(Live {
        owner: Owner { table, field },
        column,
        declared_type,
        delivered,
    })
}

fn delivered(grid: &DataGrid, field: FieldOwner) -> Option<(&str, &str, Delivered<'_>)> {
    let owns_row = match field.source {
        Source::Detail => {
            field.drawer_epoch != 0
                && grid.detail_row_owner() == Some((field.row, field.row_revision))
        }
        Source::Grid { selected, .. } => grid.detail_row_owner() == selected,
        Source::GridMiddle {
            selected, display, ..
        } => {
            grid.detail_row_owner() == selected
                && grid.displayed_raw(display) == Some(field.raw)
                && grid.has_loaded_cell(field.row, field.raw)
        }
    };
    if !owns_row || grid.displayed_index(field.raw).is_none() {
        return None;
    }
    let column = grid
        .column_name(field.raw)
        .filter(|v| !v.trim().is_empty())?;
    let ty = grid.column_type(field.raw)?;
    let bytes = if matches!(field.source, Source::GridMiddle { .. }) {
        grid.grid_binary(field.row, field.raw)
    } else {
        grid.detail_row_owner()
            .filter(|(row, _)| *row == field.row)
            .and_then(|(_, revision)| grid.detail_binary(field.row, revision, field.raw))
    };
    let value = if let Some(bytes) = bytes {
        Delivered::Binary(bytes)
    } else {
        let OwnedValue::Text(text) = grid.detail_value(field.row, field.raw) else {
            return None;
        };
        Delivered::Text(text)
    };
    Some((column, ty, value))
}

pub(super) fn can_open(grid: &DataGrid, field: FieldOwner) -> bool {
    delivered(grid, field).is_some_and(|(_, ty, value)| match value {
        Delivered::Text(raw) => classify(ty, raw).is_some(),
        Delivered::Binary(_) => true,
    })
}

/// Cheap paint-time screen. Exact structured validation stays on the
/// physical press and never parses every painted row.
pub(super) fn may_have_middle(grid: &DataGrid, row: u32, raw: u32) -> bool {
    if grid.grid_binary(row, raw).is_some() {
        return true;
    }
    let (Some(ty), OwnedValue::Text(text)) = (grid.column_type(raw), grid.detail_value(row, raw))
    else {
        return false;
    };
    eligible(ty, text)
        || (["TEXT", "VARCHAR", "CLOB"]
            .iter()
            .any(|t| ty.eq_ignore_ascii_case(t))
            && text.len() <= MAX_BYTES
            && looks_structured(text))
}

fn classify(ty: &str, raw: &str) -> Option<Option<Structured>> {
    if eligible(ty, raw) {
        Some(None)
    } else {
        Structured::from_delivery(ty, OwnedValue::Text(raw)).map(Some)
    }
}

fn looks_structured(value: &str) -> bool {
    matches!(
        value.trim_start().as_bytes().first().copied(),
        Some(b'{' | b'[')
    )
}

fn eligible(ty: &str, value: &str) -> bool {
    // Preserve d2fa's restricted plain-text behavior; do not classify from
    // rendered strings, JSON shape, NULL, short values or opaque BLOBs.
    ["TEXT", "VARCHAR", "CLOB"]
        .iter()
        .any(|t| ty.eq_ignore_ascii_case(t))
        && value.len() <= MAX_BYTES
        && !looks_structured(value)
        && value.chars().take(121).count() > 120
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Ticket(u64);

pub(super) struct Look {
    ticket: Ticket,
    owner: Owner,
    pub column: String,
    pub declared_type: String,
    payload: Snapshot,
    structured: Option<Structured>,
    edit: Option<TextEdit>,
    pub(super) image: Option<super::quick_look_binary::PreviewImage>,
    image_ready: bool,
}

impl Look {
    pub(super) fn ticket(&self) -> Ticket {
        self.ticket
    }

    fn matches(&self, live: &Live<'_>) -> bool {
        self.owner == live.owner
            && self.column == live.column
            && self.declared_type == live.declared_type
            && live.matches_snapshot(&self.payload)
    }
}

#[derive(Default)]
pub(super) struct Slot {
    serial: u64,
    value: Option<Look>,
}

pub(super) struct FocusReturn {
    pub key: Option<String>,
    pub visible: bool,
}

impl Slot {
    pub(super) fn open(&mut self, live: Live<'_>, editable: bool) -> Option<Ticket> {
        if self.value.is_some() {
            return None;
        }
        let structured = match live.delivered {
            Delivered::Text(raw) => classify(live.declared_type, raw)?,
            Delivered::Binary(_) => None,
        };
        let edit = match (editable, live.delivered) {
            (true, Delivered::Text(raw)) => Some(TextEdit::new(raw)),
            _ => None,
        };
        let image = match live.delivered {
            Delivered::Binary(bytes) => super::quick_look_binary::load_image(bytes),
            Delivered::Text(_) => None,
        };
        self.serial = self.serial.checked_add(1)?;
        let ticket = Ticket(self.serial);
        self.value = Some(Look {
            ticket,
            owner: live.owner,
            column: live.column.to_owned(),
            declared_type: live.declared_type.to_owned(),
            payload: live.snapshot(),
            structured,
            edit,
            image,
            image_ready: false,
        });
        Some(ticket)
    }

    pub(super) fn current(&self, live: &Live<'_>) -> Option<&Look> {
        self.value.as_ref().filter(|look| look.matches(live))
    }

    pub(super) fn poll_image(&mut self, tx: &mut Tx) -> bool {
        let Some(look) = self.value.as_mut().filter(|look| !look.image_ready) else {
            return false;
        };
        let Some(preview) = &look.image else {
            return false;
        };
        if !preview.image.is_ready() {
            tx.wake_after(std::time::Duration::from_millis(32));
            return false;
        }
        look.image_ready = true;
        true
    }

    pub(super) fn edit(&self, ticket: Ticket, live: &Live<'_>) -> Option<&TextEdit> {
        self.current(live)
            .filter(|look| look.ticket == ticket)?
            .edit
            .as_ref()
    }

    pub(super) fn edit_mut(&mut self, ticket: Ticket, live: &Live<'_>) -> Option<&mut TextEdit> {
        self.value
            .as_mut()
            .filter(|look| look.ticket == ticket && look.matches(live))?
            .edit
            .as_mut()
    }

    /// Revalidate before closing; stale handlers cannot close replacements
    /// or restore a retired field. Keyboard dismissal restores the ring;
    /// pointer close restores the widget without a keyboard ring.
    pub(super) fn close(
        &mut self,
        ticket: Ticket,
        live: &Live<'_>,
        by_keyboard: bool,
    ) -> Option<FocusReturn> {
        let look = self.current(live).filter(|look| look.ticket == ticket)?;
        let f = look.owner.field;
        let key = match f.source {
            Source::Detail => Some(owned_quick_look_key(
                f.drawer_epoch,
                f.row,
                f.row_revision,
                f.visibility_epoch,
                f.raw,
            )),
            Source::Grid {
                restore_grid: true, ..
            }
            | Source::GridMiddle {
                restore_grid: true, ..
            } => Some("data-grid-scroll".to_owned()),
            Source::Grid { .. } | Source::GridMiddle { .. } => None,
        };
        self.value.take();
        Some(FocusReturn {
            key,
            visible: by_keyboard,
        })
    }

    pub(super) fn retire(&mut self, live: Option<&Live<'_>>) -> bool {
        if self.value.is_some() && live.is_none_or(|live| self.current(live).is_none()) {
            self.value.take();
            return true;
        }
        false
    }

    pub(super) fn apply_intent(&mut self, ticket: Ticket, live: &Live<'_>, intent: Intent) -> bool {
        let Some(look) = self
            .value
            .as_mut()
            .filter(|look| look.ticket == ticket && look.matches(live))
        else {
            return false;
        };
        let Delivered::Text(raw) = live.delivered else {
            return false;
        };
        look.structured
            .as_mut()
            .is_some_and(|view| view.matches_delivery(OwnedValue::Text(raw)) && view.apply(intent))
    }

    pub(super) fn has_open(&self) -> bool {
        self.value.is_some()
    }
}

pub(super) fn modal_key(source: Source) -> &'static str {
    match source {
        Source::Detail => "table-detail-quick-look",
        Source::Grid { .. } | Source::GridMiddle { .. } => "table-cell-quick-look",
    }
}

/// Render only an exact current ticket. The owner supplies the sole close
/// callback, which must reacquire its live field before calling Slot::close.
/// Nothing here auto-focuses a detached grid, edits, saves or exports.
pub(super) fn mount<S: 'static>(
    slot: &Slot,
    live: &Live<'_>,
    dark: bool,
    layer: &mut Vec<El>,
    request_close: impl Fn(&mut S, Ticket, &mut Tx) + Clone + 'static,
    send_intent: impl Fn(&mut S, Ticket, Intent) + Clone + 'static,
    editable: bool,
    save_enabled: bool,
    edit_target: impl for<'a> Fn(&'a mut S, Ticket) -> &'a mut TextEdit + Clone + 'static,
    request_save: impl Fn(&mut S, Ticket, &mut Tx) + Clone + 'static,
    export_supported: bool,
    export_binary: bool,
    export_feedback: Option<&'static str>,
    request_binary: impl Fn(&mut S, Ticket, &mut Tx) + Clone + 'static,
) -> bool {
    let Some(look) = slot.current(live) else {
        return false;
    };
    let ticket = look.ticket();
    let modal = modal_key(look.owner.field.source);
    let mut appearance = kit(dark).clone();
    appearance.c.bg_base = appearance.c.surface_weak;
    appearance.c.bg_icon_button_contrast = appearance.c.bg_accent;
    appearance.c.submit_highlight = appearance.c.bg_accent.alpha(0.0);
    let k = &appearance;
    let on_cancel = request_close.clone();
    let plain = |raw: &str| {
        col()
            .w_full()
            .min_w(0.0)
            .padding(12.0)
            .radius(9.0)
            .fill(k.c.surface_base)
            .border(1.0, k.c.border_base)
            .child(
                text(raw.to_owned())
                    .key(format!("{modal}-content"))
                    .min_w(0.0)
                    .font(k.ty.mono)
                    .color(k.c.text_base)
                    .wrap(),
            )
    };
    let edit = look.edit.as_ref().filter(|_| editable);
    let body = if let Some(edit) = edit {
        let newline = edit_target.clone();
        col()
            .key(format!("{modal}-editor"))
            .w_full()
            .h(224.0)
            .radius(9.0)
            .fill(k.c.surface_base)
            .border(1.0, k.c.border_base)
            .focus_within_ring(1.0, -1.0, k.c.border_focus)
            .scroll_xy()
            .child(
                text_input(edit, TextStyle::new(12.0, 400.0).mono().lh(16.0))
                    .key("input")
                    .label(look.column.clone())
                    .w_full()
                    .min_h(222.0)
                    .padding(12.0)
                    .color(k.c.text_base)
                    .caret(k.c.text_base, k.selection())
                    .on_edit(move |state: &mut S| edit_target(state, ticket))
                    .on_submit(move |state: &mut S, _| newline(state, ticket).insert("\n")),
            )
    } else {
        match &look.structured {
            Some(view) => view.render(dark, &format!("{modal}-json"), move |state, intent| {
                send_intent(state, ticket, intent)
            }),
            None => match &look.payload {
                Snapshot::Text(raw) => plain(raw),
                Snapshot::Binary(bytes) => {
                    let save = export_supported.then(|| {
                        modal_button(
                            k,
                            format!("{modal}-binary-save"),
                            t("detail.binarySaveFile"),
                            ButtonVariant::GhostMuted,
                            !export_binary,
                            move |state, tx| request_binary(state, ticket, tx),
                        )
                        .h(24.0)
                        .px(8.0)
                    });
                    let Some(body) = super::quick_look_binary::render(
                        bytes,
                        &format!("{modal}-binary"),
                        dark,
                        save,
                        look.image.as_ref(),
                    ) else {
                        return false;
                    };
                    body.children(export_feedback.map(|message| {
                        text(t(message).to_owned())
                            .role("status")
                            .key(format!("{modal}-binary-save-status"))
                    }))
                }
            },
        }
    };
    // Fit small hex payloads; allow the inner 360pt hex viewport to
    // reach its own cap without the generic outer body cropping it first.
    let max_body = if matches!(&look.payload, Snapshot::Binary(_)) {
        467.0
    } else {
        280.0
    };
    let mut dialog = Dialog::new(modal, &look.column)
        .open(true)
        .open_epoch(ticket.0)
        .fit()
        .width(672.0)
        .body_max_height(max_body)
        .header_pad((21.0, 18.0))
        .body_pad((21.0, 17.0))
        .footer_pad((21.0, 12.0))
        .footer_height(61.0)
        .description(format!(
            "{} · {}",
            t("detail.quickLook"),
            look.declared_type
        ))
        .child(body)
        .footer(modal_button(
            k,
            format!("{modal}-cancel"),
            t("common.cancel"),
            ButtonVariant::Outline,
            false,
            move |state, tx| on_cancel(state, ticket, tx),
        ))
        .on_close_tx_with_focused_enter(move |state: &mut S, tx| request_close(state, ticket, tx));
    if edit.is_some() {
        dialog = dialog.footer(modal_button(
            k,
            format!("{modal}-save"),
            t("detail.save"),
            ButtonVariant::Submit,
            !save_enabled,
            move |state, tx| request_save(state, ticket, tx),
        ));
    }
    dialog.build(k, layer);
    true
}

fn modal_button<S: 'static>(
    k: &Kit,
    key: String,
    label: &str,
    variant: ButtonVariant,
    disabled: bool,
    activate: impl Fn(&mut S, &mut Tx) + Clone + 'static,
) -> El {
    let label_text = label.to_owned();
    let button = Button::new(label)
        .variant(variant)
        .disabled(disabled)
        .control_size(ControlSize::Large)
        .label_with(move |_, ink| {
            text(label_text)
                .font(TextStyle::new(13.0, 600.0).lh(20.0))
                .color(ink)
        })
        .build(k)
        .key(key.clone())
        .h(36.0)
        .px(18.0)
        .radius(9.0);
    if disabled {
        return button;
    }
    focused_enter(button.on_press_tx(activate.clone()), key, activate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_and_detail_cannot_share_portal_identity_even_with_same_ticket() {
        assert_ne!(
            modal_key(Source::Detail),
            modal_key(Source::Grid {
                selected: Some((0, 1)),
                restore_grid: true
            })
        );
    }

    #[test]
    fn one_classification_gates_offers_and_open_without_fallback() {
        let plain = "x".repeat(121);
        assert!(matches!(classify("TEXT", &plain), Some(None)));
        let exact = " \n {\"k\":[true]} ";
        let Some(Some(structured)) = classify("TEXT", exact) else {
            panic!("valid structured TEXT");
        };
        assert!(structured.matches_delivery(OwnedValue::Text(exact)));
        assert!(!structured.matches_delivery(OwnedValue::Text(exact.trim())));
        let malformed = format!("{{{plain}");
        assert!(classify("TEXT", &malformed).is_none());
        assert!(classify("BLOB", exact).is_none());
    }

    #[test]
    fn plain_text_gate_preserves_unicode_and_rejects_boundaries_and_other_semantics() {
        let exactly = "字".repeat(120);
        assert!(!eligible("TEXT", &exactly));
        let text = format!(" \t{exactly}\n");
        assert!(eligible("text", &text));
        assert!(eligible("VARCHAR", &"q".repeat(MAX_BYTES)));
        assert!(!eligible("CLOB", &"q".repeat(MAX_BYTES + 1)));
        for ty in ["BLOB", "JSON", "INTEGER", "VARCHAR(500)", ""] {
            assert!(!eligible(ty, &text), "{ty}");
        }
        assert!(!eligible("TEXT", &format!("  [{text}")));
        assert!(!eligible("TEXT", &format!("  {{{text}")));
        assert!(!eligible("TEXT", ""));
    }
}
