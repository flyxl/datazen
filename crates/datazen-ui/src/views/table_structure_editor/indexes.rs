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
    let mut caps = vm.caps.clone();
    let editable = edit.is_some() && !vm.executing && !vm.previewing;
    if let Some(caps) = &mut caps {
        caps.create_index &= editable;
        // Removing a draft does not drop an existing database index.
        caps.drop_index = caps.create_index;
    }
    let snapshot = StructureIndexTableVm {
        caps,
        index_methods: vm
            .caps
            .as_ref()
            .map(|caps| caps.index_methods.clone())
            .unwrap_or_default(),
        column_names: vm
            .valid_columns()
            .iter()
            .map(|column| column.name.trim().to_owned())
            .collect(),
        table_name: vm.table_name.clone(),
        indexes: vm.indexes.clone(),
        name_edits: vm
            .indexes
            .iter()
            .map(|index| {
                vm.index_name_edits
                    .get(&index.id)
                    .cloned()
                    .unwrap_or_else(|| TextEdit::new(index.name.clone()))
            })
            .collect(),
        sort: vm.index_sort,
        selected: None,
        open_method_for: vm.index_method_picker.clone(),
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
    let previous = table::suggested_index_name(&vm.table_name, &index.columns);
    if index.name.trim().is_empty() || index.name == previous {
        index.name = table::suggested_index_name(&vm.table_name, &columns);
        vm.index_name_edits.remove(id);
    }
    index.columns = columns;
}
