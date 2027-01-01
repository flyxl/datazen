//! The visual editor's variable rows and step cards.
use super::command::command_fields;
use super::*;
use crate::ui::field::FieldFrame;
use rune_kit::TextArea;
impl<'a, S: 'static> WorkflowForm<'a, S> {
    // ── variables ────────────────────────────────────────────────────────

    pub(super) fn variables_section(&self, s: &S, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
        let draft = (self.slots.draft)(s);
        let slots = self.slots;
        let protected = !self.saved_steps.is_empty();
        let staged_removal = self
            .original_variable_count
            .is_some_and(|count| draft.variables.len() < count);
        let staged_append = self
            .original_variable_count
            .is_some_and(|count| draft.variables.len() > count);
        // Header: `flex items-center justify-between mb-2` with the accent
        // `+ 添加变量` text button.
        let mut header = layout::full_row("workflow-form-variables-head")
            .shrink()
            .center_y()
            .justify_between()
            .child(
                k.muted_text(
                    t("workflows.form.variables").to_owned(),
                    k.ty.text_xsmall_medium,
                )
                .key("workflow-form-variables-label"),
            );
        if protected {
            header = header.child(
                k.muted_text(
                    if staged_append {
                        "One variable will be added on Save; use Cancel to discard"
                    } else if staged_removal {
                        "One variable will be removed on Save; use Cancel to discard"
                    } else if !self.removable_saved_variables.is_empty() {
                        "Change the type or remove one unused variable without a default, then Save"
                    } else if !self.renamable_saved_variables.is_empty() {
                        "Rename one unused variable per save; types are read-only"
                    } else if self.editable_saved_variable_metadata {
                        "Saved variable names and types are read-only"
                    } else {
                        "Saved variables are read-only"
                    }
                    .to_owned(),
                    hint_style(k),
                )
                .key("workflow-form-variables-read-only"),
            );
        }
        if !protected
            || (self.allow_saved_variable_append
                && self.original_variable_count == Some(draft.variables.len()))
        {
            let max_count = protected.then_some(draft.variables.len());
            header = header.child(accent_text_button(
                k,
                "workflow-form-add-variable",
                &format!("+ {}", t("workflows.form.addVariable")),
                move |s: &mut S| {
                    let variables = &mut (slots.draft_mut)(s).variables;
                    if max_count.is_none_or(|count| count == variables.len()) {
                        variables.push(WorkflowVariableDraft::empty());
                    }
                },
            ));
        }
        let mut section = col().gap(8.0).child(header);
        for (i, var) in draft.variables.iter().enumerate() {
            let new_row = staged_append && self.original_variable_count == Some(i);
            let locked = protected && !new_row;
            section = section.child(variable_row(
                self.slots,
                s,
                k,
                dark,
                i,
                var,
                locked,
                locked
                    && (staged_append
                        || staged_removal
                        || !self.renamable_saved_variables.contains(&i)),
                locked
                    && (staged_append
                        || staged_removal
                        || !self.removable_saved_variables.contains(&i)),
                locked
                    && (staged_append || staged_removal || !self.editable_saved_variable_metadata),
                (!locked
                    || (!staged_append
                        && !staged_removal
                        && self.removable_saved_variables.contains(&i)))
                .then_some(draft.variables.len()),
                self.native_create || new_row,
                layer,
            ));
        }
        section
    }

    // ── steps ─────────────────────────────────────────────────────────────

    pub(super) fn steps_section(&self, s: &S, k: &Kit, dark: bool, layer: &mut Vec<El>) -> El {
        let draft = (self.slots.draft)(s);
        let slots = self.slots;
        let protected = self.native_create || !self.saved_steps.is_empty();
        let original_ids: Vec<String> = self
            .saved_steps
            .iter()
            .map(|saved| saved.id.clone())
            .collect();
        let header = layout::full_row("workflow-form-steps-head")
            .shrink()
            .center_y()
            .justify_between()
            .child(
                k.muted_text(t("workflows.steps").to_owned(), k.ty.text_xsmall_medium)
                    .key("workflow-form-steps-label"),
            )
            .child(accent_text_button(
                k,
                "workflow-form-add-step",
                &format!("+ {}", t("workflows.addStep")),
                move |s: &mut S| {
                    let draft = (slots.draft_mut)(s);
                    if protected {
                        draft
                            .steps
                            .push(new_protected_query_step(&draft.steps, &original_ids));
                    } else {
                        // React's unrestricted editor adds a Command step.
                        let id = format!("step{}", draft.steps.len() + 1);
                        draft.steps.push(WorkflowStepDraft::command(&id));
                    }
                },
            ));
        let section = col().gap(8.0).child(header);
        // The cards carry React's `mb-3` spacing between them.
        let mut cards = layout::full_column("workflow-form-steps")
            .shrink()
            .gap(12.0);
        for (i, _step) in draft.steps.iter().enumerate() {
            cards = cards.child(step_card(self, s, k, dark, i, layer));
        }
        section.child(cards)
    }
}

/// One variable row: `mb-2 flex items-center gap-2` with name (25%), type
/// select (20%), description (35%), required checkbox and the trash button.
fn variable_row<S: 'static>(
    slots: WorkflowFormSlots<S>,
    s: &S,
    k: &Kit,
    dark: bool,
    i: usize,
    var: &WorkflowVariableDraft,
    protected: bool,
    name_locked: bool,
    type_locked: bool,
    metadata_locked: bool,
    removable_at_count: Option<usize>,
    native_create: bool,
    layer: &mut Vec<El>,
) -> El {
    let key = format!("workflow-form-variable-{i}");
    let mut var_row = layout::full_row(key.clone()).shrink().gap(8.0).center_y();

    // name input, w-[25%] → a 5/16 grow share of the row.
    var_row = var_row.child(
        TextField::standard(format!("{key}-name"), &var.name)
            .disabled(name_locked)
            .height(INPUT_H)
            .placeholder(t("workflows.form.varName"))
            .on_edit(
                move |s: &mut S| match (slots.draft_mut)(s).variables.get_mut(i) {
                    Some(var) => &mut var.name,
                    None => panic!("variable row {i} edits a draft that rebuilt"),
                },
            )
            .build(dark)
            .grow(5.0),
    );

    // type select, w-[20%]; show even an unrecognized saved kind unchanged.
    let label_for = |kind: &str| {
        if kind == "connection" {
            t("workflows.form.varTypeConnection").to_owned()
        } else {
            kind.to_owned()
        }
    };
    let editable_types: &'static [&'static str] = if native_create || protected {
        &["string", "number"]
    } else {
        &["string", "number", "connection"]
    };
    let current = (protected || editable_types.contains(&var.var_type.as_str()))
        .then(|| label_for(&var.var_type));
    let type_values = if type_locked {
        vec![var.var_type.as_str()]
    } else {
        editable_types.to_vec()
    };
    let type_labels: Vec<String> = type_values.iter().map(|kind| label_for(kind)).collect();
    var_row = var_row.child(
        Select::new(format!("{key}-type"), &type_labels)
            .disabled(type_locked)
            .values(&type_values)
            .current(current.as_deref())
            .label(t("workflows.form.varType"))
            .exclusive(
                s,
                WorkflowFormSelect::VariableType(i),
                slots.open,
                slots.set_open,
                move |s, value| {
                    if !type_locked && editable_types.contains(&value) {
                        let draft = (slots.draft_mut)(s);
                        if let Some(var) = draft.variables.get_mut(i) {
                            var.var_type = value.to_owned();
                        }
                    }
                },
            )
            .build(k, layer)
            .grow(4.0),
    );

    // description input, w-[35%].
    var_row = var_row.child(
        TextField::standard(format!("{key}-description"), &var.description)
            .disabled(metadata_locked)
            .height(INPUT_H)
            .placeholder(t("workflows.form.varDesc"))
            .on_edit(
                move |s: &mut S| match (slots.draft_mut)(s).variables.get_mut(i) {
                    Some(var) => &mut var.description,
                    None => panic!("variable row {i} edits a draft that rebuilt"),
                },
            )
            .build(dark)
            .grow(7.0),
    );

    // required checkbox, whitespace-nowrap.
    var_row = var_row.child(
        Checkbox::new(format!("{key}-required"), var.required)
            .disabled(metadata_locked)
            .label(t("workflows.form.varRequired").to_owned())
            .on_toggle(move |s: &mut S| {
                if metadata_locked {
                    return;
                }
                let draft = (slots.draft_mut)(s);
                if let Some(var) = draft.variables.get_mut(i) {
                    var.required = !var.required;
                }
            })
            .build(k),
    );

    if let Some(expected_count) = removable_at_count {
        let expected_name = var.name.text.clone();
        var_row = var_row.child(trash_button(
            k,
            format!("{key}-remove"),
            t("common.delete"),
            move |s: &mut S| {
                let variables = &mut (slots.draft_mut)(s).variables;
                if variables.len() == expected_count
                    && variables
                        .get(i)
                        .is_some_and(|row| row.name.text == expected_name)
                {
                    variables.remove(i);
                    if native_create
                        && matches!((slots.open)(s), Some(WorkflowFormSelect::VariableType(_)))
                    {
                        (slots.set_open)(s, None);
                    }
                }
            },
        ));
    }
    var_row
}

/// One step card: `mb-3 rounded-lg border p-3 space-y-2`.
fn step_card<S: 'static>(
    form: &WorkflowForm<'_, S>,
    s: &S,
    k: &Kit,
    dark: bool,
    i: usize,
    layer: &mut Vec<El>,
) -> El {
    let slots = form.slots;
    let connections = form.connections;
    let draft = (slots.draft)(s);
    let Some(step) = draft.steps.get(i) else {
        return col().key(format!("workflow-form-step-{i}"));
    };
    let key = format!("workflow-form-step-{i}");
    let mut card = layout::full_column(key.clone())
        .shrink()
        .gap(COMPACT_GAP)
        .outlined(k, k.radius.lg)
        .padding(PAD_3);

    // ── header row: `flex items-center gap-2` ──
    let mut head = layout::full_row(format!("{key}-head"))
        .shrink()
        .gap(8.0)
        .center_y();

    // step id input, `h-7 w-28`.
    head = head.child(
        TextField::standard(format!("{key}-id"), &step.id)
            .disabled(
                form.saved_steps
                    .iter()
                    .any(|saved| saved.id == step.id.text),
            )
            .height(28.0)
            .width(112.0)
            .placeholder("step_id")
            .on_edit(
                move |s: &mut S| match (slots.draft_mut)(s).steps.get_mut(i) {
                    Some(step) => &mut step.id,
                    None => panic!("step row {i} edits a draft that rebuilt"),
                },
            )
            .build(dark),
    );

    let kinds = [
        WorkflowStepKind::Query,
        WorkflowStepKind::Command,
        WorkflowStepKind::Ai,
    ];
    head = head.child(
        Select::from_pairs(
            format!("{key}-type"),
            kinds.map(|kind| (kind.as_str(), kind.label())),
        )
        .current(Some(step.kind.label()))
        .label("Type")
        .exclusive(
            s,
            WorkflowFormSelect::StepType(i),
            slots.open,
            slots.set_open,
            move |s, value| {
                let draft = (slots.draft_mut)(s);
                if let Some(step) = draft.steps.get_mut(i) {
                    let next = match value {
                        "command" => WorkflowStepKind::Command,
                        "ai" => WorkflowStepKind::Ai,
                        _ => WorkflowStepKind::Query,
                    };
                    // React's patch: switching to command keeps the (already
                    // cleared) command and defaults the input to `{}`;
                    // switching away clears both.
                    if next != step.kind {
                        step.edit_lease = WorkflowEditLease::default();
                    }
                    step.kind = next;
                    if next != WorkflowStepKind::Command {
                        step.command = None;
                        step.input.clear();
                    }
                }
                clear_step_input_edits(s, slots, i);
            },
        )
        .build(k, layer)
        .w(128.0),
    );

    // connection + database selects (query/command steps with connections).
    if matches!(
        step.kind,
        WorkflowStepKind::Query | WorkflowStepKind::Command
    ) && (!connections.is_empty() || form.native_create)
    {
        let conn_id = effective_connection(draft, step);
        let needs_database =
            connection_allows_multi_db(connections.iter().find(|c| c.id == conn_id));
        let empty = if draft.connection.is_some() {
            "Inherited"
        } else {
            "Select connection"
        };
        head = head.child(
            form.connection_select(
                format!("{key}-connection"),
                empty,
                step.connection.as_deref(),
            )
            .label("Connection")
            .exclusive(
                s,
                WorkflowFormSelect::StepConnection(i),
                slots.open,
                slots.set_open,
                move |s, value| {
                    // React: choosing a connection clears the chosen command
                    // (the command list is per connection) and resets the
                    // input editor's text state.
                    let draft = (slots.draft_mut)(s);
                    if let Some(step) = draft.steps.get_mut(i) {
                        step.connection = (!value.is_empty()).then(|| value.to_owned());
                        if !value.is_empty() {
                            step.command = None;
                            step.input.clear();
                        }
                    }
                    clear_step_input_edits(s, slots, i);
                },
            )
            .build(k, layer)
            .grow(1.0),
        );

        // database select, `flex-1` (multi-db connections only).
        if needs_database && !form.native_create {
            let databases = slots.database_names(s, &conn_id);
            if !databases.is_empty() {
                let empty = if draft.database.is_some() {
                    t("workflows.form.databaseInherit")
                } else {
                    t("workflows.form.databaseRequired")
                };
                head = head.child(
                    Select::with_choices(
                        format!("{key}-database"),
                        empty,
                        databases.iter().map(|db| (db, db)),
                        step.database.as_deref(),
                    )
                    .label(t("workflows.form.database"))
                    .exclusive(
                        s,
                        WorkflowFormSelect::StepDatabase(i),
                        slots.open,
                        slots.set_open,
                        move |s, value| {
                            let draft = (slots.draft_mut)(s);
                            if let Some(step) = draft.steps.get_mut(i) {
                                step.database = (!value.is_empty()).then(|| value.to_owned());
                            }
                        },
                    )
                    .build(k, layer)
                    .grow(1.0),
                );
            } else if (slots.databases_loading)(s).contains(&conn_id) {
                head = head.child(
                    k.muted_text(
                        t("workflows.form.databaseLoading").to_owned(),
                        hint_style(k),
                    )
                    .key(format!("{key}-database-loading"))
                    .grow(1.0),
                );
            }
        }
    }

    // remove button (only with more than one step).
    if draft.steps.len() > 1 {
        head = head.child(trash_button(
            k,
            format!("{key}-remove"),
            t("workflows.form.removeStep"),
            move |s: &mut S| {
                let draft = (slots.draft_mut)(s);
                if i < draft.steps.len() {
                    draft.steps.remove(i);
                }
            },
        ));
    }
    card = card.child(head);
    if form.native_create {
        card = card.child(
            col()
                .gap(4.0)
                .child(muted_label(k, t("workflows.form.database")))
                .child(
                    TextField::standard(format!("{key}-create-db"), &step.create_database_text)
                        .height(INPUT_H)
                        .placeholder(t("workflows.form.databaseInherit"))
                        .on_edit(move |s: &mut S| {
                            &mut (slots.draft_mut)(s).steps[i].create_database_text
                        })
                        .on_change(move |s: &mut S, _| {
                            if let Some(step) = (slots.draft_mut)(s).steps.get_mut(i) {
                                step.database = (!step.create_database_text.text.is_empty())
                                    .then(|| step.create_database_text.text.clone());
                            }
                        })
                        .build(dark),
                ),
        );
    }

    // ── the command body ──
    if step.kind == WorkflowStepKind::Command {
        card = command_fields(card, slots, s, k, dark, i, layer);
    }

    // ── the query body: the h-36 SQL frame (React's `workflow-sql-editor`) ──
    if step.kind == WorkflowStepKind::Query {
        let mut field = TextArea::new(&step.sql)
            .placeholder("SELECT ...")
            .rows(6)
            .on_edit(move |s: &mut S| &mut (slots.draft_mut)(s).steps[i].sql);
        if let Some(owner) = form
            .query_key_owner
            .filter(|_| matches!(&form.variant, WorkflowFormVariant::Page))
        {
            let mount = draft.visual_mount.clone();
            let lease = step.edit_lease.clone();
            if let Some(changed) = form.query_field_changed {
                let edit_mount = mount.clone();
                let edit_lease = lease.clone();
                field = field.on_change(move |s: &mut S, _| {
                    let draft = (slots.draft)(s);
                    if edit_mount.same_opening(&draft.visual_mount)
                        && draft
                            .steps
                            .get(i)
                            .is_some_and(|step| edit_lease.same_opening(&step.edit_lease))
                    {
                        changed(s, i);
                    }
                });
            }
            let format = form.query_format_key;
            field = field.on_key(move |s: &mut S, ev, tx| {
                use rune::{Chord, ChordKey, ChordMod};
                if !owner(s) {
                    return false;
                }
                let draft = (slots.draft)(s);
                if !mount.same_opening(&draft.visual_mount)
                    || !draft.steps.get(i).is_some_and(|step| {
                        lease.same_opening(&step.edit_lease) && step.sql.focused
                    })
                {
                    return false;
                }
                if format.is_some_and(|format| format(s, i, ev, tx)) {
                    return true;
                }
                if !Chord::new(ChordKey::Char('/'))
                    .with(ChordMod::Primary)
                    .matches_tx(ev, tx)
                {
                    return false;
                }
                let draft = (slots.draft_mut)(s);
                // on_key is dispatched synchronously by the actual focused
                // child input. Observe its live range, never the render's
                // old SQL, and refuse duplicate/moving IDs and composition.
                if WorkflowQueryStepOwner::capture(draft, i).is_none() {
                    return false;
                }
                if !tx.key_repeat() {
                    crate::sql_editor::toggle_text_edit_line_comments(&mut draft.steps[i].sql);
                }
                true
            });
        }
        card = card.child(
            layout::full_column(format!("{key}-sql"))
                .h(SQL_FRAME_H)
                .min_h(SQL_FRAME_H)
                .child(
                    field
                        .plain()
                        .build(k)
                        .field_frame(k, step.sql.focused)
                        .key(format!("{key}-sql-input"))
                        .h(SQL_FRAME_H),
                ),
        );
    }

    // ── the AI body: the prompt textarea (rows=4) ──
    if step.kind == WorkflowStepKind::Ai {
        card = card.child(
            TextArea::new(&step.prompt)
                .placeholder("AI prompt...")
                .rows(4)
                .on_edit(
                    move |s: &mut S| match (slots.draft_mut)(s).steps.get_mut(i) {
                        Some(step) => &mut step.prompt,
                        None => panic!("step row {i} edits a draft that rebuilt"),
                    },
                )
                .plain()
                .build(k)
                .field_frame(k, step.prompt.focused)
                .key(format!("{key}-prompt")),
        );
    }
    card
}
