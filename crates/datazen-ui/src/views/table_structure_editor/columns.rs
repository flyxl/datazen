use super::{
    EditorMode, StructureEditorAccess, StructureEditorAction, StructureEditorActionFn,
    StructureEditorVm,
};
use crate::structure_editor::StructureColumnDraft;
use crate::views::structure_column_table::{
    self as table, ColumnDraft, ColumnField, ColumnPatch, StructureColumnAction,
};
use rune::{El, TextEdit};
use rune_kit::SortDir;
use std::rc::Rc;

fn edit_buffers(column: &StructureColumnDraft) -> [TextEdit; 4] {
    [
        TextEdit::new(column.name.clone()),
        TextEdit::new(column.data_type.clone()),
        TextEdit::new(column.default_value.clone().unwrap_or_default()),
        TextEdit::new(column.comment.clone().unwrap_or_default()),
    ]
}

fn field_index(field: ColumnField) -> usize {
    match field {
        ColumnField::Name => 0,
        ColumnField::DataType => 1,
        ColumnField::DefaultValue => 2,
        ColumnField::Comment => 3,
    }
}

pub(super) fn build<S: 'static>(
    vm: &StructureEditorVm,
    edit: Option<StructureEditorAccess<S>>,
    on_action: Option<StructureEditorActionFn<S>>,
    dark: bool,
) -> El {
    let caps = vm.caps.as_ref().map(|caps| table::StructureCapabilities {
        create_table: caps.create_table,
        add_column: caps.add_column,
        rename_column: caps.rename_column,
        alter_type: caps.alter_type,
        alter_nullability: caps.alter_nullability,
        alter_default: caps.alter_default,
        alter_primary_key: caps.alter_primary_key,
        create_index: caps.create_index,
        comment: caps.comment,
        drop_column: caps.drop_column,
        reorder_column: caps.reorder_column,
    });
    let columns = vm
        .columns
        .iter()
        .map(|column| {
            let [name, data_type, default_value, comment] = vm
                .column_edits
                .get(&column.id)
                .cloned()
                .unwrap_or_else(|| edit_buffers(column));
            ColumnDraft {
                id: column.id.clone(),
                name,
                data_type,
                nullable: column.nullable,
                is_primary_key: column.is_primary_key,
                is_unique: column.is_unique,
                default_value,
                comment,
            }
        })
        .collect();
    let snapshot = table::StructureColumnTableVm {
        mode: if vm.mode == EditorMode::Create {
            table::EditorMode::Create
        } else {
            table::EditorMode::Alter
        },
        ui_config: table::UiConfig {
            show_comment: caps.as_ref().is_some_and(|caps| caps.comment),
            ..Default::default()
        },
        caps,
        columns,
        original_ids: vm.original_column_ids.clone(),
        sort: vm.column_sort,
        ..Default::default()
    };
    let edit = edit.filter(|_| vm.can_plan() && !vm.executing && !vm.previewing);
    let lens = edit.clone().map(|edit| {
        let lens: table::EditFn<S> = Rc::new(move |state, id, field| {
            let vm = edit(state);
            let Some(column) = vm.columns.iter().find(|column| column.id == id) else {
                return &mut vm.retired_column_edit;
            };
            let edits = vm
                .column_edits
                .entry(id.to_owned())
                .or_insert_with(|| edit_buffers(column));
            &mut edits[field_index(field)]
        });
        lens
    });
    let actions = edit.map(|edit| {
        Rc::new(move |state: &mut S, action| {
            let draft = edit(state);
            let notification = match action {
                StructureColumnAction::Update { id, patch } => {
                    let Some(column) = draft.columns.iter_mut().find(|column| column.id == id)
                    else {
                        return;
                    };
                    match patch {
                        ColumnPatch::Name(value) => column.name = value,
                        ColumnPatch::DataType(value) => column.data_type = value,
                        ColumnPatch::Nullable(value) => column.nullable = value,
                        ColumnPatch::PrimaryKey(value) => column.is_primary_key = value,
                        ColumnPatch::Unique(value) => column.is_unique = value,
                        ColumnPatch::DefaultValue(value) => column.default_value = value,
                        ColumnPatch::Comment(value) => column.comment = value,
                    }
                    StructureEditorAction::UpdateColumn(id)
                }
                StructureColumnAction::Remove(id) => {
                    draft.columns.retain(|column| column.id != id);
                    draft.column_edits.remove(&id);
                    StructureEditorAction::RemoveColumn(id)
                }
                StructureColumnAction::Sort(index) => {
                    let direction = if draft.column_sort == Some((index, SortDir::Ascending)) {
                        SortDir::Descending
                    } else {
                        SortDir::Ascending
                    };
                    draft.column_sort = Some((index, direction));
                    return;
                }
                _ => return,
            };
            draft.preview_plan = None;
            if let Some(callback) = &on_action {
                callback(state, notification);
            }
        }) as table::ActionFn<S>
    });
    table::build(&snapshot, lens, actions, dark)
}
