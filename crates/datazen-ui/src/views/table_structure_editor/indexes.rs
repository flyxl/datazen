use super::{StructureEditorAccess, StructureEditorVm};
use crate::views::structure_index_table::{
    self as table, IndexPatch, StructureIndexAction, StructureIndexTableVm,
};
use rune::{El, TextEdit};
use rune_kit::SortDir;
use std::rc::Rc;

pub(super) fn build<S: 'static>(
    vm: &StructureEditorVm,
    edit: Option<StructureEditorAccess<S>>,
    dark: bool,
) -> El {
    let editable = edit.is_some() && !vm.executing && !vm.previewing;
    let snapshot = StructureIndexTableVm {
        caps: vm.caps.as_ref(),
        draft_editable: Some(editable),
        column_names: vm
            .columns
            .iter()
            .map(|column| column.name.trim())
            .filter(|name| !name.is_empty())
            .collect(),
        table_name: &vm.table_name,
        indexes: &vm.indexes,
        name_edits: Some(&vm.index_name_edits),
        sort: vm.index_sort,
        open_method_for: vm.index_method_picker.as_deref(),
    };
    let edits = edit.clone().map(|edit| {
        let lens: table::NameEdit<S> = Rc::new(move |state, id| {
            let vm = edit(state);
            let Some(index) = vm.indexes.iter().find(|index| index.id == id) else {
                return &mut vm.retired_index_edit;
            };
            vm.index_name_edits
                .entry(id.to_owned())
                .or_insert_with(|| TextEdit::new(index.name.clone()))
        });
        lens
    });
    let action = edit.map(|edit| {
        let action: table::StructureIndexActionFn<S> = Rc::new(move |state, action| {
            let vm = edit(state);
            if vm.executing || vm.previewing {
                return;
            }
            match action {
                StructureIndexAction::Update { id, patch } => {
                    let Some(index) = vm.indexes.iter_mut().find(|index| index.id == id) else {
                        return;
                    };
                    match patch {
                        IndexPatch::Name(name) => index.name = name,
                        IndexPatch::Columns(columns) => {
                            rename_suggested_index(vm, &id, columns);
                        }
                        IndexPatch::IsUnique(unique) => index.is_unique = unique,
                        IndexPatch::IndexType(method) => {
                            index.index_type = Some(method);
                            vm.index_method_picker = None;
                        }
                    }
                }
                StructureIndexAction::AddColumn { id, column } => {
                    let Some(index) = vm.indexes.iter().find(|index| index.id == id) else {
                        return;
                    };
                    if index.columns.contains(&column) {
                        return;
                    }
                    let mut columns = index.columns.clone();
                    columns.push(column);
                    rename_suggested_index(vm, &id, columns);
                }
                StructureIndexAction::Remove(id) => {
                    vm.indexes.retain(|index| index.id != id);
                    vm.index_name_edits.remove(&id);
                    vm.index_method_picker = None;
                }
                StructureIndexAction::Sort(index) => {
                    let direction = if vm.index_sort == Some((index, SortDir::Ascending)) {
                        SortDir::Descending
                    } else {
                        SortDir::Ascending
                    };
                    vm.index_sort = Some((index, direction));
                    return;
                }
                StructureIndexAction::ToggleMethod(id) => {
                    vm.index_method_picker =
                        (vm.index_method_picker.as_ref() != Some(&id)).then_some(id);
                    return;
                }
                StructureIndexAction::Select(_) => return,
            }
            vm.preview_plan = None;
        });
        action
    });
    table::build_with_name_edits(&snapshot, &action, edits, dark)
}

fn rename_suggested_index(vm: &mut StructureEditorVm, id: &str, columns: Vec<String>) {
    let Some(index) = vm.indexes.iter_mut().find(|index| index.id == id) else {
        return;
    };
    if table::update_index_columns(&vm.table_name, index, columns) {
        vm.index_name_edits.remove(id);
    }
}
