//! Legacy JSON-row renderer, including its existing plan, edit and action contracts.
use super::super::{
    column_presentation_plan::{build_column_presentation_plan, PresentationPlanColumn},
    table_header::Column,
};
use super::{
    blob_line, commit_field_edit, displayed_text, field_facts, filtered_columns, DetailPanel,
    FieldCommit, FieldFacts, BUTTON_PAD, EDITOR_MIN_H, FIELD_GAP, FIELD_ICON, FIELD_LABEL_GAP,
    FIELD_PAD_X, FIELD_PAD_Y, HEADER_GAP, INPUT_H, INPUT_PAD_X, INPUT_PAD_Y, PRE_MAX_H,
};
use crate::icons::ICON_MAXIMIZE_2;
use crate::support::{data_type_colors::data_type_color, to_edit_string::to_edit_string};
use crate::ui::{field::FieldFrame, prelude::*};
use rune::{text_input, Key, KeyEvent, ScrollSpec};
use serde_json::Value;
use std::rc::Rc;

/// The field row's rendering inputs, resolved once per frame.
struct FieldRowInputs<'a> {
    column: &'a Column,
    value: Value,
    facts: FieldFacts,
    /// The column's presentation plan (`presentationPlanByColumn.get(name)`).
    plan: Option<super::super::column_presentation_plan::ColumnPresentationPlan>,
    /// `editable && onFieldEdit && rowIndex !== null` — the editor arms.
    on_commit: bool,
}

impl<'a, S: 'static> DetailPanel<'a, S> {
    /// The scrollable field list: the no-columns-found line, or one field
    /// row per visible column.
    pub(super) fn field_list(&self, k: &Kit, row: &Value, dark: bool) -> El {
        let visible = filtered_columns(self.columns, self.state.query_text());
        if visible.is_empty() {
            return col()
                .key("detail-panel-no-columns")
                .grow(1.0)
                .items_center()
                .child(
                    typography::caption(k, t("detail.noColumnsFound").to_owned())
                        .key("detail-panel-no-columns-text"),
                );
        }

        let mut list = col()
            .key("detail-panel-fields")
            .grow(1.0)
            .scroll(ScrollSpec::default());
        for (index, column) in visible.into_iter().enumerate() {
            // `row[col.name]` — a missing field is `undefined`, which the
            // null verdicts cover (`Value::Null`).
            let value = row.get(&column.name).cloned().unwrap_or(Value::Null);
            let plan = self.plan_for_column(&column.name);
            let facts = field_facts(column.ty.as_deref(), &value);
            let on_commit =
                self.editable && self.on_field_edit.is_some() && self.row_index.is_some();
            let inputs = FieldRowInputs {
                column,
                value,
                facts,
                plan,
                on_commit,
            };
            list = list.child(self.field_row(&inputs, index, dark));
        }
        list
    }

    /// The column's presentation plan, built from the same (columns, source,
    /// snapshot) triple the grid builds from (issue-32 T05: the same input
    /// yields the same plan, so the two read identically). `None` while no
    /// snapshot or registry is wired.
    fn plan_for_column(
        &self,
        name: &str,
    ) -> Option<super::super::column_presentation_plan::ColumnPresentationPlan> {
        let snapshot = self.presentation_snapshot?;
        let registry = self.presentation_registry?;
        let column = self.columns.iter().find(|column| column.name == name)?;
        let plan_column = PresentationPlanColumn {
            name: column.name.clone(),
            data_type: column.ty.clone(),
            hints: self.cell_type_hints.cloned(),
        };
        Some(build_column_presentation_plan(
            &plan_column,
            self.presentation_source,
            snapshot,
            registry,
            self.presentation_presenter,
        ))
    }

    /// One field row: the label line (name, type label, quick-look and
    /// presentation entries), then the value arm.
    fn field_row(&self, inputs: &FieldRowInputs<'_>, index: usize, dark: bool) -> El {
        let k = kit(dark);
        let column = inputs.column;
        let facts = &inputs.facts;
        let key = format!("detail-field-{index}");

        let mut field = col()
            .key(key.clone())
            .border_sides([0.0, 0.0, 1.0, 0.0], k.alpha(k.c.border_base, 0.5))
            .px(FIELD_PAD_X)
            .py(FIELD_PAD_Y)
            .child(self.label_row(inputs, index, dark));

        // The value arm, React's order: the editable display (click / Enter
        // / Space enters the editor), the editor itself, the blob line, the
        // read-only pre.
        let editing = self.state.field_editor(&column.name).is_some();
        if inputs.on_commit && !editing {
            field = field.child(self.display_container(inputs, index, dark));
        } else if inputs.on_commit && editing {
            field = field.child(self.inline_editor(inputs, dark));
        } else if facts.is_blob && !facts.is_null {
            field = field.child(self.blob_text(inputs, &k));
        } else {
            field = field.child(self.value_pre(inputs, &k));
        }

        field
    }

    /// The label row: the column name, the type label, the quick-look entry
    /// and (when the host wired it) the presentation entry.
    fn label_row(&self, inputs: &FieldRowInputs<'_>, index: usize, dark: bool) -> El {
        let k = kit(dark);
        let column = inputs.column;
        let facts = &inputs.facts;

        let mut label = row()
            .key(format!("detail-field-{index}-label"))
            .items_center()
            .justify_between()
            .gap(HEADER_GAP)
            .pb(FIELD_LABEL_GAP)
            .child(
                k.muted_text(column.name.clone(), k.ty.text_xsmall_medium)
                    .key(format!("detail-field-{index}-name"))
                    .truncate()
                    .help_when_truncated(column.name.clone()),
            );

        // The trailing cluster: the type label, then the two entries.
        let mut cluster = row()
            .key(format!("detail-field-{index}-meta"))
            .shrink()
            .items_center()
            .gap(FIELD_GAP);
        if let Some(ty) = &column.ty {
            if !ty.is_empty() {
                cluster = cluster.child(
                    styled_text(
                        ty.clone(),
                        k.ty.text_xsmall.mono(),
                        data_type_color(Some(ty), self.cell_type_hints, dark),
                    )
                    .key(format!("detail-field-{index}-type"))
                    .truncate()
                    .help_when_truncated(ty.clone()),
                );
            }
        }
        // The quick-look entry (DBR-05's drawer half): state + gate land
        // here, the dialog itself with T378.
        if facts.can_quick_look {
            let mut quick = row()
                .key(format!("detail-field-{index}-quick-look"))
                .shrink()
                .items_center()
                .radius(crate::ui::BUTTON_RADIUS)
                .py(BUTTON_PAD)
                .focusable(true)
                .focus_ring(2.0, 2.0, k.c.border_focus)
                .hover(k.c.surface_raised)
                .help(t("detail.quickLook").to_owned())
                .child(
                    icon(&ICON_MAXIMIZE_2, FIELD_ICON)
                        .key(format!("detail-field-{index}-quick-look-icon"))
                        .color(k.c.text_muted),
                );
            if let Some(host) = &self.host {
                let host = Rc::clone(host);
                let name = column.name.clone();
                quick = quick.on_press(move |s: &mut S| {
                    host(s).quick_look = Some(name.clone());
                });
            }
            cluster = cluster.child(quick);
        }
        // The presentation entry (T09): React's `data-testid` shape is the
        // element key here. It mounts only when the callback exists.
        if let Some(on_open) = &self.on_open_column_presentation {
            let mut presentation = row()
                .key(format!("detail-field-presentation-{}", column.name))
                .shrink()
                .items_center()
                .radius(crate::ui::BUTTON_RADIUS)
                .py(BUTTON_PAD)
                .focusable(true)
                .focus_ring(2.0, 2.0, k.c.border_focus)
                .hover(k.c.surface_raised)
                .help(t("dataTable.columnPresentation").to_owned())
                .child(
                    typography::caption(k, t("dataTable.columnPresentation").to_owned())
                        .key(format!("detail-field-{index}-presentation-label")),
                );
            let on_open = Rc::clone(on_open);
            let name = column.name.clone();
            presentation = presentation.on_press(move |s: &mut S| on_open(s, &name));
            cluster = cluster.child(presentation);
        }
        label = label.child(cluster);
        label
    }

    /// BUG-005's display container: `role="button"`, press / Enter / Space
    /// enters the editor. The content is the same pre/blob pair the
    /// read-only arm paints.
    fn display_container(&self, inputs: &FieldRowInputs<'_>, index: usize, dark: bool) -> El {
        let k = kit(dark);
        let facts = &inputs.facts;
        let mut container = col()
            .key(format!("detail-field-{index}-display"))
            .role("button")
            .focusable(true)
            .focus_ring(2.0, 2.0, k.c.border_focus);
        let content = if facts.is_blob && !facts.is_null {
            self.blob_text(inputs, &k)
        } else {
            self.value_pre(inputs, &k)
        };
        container = container.child(content);
        if let Some(host) = &self.host {
            let host_press = Rc::clone(host);
            let name_press = inputs.column.name.clone();
            let value_press = inputs.value.clone();
            let host_key = Rc::clone(host);
            let name_key = inputs.column.name.clone();
            let value_key = inputs.value.clone();
            container = container
                .on_press(move |s: &mut S| host_press(s).enter_edit(&name_press, &value_press))
                .on_key(move |s: &mut S, event: &KeyEvent, _tx: &mut Tx| {
                    // React's Enter / Space activation on the display
                    // container. Rune has no `Key::Space` — a plain space
                    // arrives as `Text(" ")`.
                    let space = matches!(&event.key, Key::Text(text) if text == " ");
                    if matches!(event.key, Key::Enter) || space {
                        host_key(s).enter_edit(&name_key, &value_key);
                        true
                    } else {
                        false
                    }
                });
        }
        container
    }

    /// The read-only `<pre>`: `NULL` italic muted, a presentation's `text`
    /// result, pretty JSON, or the shared formatter — mono, wrapped
    /// (`whitespace-pre-wrap break-all`), capped (`max-h-32`).
    fn value_pre(&self, inputs: &FieldRowInputs<'_>, k: &Kit) -> El {
        let facts = &inputs.facts;
        let text_content = displayed_text(facts, &inputs.value, inputs.plan.as_ref());
        let mut pre = text(text_content)
            .key(format!("detail-field-{}-value", inputs.column.name))
            .font(k.ty.mono)
            .max_h(PRE_MAX_H)
            .wrap()
            .wrap_anywhere();
        if facts.is_null {
            // React's italic `NULL` in the muted ink.
            pre = pre.color(k.c.text_muted).font(k.ty.mono.italic());
        } else {
            pre = pre.color(k.c.text_base);
        }
        pre
    }

    /// The blob line: `BLOB 数据 · <n> 字节`, mono, italic, muted.
    fn blob_text(&self, inputs: &FieldRowInputs<'_>, k: &Kit) -> El {
        k.muted_text(blob_line(&inputs.value), k.ty.mono.italic())
            .key(format!("detail-field-{}-blob", inputs.column.name))
    }

    /// The inline editor (BUG-005): a single-line field for short values, a
    /// multiline one for long text. Return submits (the runtime's
    /// `on_submit`): a short field's submit runs the commit chain and
    /// returns the field to display; a long-text field's submit inserts the
    /// newline React's editor inserts (the `ai_context_settings` shape).
    ///
    /// Escape is the runtime's field Escape — the caret blurs and nothing
    /// else happens: Rune exposes no field-level Escape or blur hook (the
    /// `column_mapping_editor` / T023-S3 precedent), so the editing entry
    /// stays until a submit; the next activation re-seeds the local from
    /// the value, which is React's restore. React's blur-commit is the same
    /// documented deviation class: edits land on Enter only.
    fn inline_editor(&self, inputs: &FieldRowInputs<'_>, dark: bool) -> El {
        let k = kit(dark);
        let column = inputs.column;
        let facts = &inputs.facts;
        let Some(host) = &self.host else {
            return self.value_pre(inputs, &k);
        };
        let Some(edit) = self.state.field_editor(&column.name) else {
            return self.value_pre(inputs, &k);
        };
        let mut field = text_input(edit, k.ty.mono)
            .key(format!("detail-field-{}-editor", column.name))
            .fit_width()
            .min_h(if facts.is_long_text {
                EDITOR_MIN_H
            } else {
                INPUT_H
            })
            .px(INPUT_PAD_X)
            .py(INPUT_PAD_Y)
            .field_frame(k, edit.focused);
        if !facts.is_long_text {
            field = field.single_line();
        }
        // The editor's accessor: the field's TextEdit inside the drawer's
        // own state.
        let host_edit = Rc::clone(host);
        let name = column.name.clone();
        field = field.on_edit(rune::edit_access(move |s: &mut S| {
            host_edit(s)
                .editing
                .get_mut(&name)
                .expect("the editing field mounts only while its edit state exists")
        }));

        // Return's two meanings. A long-text field takes the newline
        // (React's Enter inside `wrap="off"` textareas); a short field's
        // submit is the commit: the pure chain decides, `onFieldEdit`
        // delivers, and the field returns to display (BUG-005's
        // commit-then-setEditing(false)).
        if facts.is_long_text {
            let host_newline = Rc::clone(host);
            let name = column.name.clone();
            field = field.on_submit(move |s: &mut S, _tx: &mut Tx| {
                host_newline(s)
                    .editing
                    .get_mut(&name)
                    .expect("the editing field mounts only while its edit state exists")
                    .insert("\n");
            });
        } else if let Some(on_field_edit) = &self.on_field_edit {
            let host_submit = Rc::clone(host);
            let on_field_edit = Rc::clone(on_field_edit);
            let name = column.name.clone();
            let ty = column.ty.clone().unwrap_or_default().to_lowercase();
            let display = to_edit_string(&inputs.value);
            let value_is_null = facts.is_null;
            let Some(row_index) = self.row_index else {
                return field;
            };
            field = field.on_submit(move |s: &mut S, _tx: &mut Tx| {
                let trimmed = host_submit(s)
                    .field_editor(&name)
                    .map(|edit| edit.text.clone())
                    .unwrap_or_default();
                match commit_field_edit(&ty, &trimmed, &display, value_is_null) {
                    FieldCommit::NoChange => {}
                    FieldCommit::Null => on_field_edit(s, row_index, &name, Value::Null),
                    FieldCommit::Value(value) => on_field_edit(s, row_index, &name, value),
                }
                // React's commit handler: onCommit then setEditing(false).
                host_submit(s).exit_edit(&name);
            });
        }
        field
    }
}
