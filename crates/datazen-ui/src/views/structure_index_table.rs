//! Port of `windows/connection/structure/StructureIndexTable.tsx`.
//!
//! React is a form table over index drafts: a name input, an ordered column
//! picker (chips with per-chip remove plus an "add column" select), a unique
//! checkbox, an optional index-type select (gated by the `indexType` driver
//! capability) and a delete button (gated by `dropIndex`). An empty draft list
//! shows `structEditor.noIndexes`. Driver capabilities decide which controls
//! are enabled and a disabled control carries `structEditor.capDisabled` as its
//! tooltip. This port keeps that contract and emits every edit/remove/add as a
//! [`StructureIndexAction`] through an injected host port — no fake IPC.
//!
//! ## Keys
//!
//! Header and row keys are named after the React elements
//! (`structure-index-head-{i}`, `structure-index-row-{id}`, ...). The pure
//! `suggested_index_name` helper is ported verbatim.
//!
//! The connection-bound editor owns the drafts and text-edit states; the
//! table borrows that state while mounting controls.

use crate::ui::bind_action as emit;
use crate::ui::prelude::*;
use std::collections::BTreeMap;
use std::rc::Rc;

use rune::TextEdit;
use rune_kit::SortDir;

use crate::icons::{ICON_TRASH, ICON_X};
use crate::structure_editor::control_hints::{cap_enabled, CONTROL_DISABLED_KEY};
use crate::structure_editor::{
    StructureCapabilities, StructureCapabilityFlag, StructureIndexDraft,
};
use crate::ui::toggle::Checkbox;

pub const ROOT_KEY: &str = "structure-index-table";
pub const EMPTY_KEY: &str = "structure-index-empty";

/// React `suggestedIndexName` (exported from the same file).
pub fn suggested_index_name(table_name: &str, columns: &[String]) -> String {
    let base = table_name.trim();
    let base = if base.is_empty() { "table" } else { base };
    if columns.is_empty() {
        format!("idx_{base}")
    } else {
        format!("idx_{}_{}", base, columns.join("_"))
    }
}

/// A patch to one index draft (`Partial<StructureIndexDraft>`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IndexPatch {
    Name(String),
    Columns(Vec<String>),
    IsUnique(bool),
    IndexType(String),
}

/// Borrow the editor's authoritative drafts and controls while painting.
#[derive(Clone, Debug, Default)]
pub struct StructureIndexTableVm<'a> {
    pub caps: Option<&'a StructureCapabilities>,
    /// Some for local create-table drafts: removal edits the draft, not a
    /// database index. None retains the ordinary drop-index capability gate.
    pub draft_editable: Option<bool>,
    pub column_names: Vec<&'a str>,
    pub table_name: &'a str,
    pub indexes: &'a [StructureIndexDraft],
    pub name_edits: Option<&'a BTreeMap<String, TextEdit>>,
    pub sort: Option<(usize, SortDir)>,
    pub open_method_for: Option<&'a str>,
}

impl StructureIndexTableVm<'_> {
    fn index_methods(&self) -> &[String] {
        self.caps.map_or(&[], |caps| caps.index_methods.as_slice())
    }

    fn can_edit(&self) -> bool {
        cap_enabled(self.caps, StructureCapabilityFlag::CreateIndex)
            && self.draft_editable.unwrap_or(true)
    }

    fn can_drop(&self) -> bool {
        match self.draft_editable {
            Some(_) => self.can_edit(),
            None => cap_enabled(self.caps, StructureCapabilityFlag::DropIndex),
        }
    }

    /// React's `indexType` capability gate.
    pub fn show_index_type(&self) -> bool {
        cap_enabled(self.caps, StructureCapabilityFlag::IndexType)
    }

    /// React's `row_order` after the host-owned sort by name / columns / type.
    pub fn row_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.indexes.len()).collect();
        if let Some((column, dir)) = self.sort {
            order.sort_by(|&a, &b| {
                let value = |index: usize| -> String {
                    let Some(draft) = self.indexes.get(index) else {
                        return String::new();
                    };
                    match column {
                        0 => draft.name.to_lowercase(),
                        1 => draft.columns.join("_").to_lowercase(),
                        _ => draft.index_type.as_deref().unwrap_or_default().to_lowercase(),
                    }
                };
                dir.apply(value(a).cmp(&value(b)))
            });
        }
        order
    }
}

/// Update the edited draft's selected columns and preserve a custom name.
/// Return whether the name edit buffer must be refreshed.
pub fn update_index_columns(
    table_name: &str,
    index: &mut StructureIndexDraft,
    columns: Vec<String>,
) -> bool {
    let rename = index.name.trim().is_empty()
        || index.name == suggested_index_name(table_name, &index.columns);
    if rename {
        index.name = suggested_index_name(table_name, &columns);
    }
    index.columns = columns;
    rename
}

/// Every intent the table emits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructureIndexAction {
    Update { id: String, patch: IndexPatch },
    Remove(String),
    AddColumn { id: String, column: String },
    Select(String),
    Sort(usize),
    ToggleMethod(String),
}

pub type StructureIndexActionFn<S> = Rc<dyn Fn(&mut S, StructureIndexAction) + 'static>;

fn disabled_title(
    caps: Option<&StructureCapabilities>,
    control: StructureCapabilityFlag,
) -> Option<&'static str> {
    if cap_enabled(caps, control) {
        None
    } else {
        Some(t(CONTROL_DISABLED_KEY))
    }
}

/// Build the table into a single element.
pub fn build<S: 'static>(
    vm: &StructureIndexTableVm<'_>,
    on_action: &Option<StructureIndexActionFn<S>>,
    dark: bool,
) -> El {
    build_with_name_edits(vm, on_action, None, dark)
}

pub(super) type NameEdit<S> = Rc<dyn for<'a> Fn(&'a mut S, &str) -> &'a mut TextEdit>;

pub(super) fn build_with_name_edits<S: 'static>(
    vm: &StructureIndexTableVm<'_>,
    on_action: &Option<StructureIndexActionFn<S>>,
    edits: Option<NameEdit<S>>,
    dark: bool,
) -> El {
    let k = kit(dark);
    if vm.indexes.is_empty() {
        return layout::full_column(EMPTY_KEY).child(
            typography::secondary(k, t("structEditor.noIndexes"))
                .px(16.0)
                .py(8.0),
        );
    }

    let mut headers = vec![
        t("indexes.indexName"),
        t("indexes.columns"),
        t("indexes.unique"),
    ];
    if vm.show_index_type() {
        headers.push(t("indexes.indexType"));
    }
    let mut head = layout::flexible_row("structure-index-head")
        .h(32.0)
        .center_y();
    for (index, label) in headers.iter().enumerate() {
        head = head.child(
            typography::secondary(k, (*label).to_owned())
                .key(format!("structure-index-head-{index}"))
                .flex_width()
                .truncate(),
        );
    }
    // A keyed sort strip stands in for React's native header menu (host-owned).
    let mut sort_strip = layout::full_row("structure-index-sort-strip").gap(8.0);
    for (index, label) in headers.iter().enumerate() {
        sort_strip = sort_strip.child(
            text((*label).to_owned())
                .key(format!("structure-index-sort-{index}"))
                .hover(k.c.surface_hover)
                .role("button")
                .focusable(true)
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted)
                .on_press(emit(on_action, StructureIndexAction::Sort(index))),
        );
    }

    let mut body = layout::flexible_column("structure-index-body");
    for original in vm.row_order() {
        body = body.child(index_row(vm, original, on_action, &edits, dark));
    }
    layout::flexible_column(ROOT_KEY)
        .child(head)
        .child(sort_strip)
        .child(body)
}

fn index_row<S: 'static>(
    vm: &StructureIndexTableVm<'_>,
    index: usize,
    on_action: &Option<StructureIndexActionFn<S>>,
    edits: &Option<NameEdit<S>>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let Some(draft) = vm.indexes.get(index) else {
        return row().key(format!("structure-index-row-missing-{index}"));
    };
    let can_edit = vm.can_edit();
    let can_drop = vm.can_drop();
    let edit_title = (!can_edit).then(|| t(CONTROL_DISABLED_KEY));
    let suggested = suggested_index_name(vm.table_name, &draft.columns);
    let fallback;
    let name_edit = if let Some(edit) = vm.name_edits.and_then(|edits| edits.get(&draft.id)) {
        edit
    } else {
        fallback = TextEdit::new(draft.name.clone());
        &fallback
    };

    let mut name_field =
        TextField::standard(format!("structure-index-name-{}", draft.id), name_edit)
            .grow()
            .min_width(120.0)
            .text_style(k.ty.text_small)
            .placeholder(if suggested.is_empty() {
                "idx_name"
            } else {
                &suggested
            });
    if let Some(edit) = edits.clone().filter(|_| can_edit) {
        let lens = edit.clone();
        let id = draft.id.clone();
        let id_for_edit = id.clone();
        let callback = on_action.clone();
        name_field = name_field
            .on_edit(rune::edit_access(move |state: &mut S| {
                lens(state, &id_for_edit)
            }))
            .on_change(move |state: &mut S, _| {
                let name = edit(state, &id).text.clone();
                if let Some(callback) = &callback {
                    callback(
                        state,
                        StructureIndexAction::Update {
                            id: id.clone(),
                            patch: IndexPatch::Name(name),
                        },
                    );
                }
            });
    } else {
        name_field = name_field.disabled(true);
    }
    let mut name_el = name_field.build(dark);
    if can_edit && edits.is_none() {
        name_el = name_el.disabled(false).focusable(true);
    }
    if let Some(title) = edit_title {
        name_el = name_el.help(title);
    }

    // Column chips in selection order, each with a remove control.
    let mut chips = row()
        .key(format!("structure-index-columns-{}", draft.id))
        .flex_width()
        .gap(4.0);
    for (order, column) in draft.columns.iter().enumerate() {
        let mut chip = row()
            .key(format!("structure-index-chip-{}-{order}", draft.id))
            .h(20.0)
            .px(6.0)
            .center_y()
            .radius(4.0)
            .fill(k.alpha(k.c.text_accent, 0.10))
            .child(
                typography::caption(k, format!("#{}", order + 1))
                    .key(format!("structure-index-chip-order-{}-{order}", draft.id)),
            )
            .child(typography::accent_caption(k, column.clone()));
        if can_edit {
            chip = chip.child(
                icon(&ICON_X, 10.0)
                    .key(format!("structure-index-chip-remove-{}-{order}", draft.id))
                    .role("button")
                    .label(t("filter.remove"))
                    .on_press(emit(
                        on_action,
                        StructureIndexAction::Update {
                            id: draft.id.clone(),
                            patch: IndexPatch::Columns(
                                draft
                                    .columns
                                    .iter()
                                    .enumerate()
                                    .filter(|(i, _)| *i != order)
                                    .map(|(_, c)| c.clone())
                                    .collect(),
                            ),
                        },
                    )),
            );
        }
        chips = chips.child(chip);
    }
    if can_edit {
        for column in vm
            .column_names
            .iter()
            .copied()
            .filter(|name| !draft.columns.iter().any(|column| column == name))
        {
            chips = chips.child(
                text(column)
                    .key(format!("structure-index-add-{}-{}", draft.id, column))
                    .role("button")
                    .focusable(true)
                    .font(k.ty.text_xsmall)
                    .label(t("indexes.addColumn"))
                    .color(k.c.text_accent)
                    .on_press(emit(
                        on_action,
                        StructureIndexAction::AddColumn {
                            id: draft.id.clone(),
                            column: column.to_owned(),
                        },
                    )),
            );
        }
        if draft.columns.is_empty() && vm.column_names.is_empty() {
            chips = chips.child(typography::caption(k, t("indexes.selectColumns")));
        }
    }

    let unique = Checkbox::new(
        format!("structure-index-unique-{}", draft.id),
        draft.is_unique,
    )
    .disabled(!can_edit);
    let unique = if can_edit {
        let id = draft.id.clone();
        let was = draft.is_unique;
        match on_action.clone() {
            Some(callback) => unique.on_toggle(move |s: &mut S| {
                callback(
                    s,
                    StructureIndexAction::Update {
                        id: id.clone(),
                        patch: IndexPatch::IsUnique(!was),
                    },
                );
            }),
            None => unique,
        }
    } else {
        unique
    };

    let mut cells = layout::flexible_aligned_row(format!("structure-index-row-{}", draft.id), 8.0)
        .px(8.0)
        .py(6.0)
        .fill(k.c.surface_base)
        .child(name_el)
        .child(chips)
        .child(unique.build(k));

    if vm.show_index_type() {
        let selected = draft.index_type.as_deref().unwrap_or_else(|| {
            vm.index_methods().first().map_or("btree", String::as_str)
        });
        let mut method = row()
            .key(format!("structure-index-method-{}", draft.id))
            .role("button")
            .h(24.0)
            .px(6.0)
            .center_y()
            .radius(crate::ui::BUTTON_RADIUS)
            .fill(k.c.surface_raised)
            .child(typography::body(k, selected));
        // React renders <Select disabled={!canEdit}>: without the createIndex
        // capability the control stays visible but emits no change.
        if can_edit {
            method = method.hover(k.c.border_hover).on_press(emit(
                on_action,
                StructureIndexAction::ToggleMethod(draft.id.clone()),
            ));
        } else {
            method = method.disabled(true);
        }
        if let Some(title) = disabled_title(vm.caps, StructureCapabilityFlag::IndexType) {
            method = method.help(title);
        } else if !can_edit {
            method = method.help(t(CONTROL_DISABLED_KEY));
        }
        cells = cells.child(method);
    }

    let mut delete = icon(&ICON_TRASH, 14.0)
        .key(format!("structure-index-remove-{}", draft.id))
        .role("button")
        .focusable(can_drop)
        .color(k.c.text_muted)
        .label(if can_drop {
            t("common.deleteIndex")
        } else {
            t(CONTROL_DISABLED_KEY)
        });
    if can_drop {
        delete = delete.hover(k.alpha(k.c.danger.fg, 0.12)).on_press(emit(
            on_action,
            StructureIndexAction::Remove(draft.id.clone()),
        ));
    }
    let cells = cells.child(delete);
    if can_edit && vm.open_method_for == Some(draft.id.as_str()) {
        let choices = row()
            .gap(4.0)
            .flex_wrap()
            .children(vm.index_methods().iter().map(|method| {
                rune_kit::Button::new(method.clone())
                    .control_size(rune_kit::ControlSize::Small)
                    .on_press(emit(
                        on_action,
                        StructureIndexAction::Update {
                            id: draft.id.clone(),
                            patch: IndexPatch::IndexType(method.clone()),
                        },
                    ))
                    .build_keyed(k, format!("structure-index-method-{}-{method}", draft.id))
            }));
        col().w_full().child(cells).child(choices)
    } else {
        cells
    }
}
