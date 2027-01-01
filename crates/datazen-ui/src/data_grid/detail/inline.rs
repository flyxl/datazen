//! The actual Table Detail TEXT editor owns a loaded representative and
//! exact selection epoch. Local staging uses the table's existing pending
//! changes, including validated bulk copies. No host write from the drawer.
use super::{current_field, FieldOwner, HeaderLease};
use crate::{
    components::data_table::detail_panel::owned_inline_text_input,
    data_grid::model::bounded_detail_text, i18n::t, ui::kit::kit, AppState,
};
use rune::{col, text, El, Key, Mods, TextEdit, Tx};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Token {
    field: FieldOwner,
    serial: u64,
}

impl Token {
    fn key(self) -> String {
        format!("detail-panel-inline-{}-{}", self.field.raw, self.serial)
    }
}

struct Editor {
    token: Token,
    lease: HeaderLease,
    name: String,
    original: Option<String>,
    input: TextEdit,
    focused_once: bool,
}

#[derive(Default)]
pub(super) struct Slot {
    serial: u64,
    active: Option<Editor>,
}

impl Slot {
    pub(super) fn cancel(&mut self) {
        self.active = None;
    }
}

/// Pointer-down on a selection control must not commit to an old bulk
/// membership before that control's pointer-up selection callback.
pub(super) fn owns_bulk_input(state: &AppState) -> bool {
    // This is a focus guard, never an authorization check. A stale ticket
    // may conservatively retain focus until poll retires it. Avoid repeating
    // ownership/desktop checks for every painted grid cell.
    state.table_detail.inline.active.is_some() && state.grid.selected_row_count() > 1
}

pub(super) fn allowed(state: &AppState) -> bool {
    !state.table_detail.look.has_open() && state.desktop.read_native_safe_mode() == Ok(false)
}

fn active(state: &AppState, token: Token) -> Option<&Editor> {
    let editor = state.table_detail.inline.active.as_ref()?;
    let field = token.field;
    if editor.token != token
        || !allowed(state)
        || current_field(state, field) != Some(editor.lease)
        || state.grid.column_name(field.raw) != Some(editor.name.as_str())
        || state
            .grid
            .owned_inline_text_source(field.row, field.row_revision, field.raw)
            != Some(editor.original.as_deref())
    {
        return None;
    }
    Some(editor)
}

pub(super) fn begin(state: &mut AppState, lease: HeaderLease, field: FieldOwner, tx: &mut Tx) {
    if !allowed(state)
        || state.table_detail.inline.active.is_some()
        || current_field(state, field) != Some(lease)
        || !state
            .grid
            .detail_inline_keys_valid(field.row, field.row_revision)
    {
        return;
    }
    let Some(original) = state
        .grid
        .owned_inline_text_source(field.row, field.row_revision, field.raw)
        .map(|value| value.map(str::to_owned))
    else {
        return;
    };
    let Some(name) = state.grid.column_name(field.raw).map(str::to_owned) else {
        return;
    };
    let slot = &mut state.table_detail.inline;
    let Some(serial) = slot.serial.checked_add(1) else {
        return;
    };
    slot.serial = serial;
    let token = Token { field, serial };
    let mut input = TextEdit::new(original.clone().unwrap_or_default());
    input.set_selection(input.text.len(), input.text.len());
    slot.active = Some(Editor {
        token,
        lease,
        name,
        original,
        input,
        focused_once: false,
    });
    tx.instant();
    tx.focus(&token.key(), tx.by_keys());
}

fn input(state: &mut AppState, token: Token) -> Option<&mut TextEdit> {
    active(state, token)?;
    Some(&mut state.table_detail.inline.active.as_mut()?.input)
}

fn finish(state: &mut AppState, token: Token) {
    let Some(editor) = active(state, token) else {
        return;
    };
    if !editor.focused_once || !bounded_detail_text(&editor.input.text) {
        // An invalid or unfocused input has no commit event. Keep an invalid
        // draft visible so the user can correct it rather than lose text.
        return;
    }
    let Some(mut editor) = state.table_detail.inline.active.take() else {
        return;
    };
    let field = token.field;
    state.grid.stage_owned_inline_text(
        field.row,
        field.row_revision,
        field.raw,
        &editor.name,
        editor.original.as_deref(),
        std::mem::take(&mut editor.input.text),
    );
}

fn cancel(state: &mut AppState, token: Token, tx: &mut Tx) -> bool {
    if active(state, token).is_none() {
        return false;
    }
    // Retire only this input before any focus-change callback can stage it;
    // previously staged cells on this table are not part of this draft.
    state.table_detail.inline.cancel();
    tx.focus(
        &format!("detail-owned-field-{}-edit", token.field.raw),
        tx.by_keys(),
    );
    true
}

pub(super) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let invalid = state
        .table_detail
        .inline
        .active
        .as_ref()
        .is_some_and(|editor| active(state, editor.token).is_none());
    if invalid {
        state.table_detail.inline.cancel();
    }
    if tx.focused().is_some_and(|key| {
        key.starts_with("detail-panel-inline-")
            && !state
                .table_detail
                .inline
                .active
                .as_ref()
                .is_some_and(|editor| editor.token.key() == key)
    }) {
        tx.blur();
    }
    invalid
}

pub(super) fn mount(state: &AppState, dark: bool) -> Option<(u32, El)> {
    let token = state.table_detail.inline.active.as_ref()?.token;
    let editor = active(state, token)?;
    let input_element = owned_inline_text_input(&editor.input, token.key(), &editor.name, dark)
        .on_edit_opt(rune::edit_access_opt(move |state: &mut AppState| {
            input(state, token)
        }))
        .on_submit(move |state: &mut AppState, _| {
            if let Some(input) = input(state, token) {
                input.insert("\n");
            }
        })
        // Rune does not dispatch ordinary element on_key to focused inputs.
        // Its input-key handler runs before the default Escape blur.
        .on_input_key(move |state: &mut AppState, ev, tx| {
            ev.key == Key::Escape && ev.mods == Mods::default() && cancel(state, token, tx)
        })
        .on_focus_change(move |state: &mut AppState, focused, _| {
            if focused {
                if active(state, token).is_some() {
                    if let Some(editor) = state.table_detail.inline.active.as_mut() {
                        editor.focused_once = true;
                    }
                }
            } else {
                finish(state, token);
            }
        });
    let content = if bounded_detail_text(&editor.input.text) {
        input_element
    } else {
        let k = kit(dark);
        col().child(input_element).child(
            text(t("detail.inlineTextInvalid"))
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .wrap(),
        )
    };
    Some((token.field.raw, content))
}

#[cfg(test)]
mod tests;
