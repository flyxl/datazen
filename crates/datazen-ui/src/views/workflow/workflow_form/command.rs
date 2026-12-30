//! Command selection and schema-driven input controls.
use super::*;
use crate::ui::field::FieldFrame;
use crate::ui::typography::KitText;
use rune_kit::TextArea;
use serde_json::Value;

fn definitions<'a, S: 'static>(
    slots: WorkflowFormSlots<S>,
    s: &'a S,
    connection: &str,
    chosen: Option<&str>,
) -> Vec<&'a WorkflowCommandDefinition> {
    let all = (slots.commands)(s)
        .get(connection)
        .map(Vec::as_slice)
        .unwrap_or_default();
    workflow_definitions(all, chosen)
}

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
    let available = definitions(slots, s, &conn_id, step.command.as_deref());
    let definition = available
        .iter()
        .copied()
        .find(|d| Some(d.id.as_str()) == step.command.as_deref());
    let empty = if (slots.commands_loading)(s).contains(&conn_id) {
        "Loading commands…"
    } else if conn_id.is_empty() {
        "Select a connection first"
    } else {
        "Select command"
    };
    let choices = available.iter().map(|d| (&d.id, command_option_label(d)));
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
                    // Read the live connection at selection time, before borrowing the draft mutably.
                    let draft = (slots.draft)(s);
                    if let Some(step) = draft.steps.get(i) {
                        let connection = effective_connection(draft, step);
                        let chosen = definitions(slots, s, &connection, step.command.as_deref())
                            .into_iter()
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
        // React renders the description line only when the description is
        // present, with the risk suffix inside it.
        if let Some(description) = &definition.description {
            let risk = definition
                .metadata
                .risk
                .as_deref()
                .map(|r| format!(" · {r}"))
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
/// The command-input editor: schema-driven fields (boolean → checkbox,
/// `sql` → the SQL frame, array/object → JSON text area, number → numeric
/// coercion, string → text field) with the raw-JSON fallback when the schema
/// has no properties.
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
    if definition.is_none() {
        // React's no-definition hint line.
        return col().key(key).child(k.muted_text(
            "Select a command to configure its input.".to_owned(),
            label_style(k),
        ));
    }

    let fields = schema_properties(definition);
    let mut editor = crate::ui::layout::full_column(key.clone())
        .shrink()
        .gap(8.0);
    for field in &fields {
        let field_name = field.name.clone();
        let fkey = format!("{key}-{field_name}");
        let label = field
            .schema
            .get("title")
            .and_then(Value::as_str)
            .filter(|title| !title.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| field_name.clone());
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
            // JSON text area: the seed is the current value's serialization;
            // a parse writes back into the draft (invalid text keeps editing,
            // see the module doc).
            let entry_key = format!("step{i}.{field_name}");
            let seed = seed_json_text(step.input.get(&field_name));
            let entry = (slots.input_edits_read)(s)
                .get(&entry_key)
                .cloned()
                .unwrap_or_else(|| TextEdit::new(seed));
            let edit_key = entry_key.clone();
            editor = editor.child(
                col()
                    .gap(4.0)
                    .child(muted_label(k, &format!("{label}{required_mark}")))
                    .child(
                        TextArea::new(&entry)
                            .on_edit(move |s: &mut S| input_edit_at(s, slots, &edit_key))
                            .on_change(move |s: &mut S, _tx| {
                                let text = (slots.input_edits_read)(s)
                                    .get(&entry_key)
                                    .map(|e| e.text.clone())
                                    .unwrap_or_default();
                                // React inserts whatever parses.
                                if let Ok(parsed) = serde_json::from_str::<Value>(&text) {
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

        // number / integer / string / unspecified scalar fields.
        let is_number = matches!(field_type, Some("number") | Some("integer"));
        let entry_key = format!("step{i}.{field_name}");
        let seed = match step.input.get(&field_name) {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Number(n)) => n.to_string(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
        let entry = (slots.input_edits_read)(s)
            .get(&entry_key)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(seed));
        let placeholder = field
            .schema
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let edit_key = entry_key.clone();
        let mut field_editor = TextField::standard(fkey.clone(), &entry)
            .height(INPUT_H)
            .placeholder(placeholder.clone())
            .on_edit(move |s: &mut S| input_edit_at(s, slots, &edit_key));
        field_editor = field_editor.on_change(move |s: &mut S, _tx| {
            let text = (slots.input_edits_read)(s)
                .get(&entry_key)
                .map(|e| e.text.as_str())
                .unwrap_or_default();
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

    if fields.is_empty() {
        // The raw JSON fallback over the whole input object.
        let entry_key = format!("step{i}.raw");
        let seed =
            serde_json::to_string_pretty(&Value::Object(step.input.clone())).unwrap_or_default();
        let entry = (slots.input_edits_read)(s)
            .get(&entry_key)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(seed));
        let edit_key = entry_key.clone();
        editor = editor.child(
            TextArea::new(&entry)
                .label("Command input JSON")
                .on_edit(move |s: &mut S| input_edit_at(s, slots, &edit_key))
                .on_change(move |s: &mut S, _tx| {
                    let text = (slots.input_edits_read)(s)
                        .get(&entry_key)
                        .map(|e| e.text.clone())
                        .unwrap_or_default();
                    // React accepts objects only.
                    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&text) {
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

/// React's numeric coercion `Number(value) || raw` on the command-input
/// number fields: a parseable float becomes its number, anything else keeps
/// the raw string (React's `NaN` poison is not reproduced — see the module
/// doc's JSON notes; the save path re-coerces).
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
