//! Native text editing for the command catalog's `sql` schema field.

use super::workflow_form::{input_edit_at, input_edit_text, input_edit_view, WorkflowFormSlots};
use crate::ui::field::FieldFrame;
use rune::{col, text, El};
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
    let entry = input_edit_view(state, slots, &edit_key, || {
        step.input
            .get(&field_name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    });
    let change_key = edit_key.clone();

    col().gap(4.0).child(text(field_label)).child(
        TextArea::new(&entry)
            .rows(6)
            .placeholder("SELECT ...")
            .on_edit(move |state: &mut S| input_edit_at(state, slots, &edit_key))
            .on_change(move |state: &mut S, _| {
                let value = input_edit_text(state, slots, &change_key).to_owned();
                if let Some(step) = (slots.draft_mut)(state).steps.get_mut(step_index) {
                    step.input.insert(field_name.clone(), Value::String(value));
                }
            })
            .plain()
            .build(kit)
            .field_frame(kit, entry.focused)
            .key(editor_key),
    )
}
