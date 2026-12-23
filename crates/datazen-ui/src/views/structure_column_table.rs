//! `StructureColumnTable`, ported 1:1 from
//! `packages/frontend/src/windows/connection/structure/StructureColumnTable.tsx`.
//!
//! A form table over column drafts: name / type / nullable / primary key /
//! unique (create mode) / default / comment (when configured) plus a grip and
//! a remove button. Driver capability hints decide which controls are enabled;
//! every edit is emitted as a host action (no fake IPC). Rune has no native
//! drag payload, so drag intents carry the row index only.
//!
//! ## Removal stage
//!
//! No production host mounts this table yet; the structure editor will own the
//! drafts and apply the patches. Per-item allow annotations carry that removal
//! stage until then.

use rune_kit::SortDir;
use std::collections::BTreeSet;
use std::rc::Rc;

use rune::{col, icon, row, text, El, TextEdit};

use crate::i18n::t;
use crate::icons::{ICON_LAYOUT, ICON_TRASH};
use crate::ui::field::TextField;
use crate::ui::kit::kit;
use crate::ui::toggle::Checkbox;

const ROOT: &str = "structure-column-table";
// Keep header and controls on the same column widths at every viewport size.
const GRIP_WIDTH: f32 = 22.0;
const NAME_WIDTH: f32 = 140.0;
const TYPE_WIDTH: f32 = 160.0;
const NULLABLE_WIDTH: f32 = 64.0;
const PRIMARY_WIDTH: f32 = 32.0;
const UNIQUE_WIDTH: f32 = 57.0;
const VALUE_WIDTH: f32 = 120.0;
const REMOVE_WIDTH: f32 = 30.0;

const DISABLED_KEY: &str = "structEditor.capDisabled";

/// React `mode: 'create' | 'alter'`.
#[allow(dead_code)] // VM mirror; consumed by the capability gates and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EditorMode {
    #[default]
    Create,
    Alter,
}

/// One `StructureCapabilityFlag` the table gates on.
#[allow(dead_code)] // VM mirror; consumed by cap_enabled and tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    CreateTable,
    AddColumn,
    RenameColumn,
    AlterType,
    AlterNullability,
    AlterDefault,
    AlterPrimaryKey,
    CreateIndex,
    Comment,
    DropColumn,
    ReorderColumn,
}

/// React `StructureCapabilities` reduced to the flags this table reads.
#[allow(dead_code)] // VM surface; supplied by the driver capability feed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StructureCapabilities {
    pub create_table: bool,
    pub add_column: bool,
    pub rename_column: bool,
    pub alter_type: bool,
    pub alter_nullability: bool,
    pub alter_default: bool,
    pub alter_primary_key: bool,
    pub create_index: bool,
    pub comment: bool,
    pub drop_column: bool,
    pub reorder_column: bool,
}

/// React `capEnabled(caps, control)`.
#[allow(dead_code)] // pure helper; consumed by the gates and tests.
pub fn cap_enabled(caps: Option<&StructureCapabilities>, control: Capability) -> bool {
    let Some(caps) = caps else { return false };
    match control {
        Capability::CreateTable => caps.create_table,
        Capability::AddColumn => caps.add_column,
        Capability::RenameColumn => caps.rename_column,
        Capability::AlterType => caps.alter_type,
        Capability::AlterNullability => caps.alter_nullability,
        Capability::AlterDefault => caps.alter_default,
        Capability::AlterPrimaryKey => caps.alter_primary_key,
        Capability::CreateIndex => caps.create_index,
        Capability::Comment => caps.comment,
        Capability::DropColumn => caps.drop_column,
        Capability::ReorderColumn => caps.reorder_column,
    }
}

/// React `controlDisabledKey` (always `structEditor.capDisabled`).
#[allow(dead_code)] // pure helper; consumed by disabled tooltips and tests.
pub fn control_disabled_key() -> &'static str {
    DISABLED_KEY
}

/// One editable cell's field, for the host's `TextEdit` accessor.
#[allow(dead_code)] // host seam; removed with the structure host wiring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnField {
    Name,
    DataType,
    DefaultValue,
    Comment,
}

/// One staged patch, mirroring React's `Partial<StructureColumnDraft>` writes.
#[allow(dead_code)] // host port; removed with the structure host wiring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColumnPatch {
    Name(String),
    DataType(String),
    Nullable(bool),
    PrimaryKey(bool),
    Unique(bool),
    DefaultValue(Option<String>),
    Comment(Option<String>),
}

/// One `StructureColumnDraft` row.
#[allow(dead_code)] // VM mirror; supplied by the structure editor host.
#[derive(Clone, Debug, Default)]
pub struct ColumnDraft {
    pub id: String,
    pub name: TextEdit,
    pub data_type: TextEdit,
    pub nullable: bool,
    pub is_primary_key: bool,
    pub is_unique: bool,
    pub default_value: TextEdit,
    pub comment: TextEdit,
}

/// React `StructureEditorUiConfig` subset this table reads.
#[allow(dead_code)] // VM surface; supplied by the driver metadata.
#[derive(Clone, Debug, Default)]
pub struct UiConfig {
    pub show_comment: bool,
    pub column_types: Vec<String>,
    pub default_column_type: String,
}

/// Full view snapshot for one table.
#[allow(dead_code)] // VM surface; owned by the structure editor host.
#[derive(Clone, Debug, Default)]
pub struct StructureColumnTableVm {
    pub mode: EditorMode,
    pub caps: Option<StructureCapabilities>,
    pub ui_config: UiConfig,
    pub columns: Vec<ColumnDraft>,
    pub original_ids: BTreeSet<String>,
    pub reorder_enabled: bool,
    pub drag_idx: Option<usize>,
    pub sort: Option<(usize, SortDir)>,
}

impl StructureColumnTableVm {
    fn is_new(&self, column: &ColumnDraft) -> bool {
        !self.original_ids.contains(&column.id)
    }

    fn can(&self, column: &ColumnDraft, control: Capability) -> bool {
        let caps = self.caps.as_ref();
        if self.is_new(column) {
            if control == Capability::RenameColumn {
                return true;
            }
            if matches!(
                control,
                Capability::AlterType | Capability::AlterNullability | Capability::AlterDefault
            ) {
                return if self.mode == EditorMode::Create {
                    cap_enabled(caps, Capability::CreateTable)
                } else {
                    cap_enabled(caps, Capability::AddColumn)
                };
            }
        }
        cap_enabled(caps, control)
    }

    /// React's rendered row order after the host-owned sort.
    #[allow(dead_code)] // pure helper; consumed by the table and tests.
    pub fn row_order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.columns.len()).collect();
        if let Some((column, dir)) = self.sort {
            order.sort_by(|&a, &b| {
                let left = self.columns.get(a).map_or("", |item| match column {
                    0 => item.name.text.as_str(),
                    1 => item.data_type.text.as_str(),
                    2 => item.default_value.text.as_str(),
                    _ => item.comment.text.as_str(),
                });
                let right = self.columns.get(b).map_or("", |item| match column {
                    0 => item.name.text.as_str(),
                    1 => item.data_type.text.as_str(),
                    2 => item.default_value.text.as_str(),
                    _ => item.comment.text.as_str(),
                });
                dir.apply(left.to_lowercase().cmp(&right.to_lowercase()))
            });
        }
        order
    }
}

/// Every intent the table emits.
#[allow(dead_code)] // host port; removed with the structure host wiring.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StructureColumnAction {
    Update { id: String, patch: ColumnPatch },
    Remove(String),
    Select(usize),
    DragStart(usize),
    DragOver { target: usize },
    DragEnd,
    Sort(usize),
}

pub(super) type ActionFn<S> = Rc<dyn Fn(&mut S, StructureColumnAction) + 'static>;
pub(super) type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S, &str, ColumnField) -> &'b mut TextEdit>;

fn emit<S: 'static>(
    on_action: &Option<ActionFn<S>>,
    action: StructureColumnAction,
) -> impl Fn(&mut S) + Clone {
    let callback = on_action.clone();
    move |s: &mut S| {
        if let Some(callback) = &callback {
            callback(s, action.clone());
        }
    }
}

/// Build the table into one column.
#[allow(dead_code)] // consumer: the structure editor host (not landed).
pub fn build<S: 'static>(
    vm: &StructureColumnTableVm,
    edits: Option<EditFn<S>>,
    on_action: Option<ActionFn<S>>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let show_unique = vm.mode == EditorMode::Create;
    let show_comment = vm.ui_config.show_comment;
    let mut headers = vec![
        ("", GRIP_WIDTH),
        (t("structView.fieldName"), NAME_WIDTH),
        (t("structView.type"), TYPE_WIDTH),
        (t("structView.nullable"), NULLABLE_WIDTH),
        (t("structView.primaryKey"), PRIMARY_WIDTH),
    ];
    if show_unique {
        headers.push((t("structView.unique"), UNIQUE_WIDTH));
    }
    headers.push((t("structView.defaultValue"), VALUE_WIDTH));
    if show_comment {
        headers.push((t("structView.comment"), VALUE_WIDTH));
    }
    headers.push(("", REMOVE_WIDTH));

    let min_width: f32 = headers.iter().map(|(_, width)| *width).sum();
    let viewport_width = rune::memo::layout_size(ROOT).map_or(min_width, |[width, _]| width);
    let field_extra = (viewport_width - min_width).max(0.0) / if show_comment { 4.0 } else { 3.0 };
    let mut head = row()
        .key("structure-column-head")
        .w_full()
        .h(36.0)
        .center_y()
        .fill(k.c.layer_02)
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base);
    for (index, (label, width)) in headers.into_iter().enumerate() {
        let constraint = (3..=4 + usize::from(show_unique)).contains(&index);
        let width = if !constraint && !label.is_empty() {
            width + field_extra
        } else {
            width
        };
        let mut cell = row()
            .key(format!("structure-column-head-{index}"))
            .w(width)
            .min_w(width)
            .center_y();
        cell = if constraint {
            cell.justify_center()
        } else {
            cell.px(8.0)
        };
        if !label.is_empty() {
            cell = cell.child(
                text(label)
                    .key(format!("structure-sort-{index}"))
                    .role("button")
                    .focusable(true)
                    .color(k.c.text_muted)
                    .truncate()
                    .on_press(emit(&on_action, StructureColumnAction::Sort(index))),
            );
        }
        head = head.child(cell);
    }

    let mut body = col().key("structure-column-body").w_full().min_w(0.0);
    for original in vm.row_order() {
        let Some(column) = vm.columns.get(original) else {
            continue;
        };
        body = body.child(column_row::<S>(
            vm,
            column,
            original,
            show_unique,
            show_comment,
            field_extra,
            &edits,
            &on_action,
            dark,
        ));
    }

    col().key(ROOT).w_full().min_w(0.0).scroll_x().child(
        col()
            .key("structure-column-grid")
            .w(viewport_width.max(min_width))
            .min_w(min_width)
            .child(head)
            .child(body),
    )
}

#[allow(clippy::too_many_arguments)]
fn column_row<S: 'static>(
    vm: &StructureColumnTableVm,
    column: &ColumnDraft,
    index: usize,
    show_unique: bool,
    show_comment: bool,
    field_extra: f32,
    edits: &Option<EditFn<S>>,
    on_action: &Option<ActionFn<S>>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let id = column.id.clone();
    let mut row_el = row()
        .key(format!("structure-column-row-{}", column.id))
        .w_full()
        .h(40.0)
        .center_y()
        .border_sides([0.0, 0.0, 1.0, 0.0], k.c.border_base)
        .on_press(emit(on_action, StructureColumnAction::Select(index)));

    let grip = icon(&ICON_LAYOUT, 14.0)
        .key(format!("structure-column-grip-{}", column.id))
        .color(k.c.text_muted)
        .help(if vm.reorder_enabled {
            String::new()
        } else {
            t(control_disabled_key()).to_owned()
        });
    row_el = row_el.child(row().w(GRIP_WIDTH).min_w(GRIP_WIDTH).center().child(grip));

    row_el = row_el.child(text_field::<S>(
        ColumnField::Name,
        &column.name,
        &column.id,
        vm.can(column, Capability::RenameColumn),
        field_extra,
        edits,
        on_action,
        dark,
    ));
    row_el = row_el.child(text_field::<S>(
        ColumnField::DataType,
        &column.data_type,
        &column.id,
        vm.can(column, Capability::AlterType),
        field_extra,
        edits,
        on_action,
        dark,
    ));

    let nullable = Checkbox::new(
        format!("structure-column-nullable-{}", column.id),
        column.nullable,
    )
    .disabled(!vm.can(column, Capability::AlterNullability));
    let nullable = match on_action.clone() {
        Some(callback) if vm.can(column, Capability::AlterNullability) => {
            let id = id.clone();
            let checked = !column.nullable;
            nullable.on_toggle(move |s: &mut S| {
                callback(
                    s,
                    StructureColumnAction::Update {
                        id: id.clone(),
                        patch: ColumnPatch::Nullable(checked),
                    },
                )
            })
        }
        _ => nullable,
    };
    row_el = row_el.child(constraint_cell(
        nullable,
        "structView.nullable",
        NULLABLE_WIDTH,
        k,
    ));

    let pk = Checkbox::new(
        format!("structure-column-pk-{}", column.id),
        column.is_primary_key,
    )
    .disabled(!vm.can(column, Capability::AlterPrimaryKey));
    let pk = match on_action.clone() {
        Some(callback) if vm.can(column, Capability::AlterPrimaryKey) => {
            let id = id.clone();
            let was_nullable = column.nullable;
            let checked = !column.is_primary_key;
            pk.on_toggle(move |s: &mut S| {
                callback(
                    s,
                    StructureColumnAction::Update {
                        id: id.clone(),
                        patch: ColumnPatch::PrimaryKey(checked),
                    },
                );
                if checked && was_nullable {
                    callback(
                        s,
                        StructureColumnAction::Update {
                            id: id.clone(),
                            patch: ColumnPatch::Nullable(false),
                        },
                    );
                }
            })
        }
        _ => pk,
    };
    row_el = row_el.child(constraint_cell(
        pk,
        "structView.primaryKey",
        PRIMARY_WIDTH,
        k,
    ));

    if show_unique {
        let unique = Checkbox::new(
            format!("structure-column-unique-{}", column.id),
            column.is_unique,
        )
        .disabled(!vm.can(column, Capability::CreateIndex));
        let unique = match on_action.clone() {
            Some(callback) if vm.can(column, Capability::CreateIndex) => {
                let id = id.clone();
                let checked = !column.is_unique;
                unique.on_toggle(move |s: &mut S| {
                    callback(
                        s,
                        StructureColumnAction::Update {
                            id: id.clone(),
                            patch: ColumnPatch::Unique(checked),
                        },
                    )
                })
            }
            _ => unique,
        };
        row_el = row_el.child(constraint_cell(
            unique,
            "structView.unique",
            UNIQUE_WIDTH,
            k,
        ));
    }

    row_el = row_el.child(text_field::<S>(
        ColumnField::DefaultValue,
        &column.default_value,
        &column.id,
        vm.can(column, Capability::AlterDefault),
        field_extra,
        edits,
        on_action,
        dark,
    ));
    if show_comment {
        row_el = row_el.child(text_field::<S>(
            ColumnField::Comment,
            &column.comment,
            &column.id,
            vm.can(column, Capability::Comment),
            field_extra,
            edits,
            on_action,
            dark,
        ));
    }

    let can_drop = vm.can(column, Capability::DropColumn) || vm.is_new(column);
    let mut remove = rune_kit::IconButton::new(&ICON_TRASH)
        .variant(rune_kit::IconButtonVariant::Ghost)
        .control_size(rune_kit::ControlSize::Mini)
        .label(t("structEditor.deleteColumn"))
        .disabled(!can_drop);
    if let Some(callback) = on_action.clone() {
        if can_drop {
            let id = id.clone();
            remove = remove
                .on_press(move |s: &mut S| callback(s, StructureColumnAction::Remove(id.clone())));
        }
    }
    row_el.child(
        row().w(REMOVE_WIDTH).min_w(REMOVE_WIDTH).center().child(
            remove
                .build(k)
                .key(format!("structure-column-remove-{}", column.id)),
        ),
    )
}

fn constraint_cell(control: Checkbox, label: &str, width: f32, kit: &rune_kit::Kit) -> El {
    row()
        .w(width)
        .min_w(width)
        .center()
        .child(control.build(kit).label(t(label)))
}

#[allow(clippy::too_many_arguments)]
fn text_field<S: 'static>(
    field: ColumnField,
    edit: &TextEdit,
    id: &str,
    enabled: bool,
    field_extra: f32,
    edits: &Option<EditFn<S>>,
    on_action: &Option<ActionFn<S>>,
    dark: bool,
) -> El {
    let field_name = match field {
        ColumnField::Name => "structure-column-name-",
        ColumnField::DataType => "structure-column-type-",
        ColumnField::DefaultValue => "structure-column-default-",
        ColumnField::Comment => "structure-column-comment-",
    };
    let key = format!("{field_name}{id}");
    let id = id.to_owned();
    let label = match field {
        ColumnField::Name => "structView.fieldName",
        ColumnField::DataType => "structView.type",
        ColumnField::DefaultValue => "structView.defaultValue",
        ColumnField::Comment => "structView.comment",
    };
    let palette = crate::ui::theme::colors(dark);
    let mut input = TextField::new(&key, edit)
        .grow()
        .height(28.0)
        .label(t(label))
        .pad_x(12.0)
        .radius(8.0)
        .fill(palette.surface)
        .border(1.0, palette.edge);
    input = match field {
        ColumnField::Name => input.placeholder("column_name"),
        ColumnField::DefaultValue => input.placeholder("NULL"),
        _ => input,
    };
    if enabled {
        if let Some(accessor) = edits.clone() {
            let name_edit = accessor.clone();
            let edit_id = id.clone();
            input = input.on_edit(move |s: &mut S| name_edit(s, &edit_id, field));
            if let Some(callback) = on_action.clone() {
                input = input.on_change(move |s: &mut S, _| {
                    let value = accessor(s, &id, field).text.clone();
                    let patch = match field {
                        ColumnField::Name => ColumnPatch::Name(value),
                        ColumnField::DataType => ColumnPatch::DataType(value),
                        ColumnField::DefaultValue => {
                            ColumnPatch::DefaultValue((!value.is_empty()).then_some(value))
                        }
                        ColumnField::Comment => {
                            ColumnPatch::Comment((!value.is_empty()).then_some(value))
                        }
                    };
                    callback(
                        s,
                        StructureColumnAction::Update {
                            id: id.clone(),
                            patch,
                        },
                    );
                });
            }
        } else {
            input = input.disabled(true);
        }
    } else {
        // React sets disabled={!canRename} etc.; a capability-denied input
        // must not take a caret or mutate the draft.
        input = input.disabled(true);
    }
    let width = match field {
        ColumnField::Name => NAME_WIDTH,
        ColumnField::DataType => TYPE_WIDTH,
        ColumnField::DefaultValue | ColumnField::Comment => VALUE_WIDTH,
    } + field_extra;
    row()
        .w(width)
        .min_w(width)
        .px(8.0)
        .center_y()
        .child(input.build(dark))
}
