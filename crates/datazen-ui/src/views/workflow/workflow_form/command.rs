use super::{draft::schema_properties, *};
use crate::ui::field::FieldFrame;
use crate::ui::typography::KitText;
use rune_kit::TextArea;
use serde_json::Value;

pub(super) fn command_fields<S: 'static>(
    card: El,
    slots: WorkflowFormSlots<S>,
    s: &S,
    k: &Kit,
    dark: bool,
    i: usize,
    layer: &mut Vec<El>,
) -> El {
    let draft = (slots.draft)(s);
    let Some(step) = draft.steps.get(i) else {
        return card;
    };
    let key = format!("workflow-form-step-{i}-command");
    let conn_id = effective_connection(draft, step);
    let available = workflow_definitions((slots.commands)(s, conn_id), step.command.as_deref());
    let definition = available
        .clone()
        .find(|d| Some(d.id.as_str()) == step.command.as_deref());
    let empty = if conn_id.is_empty() {
        "Select a connection first"
    } else {
        "Select command"
    };
    let choices = available.map(|d| (&d.id, command_option_label(d)));
    let mut select_col = col().gap(4.0).child(muted_label(k, "Command"));
    select_col = select_col.child(
        Select::with_choices(&key, empty, choices, step.command.as_deref())
            .label("Command")
            .exclusive(
                s,
                WorkflowFormSelect::StepCommand(i),
                slots.open,
                slots.set_open,
                move |s, value| {
                    let draft = (slots.draft)(s);
                    if let Some(step) = draft.steps.get(i) {
                        let connection = effective_connection(draft, step);
                        let chosen = workflow_definitions(
                            (slots.commands)(s, connection),
                            step.command.as_deref(),
                        )
                        .find(|d| d.id == value);
                        let input = default_input(chosen);
                        if let Some(step) = (slots.draft_mut)(s).steps.get_mut(i) {
                            step.command = (!value.is_empty()).then(|| value.to_owned());
                            step.input = input;
                        }
                    }
                    clear_step_input_edits(s, slots, i);
                },
            )
            .build(k, layer)
            .h(INPUT_H),
    );
    if let Some(definition) = &definition {
        if let Some(description) = &definition.description {
            let risk = definition
                .metadata
                .risk
                .map(|r| format!(" · {}", r.as_str()))
                .unwrap_or_default();
            select_col = select_col.child(
                k.muted_text(format!("{description}{risk}"), hint_style(k))
                    .key(format!("{key}-description")),
            );
        }
    }

    card.child(select_col)
        .child(command_input_editor(slots, s, k, dark, i, step, definition))
}
fn command_input_editor<S: 'static>(
    slots: WorkflowFormSlots<S>,
    s: &S,
    k: &Kit,
    dark: bool,
    i: usize,

    step: &WorkflowStepDraft,
    definition: Option<&WorkflowCommandDefinition>,
) -> El {
    let key = format!("workflow-form-step-{i}-input");
    let Some(definition) = definition else {
        return col().key(key).child(k.muted_text(
            "Select a command to configure its input.".to_owned(),
            label_style(k),
        ));
    };

    let mut fields = schema_properties(definition).peekable();
    let raw_input = fields.peek().is_none();
    let mut editor = crate::ui::layout::full_column(key.clone())
        .shrink()
        .gap(8.0);
    for field in fields {
        let field_name = field.name.to_owned();
        let fkey = format!("{key}-{field_name}");
        let label = field
            .schema
            .get("title")
            .and_then(Value::as_str)
            .filter(|title| !title.is_empty())
            .unwrap_or(field.name);
        let required_mark = if field.required { " *" } else { "" };
        let field_type = field.schema.get("type").and_then(Value::as_str);

        if field_type == Some("boolean") {
            editor = editor.child(
                Checkbox::new(
                    fkey,
                    step.input
                        .get(&field_name)
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                )
                .label(format!("{label}{required_mark}"))
                .on_toggle(move |s: &mut S| {
                    let draft = (slots.draft_mut)(s);
                    if let Some(step) = draft.steps.get_mut(i) {
                        let next = !step
                            .input
                            .get(&field_name)
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        step.input.insert(field_name.clone(), Value::Bool(next));
                    }
                })
                .build(k),
            );
            continue;
        }

        if field_name == "sql" && (field_type == Some("string") || field_type.is_none()) {
            editor = editor.child(crate::views::command_sql_input::build(
                slots,
                s,
                k,
                i,
                field_name.clone(),
                format!("{label}{required_mark}"),
                format!("{fkey}-editor"),
            ));
            continue;
        }

        if matches!(field_type, Some("array") | Some("object")) {
            let entry_key = format!("step{i}.{field_name}");
            let entry = input_edit_view(s, slots, &entry_key, || {
                seed_json_text(step.input.get(&field_name))
            });
            let edit_key = entry_key.clone();
            editor = editor.child(
                col()
                    .gap(4.0)
                    .child(muted_label(k, &format!("{label}{required_mark}")))
                    .child(
                        TextArea::new(&entry)
                            .on_edit(move |s: &mut S| input_edit_at(s, slots, &edit_key))
                            .on_change(move |s: &mut S, _tx| {
                                let text = input_edit_text(s, slots, &entry_key);
                                if let Ok(parsed) = serde_json::from_str::<Value>(text) {
                                    let draft = (slots.draft_mut)(s);
                                    if let Some(step) = draft.steps.get_mut(i) {
                                        step.input.insert(field_name.clone(), parsed);
                                    }
                                }
                            })
                            .plain()
                            .build(k)
                            .field_frame(k, entry.focused)
                            .key(fkey),
                    ),
            );
            continue;
        }

        let is_number = matches!(field_type, Some("number") | Some("integer"));
        let entry_key = format!("step{i}.{field_name}");
        let entry = input_edit_view(s, slots, &entry_key, || match step.input.get(&field_name) {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Number(number)) => number.to_string(),
            Some(other) => other.to_string(),
            None => String::new(),
        });
        let placeholder = field
            .schema
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let edit_key = entry_key.clone();
        let mut field_editor = TextField::standard(fkey.clone(), &entry)
            .height(INPUT_H)
            .placeholder(placeholder)
            .on_edit(move |s: &mut S| input_edit_at(s, slots, &edit_key));
        field_editor = field_editor.on_change(move |s: &mut S, _tx| {
            let text = input_edit_text(s, slots, &entry_key);
            let value = if is_number {
                coerce_number(text)
            } else {
                Value::String(text.to_owned())
            };
            if let Some(step) = (slots.draft_mut)(s).steps.get_mut(i) {
                step.input.insert(field_name.clone(), value);
            }
        });
        editor = editor.child(
            col()
                .gap(4.0)
                .child(muted_label(k, &format!("{label}{required_mark}")))
                .child(field_editor.build(dark)),
        );
    }

    if raw_input {
        let entry_key = format!("step{i}.raw");
        let entry = input_edit_view(s, slots, &entry_key, || {
            serde_json::to_string_pretty(&step.input).unwrap_or_default()
        });
        let edit_key = entry_key.clone();
        editor = editor.child(
            TextArea::new(&entry)
                .label("Command input JSON")
                .on_edit(move |s: &mut S| input_edit_at(s, slots, &edit_key))
                .on_change(move |s: &mut S, _tx| {
                    let text = input_edit_text(s, slots, &entry_key);
                    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(text) {
                        let draft = (slots.draft_mut)(s);
                        if let Some(step) = draft.steps.get_mut(i) {
                            step.input = map;
                        }
                    }
                })
                .plain()
                .build(k)
                .field_frame(k, entry.focused)
                .key(format!("{key}-raw")),
        );
    }
    editor
}

fn coerce_number(text: &str) -> Value {
    if text.is_empty() {
        return Value::String(text.to_owned());
    }
    match text.parse::<f64>() {
        Ok(n) => match serde_json::Number::from_f64(n) {
            Some(number) => Value::Number(number),
            None => Value::String(text.to_owned()),
        },
        Err(_) => Value::String(text.to_owned()),
    }
}

#[cfg(test)]
mod tests;
