//! Proven native and retained-result field rendering and edit/Quick Look controls.
use super::{
    owned_column_presentation, DetailPanel, BUTTON_PAD, EDITOR_MIN_H, FIELD_GAP, FIELD_ICON,
    FIELD_LABEL_GAP, FIELD_PAD_X, FIELD_PAD_Y, HEADER_GAP, INPUT_PAD_X, INPUT_PAD_Y, PRE_MAX_H,
};
use crate::icons::ICON_MAXIMIZE_2;
use crate::support::data_type_colors::data_type_color;
use crate::ui::{field::FieldFrame, prelude::*};
use rune::{text_input, Key, ScrollSpec, TextEdit};
use std::rc::Rc;

/// Proven transport alternatives, not inferred from painted grid strings.
pub(crate) enum OwnedValue<'a> {
    Text(&'a str),
    /// Viewer presentation only; never a Quick Look/clipboard candidate.
    StagedText(&'a str),
    StagedNull,
    Scalar(&'a str),
    BinarySize(usize),
    Null,
    Unavailable,
}

pub(crate) fn owned_quick_look_key(
    epoch: u64,
    row: u32,
    row_revision: u64,
    visibility: u64,
    raw: u32,
) -> String {
    format!("detail-owned-field-{raw}-quick-look-{epoch}-{row}-{row_revision}-{visibility}")
}

pub(crate) struct OwnedField<'a> {
    pub raw: u32,
    pub name: &'a str,
    pub declared_type: Option<&'a str>,
    pub value: OwnedValue<'a>,
    pub quick_look: bool,
    pub editable_text: bool,
}

/// Shared long-TEXT input shape; the live owner supplies all editing events.
pub(crate) fn owned_inline_text_input(edit: &TextEdit, key: String, label: &str, dark: bool) -> El {
    let k = kit(dark);
    text_input(edit, k.ty.mono)
        .key(key)
        .label(label)
        .fit_width()
        .min_h(EDITOR_MIN_H)
        .px(INPUT_PAD_X)
        .py(INPUT_PAD_Y)
        .field_frame(&k, edit.focused)
}

impl<'a, S: 'static> DetailPanel<'a, S> {
    pub(super) fn owned_field_list(
        &self,
        k: &Kit,
        fields: &[OwnedField<'_>],
        dark: bool,
        mut inline: Option<(u32, El)>,
    ) -> El {
        let needle = self.state.query_text().trim().to_lowercase();
        let mut list =
            crate::ui::layout::vertical_pane("detail-panel-fields").scroll(ScrollSpec::default());
        let mut matched = false;
        for field in fields
            .iter()
            .filter(|field| needle.is_empty() || field.name.to_lowercase().contains(&needle))
        {
            matched = true;
            let id = format!("detail-owned-field-{}", field.raw);
            let labels = row()
                .key(format!("{id}-label"))
                .items_center()
                .justify_between()
                .gap(HEADER_GAP)
                .pb(FIELD_LABEL_GAP)
                .child(
                    k.muted_text(field.name.to_owned(), k.ty.text_xsmall_medium)
                        .key(format!("{id}-name"))
                        .flex_width()
                        .truncate(),
                );
            // Match the reference's trailing type/action cluster; type,
            // Quick Look, and column presentation stay together.
            let mut meta = crate::ui::layout::control_group(format!("{id}-meta"), FIELD_GAP);
            if let Some(ty) = field.declared_type {
                meta = meta.child(
                    styled_text(
                        ty.to_owned(),
                        rune::tok::TextStyle::new(10.0, 400.0).mono().lh(15.0),
                        data_type_color(Some(ty), None, dark),
                    )
                    .key(format!("{id}-type"))
                    .truncate(),
                );
            }
            if let (Some(open), Some(epoch), Some((owner_row, row_revision, visibility))) = (
                self.owned_quick_look.as_ref().filter(|_| field.quick_look),
                self.search_epoch,
                self.owned_row,
            ) {
                let raw = field.raw;
                let key = owned_quick_look_key(epoch, owner_row, row_revision, visibility, raw);
                let key_for_enter = key.clone();
                let press = Rc::clone(open);
                let enter = Rc::clone(open);
                meta = meta.child(
                    crate::ui::button::hinted_action(key, t("detail.quickLook"))
                        .shrink()
                        .items_center()
                        .justify_center()
                        .size(FIELD_ICON + 2.0 * BUTTON_PAD, FIELD_ICON + 2.0 * BUTTON_PAD)
                        .radius(crate::ui::BUTTON_RADIUS)
                        .focus_ring(2.0, 2.0, k.c.border_focus)
                        .hover(k.c.surface_raised)
                        .child(
                            icon(&ICON_MAXIMIZE_2, FIELD_ICON)
                                .color(k.c.text_muted)
                                .a11y_hidden(),
                        )
                        .on_press(move |state: &mut S, tx: &mut rune::Tx| press(state, raw, tx))
                        .on_key(move |state: &mut S, ev, tx| {
                            if ev.key != Key::Enter
                                || ev.mods != rune::Mods::default()
                                || !tx.by_keys()
                                || tx.focused() != Some(key_for_enter.as_str())
                            {
                                return false;
                            }
                            if !tx.key_repeat() {
                                enter(state, raw, tx);
                            }
                            true
                        }),
                );
            }
            meta.push_some(self.on_open_column_presentation.as_ref(), |on_open| {
                owned_column_presentation::build::<S>(k, field.name, field.raw, on_open)
            });
            let label = |raw: &str| {
                self.owned_label
                    .and_then(|present| present(field.raw, raw))
                    .unwrap_or_else(|| raw.to_owned())
            };
            let (body, ink, font, kind) = match &field.value {
                OwnedValue::Text(raw) => (label(raw), k.c.text_base, k.ty.mono, "text"),
                OwnedValue::StagedText(raw) => {
                    (label(raw), k.c.text_base, k.ty.mono, "staged-text")
                }
                OwnedValue::Scalar(raw) => (label(raw), k.c.text_base, k.ty.mono, "scalar"),
                OwnedValue::BinarySize(bytes) => (
                    t("detail.binaryByteCount").replace("{count}", &bytes.to_string()),
                    k.c.text_muted,
                    k.ty.mono,
                    "binary-size",
                ),
                OwnedValue::StagedNull => (
                    "NULL".to_owned(),
                    k.c.text_muted,
                    k.ty.mono.italic(),
                    "staged-null",
                ),
                OwnedValue::Null => (
                    "NULL".to_owned(),
                    k.c.text_muted,
                    k.ty.mono.italic(),
                    "null",
                ),
                OwnedValue::Unavailable => (
                    t("detail.nativeValueUnavailable").to_owned(),
                    k.c.text_muted,
                    k.ty.mono.italic(),
                    "unavailable",
                ),
            };
            let display = styled_text(body, font, ink)
                .key(format!("{id}-{kind}"))
                .max_h(PRE_MAX_H)
                .wrap()
                .wrap_anywhere();
            let value = match inline.take() {
                Some((raw, editor)) if raw == field.raw => editor,
                other => {
                    inline = other;
                    if let Some(open) = self.owned_edit.as_ref().filter(|_| field.editable_text) {
                        let raw = field.raw;
                        let key = format!("{id}-edit");
                        let focused_key = key.clone();
                        let press = Rc::clone(open);
                        let keyboard = Rc::clone(open);
                        crate::ui::button::action(
                            key,
                            format!("{} {}", t("common.edit"), field.name),
                        )
                        // A delivered empty string still needs a real hit target.
                        .min_h(16.0)
                        .focus_ring(2.0, 1.0, k.c.border_focus)
                        .child(display.flex_width())
                        .on_press(move |state: &mut S, tx: &mut Tx| press(state, raw, tx))
                        .on_key(move |state: &mut S, ev, tx| {
                            if ev.mods != rune::Mods::default()
                                || !tx.by_keys()
                                || tx.focused() != Some(focused_key.as_str())
                                || !(ev.key == Key::Enter
                                    || matches!(&ev.key, Key::Text(text) if text == " "))
                            {
                                return false;
                            }
                            if !tx.key_repeat() {
                                keyboard(state, raw, tx);
                            }
                            true
                        })
                    } else {
                        display
                    }
                }
            };
            let mut field_row = col()
                .key(id.clone())
                .border_sides([0.0, 0.0, 1.0, 0.0], k.alpha(k.c.border_base, 0.5))
                .px(FIELD_PAD_X)
                .py(FIELD_PAD_Y)
                .child(labels.child(meta))
                .child(value);
            if let Some(open) = self.owned_quick_look.as_ref().filter(|_| field.quick_look) {
                let open = Rc::clone(open);
                let raw = field.raw;
                field_row = field_row
                    .pointer_buttons([rune::PointerButton::Middle])
                    .on_drag(move |state: &mut S, drag, tx| {
                        if tx.button() == rune::PointerButton::Middle
                            && drag.phase == rune::Phase::Down
                            && !drag.cancelled()
                        {
                            open(state, raw, tx);
                        }
                    });
            }
            list = list.child(field_row);
        }
        list.push_if(!matched, || {
            typography::caption(k, t("detail.noColumnsFound")).key("detail-panel-no-columns-text")
        });
        list
    }
}
