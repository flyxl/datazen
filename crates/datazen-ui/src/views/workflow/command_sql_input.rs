//! Native text editing for the command catalog's `sql` schema field.

use super::workflow_form::{input_edit_at, WorkflowFormSlots};
use crate::ui::field::FieldFrame;
use rune::{col, text, El, TextEdit};
use rune_kit::{Kit, TextArea};
use serde_json::Value;

pub(crate) fn build<S: 'static>(
    slots: WorkflowFormSlots<S>,
    state: &S,
    kit: &Kit,
    step_index: usize,
    field_name: String,
    field_label: String,
    editor_key: String,
) -> El {
    let draft = (slots.draft)(state);
    let Some(step) = draft.steps.get(step_index) else {
        return col();
    };
    let edit_key = format!("step{step_index}.{field_name}");
    let seed = step
        .input
        .get(&field_name)
        .and_then(Value::as_str)
        .unwrap_or_default();
    let entry = (slots.input_edits_read)(state)
        .get(&edit_key)
        .cloned()
        .unwrap_or_else(|| TextEdit::new(seed.to_owned()));
    let change_key = edit_key.clone();
    let input_key = field_name.clone();

    col().gap(4.0).child(text(field_label)).child(
        TextArea::new(&entry)
            .rows(6)
            .placeholder("SELECT ...")
            .on_edit(move |state: &mut S| input_edit_at(state, slots, &edit_key))
            .on_change(move |state: &mut S, _| {
                let value = (slots.input_edits_read)(state)
                    .get(&change_key)
                    .map(|edit| edit.text.clone())
                    .unwrap_or_default();
                if let Some(step) = (slots.draft_mut)(state).steps.get_mut(step_index) {
                    step.input.insert(input_key.clone(), Value::String(value));
                }
            })
            .plain()
            .build(kit)
            .field_frame(kit, entry.focused)
            .key(editor_key),
    )
}
