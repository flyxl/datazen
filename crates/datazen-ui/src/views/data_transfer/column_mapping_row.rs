

use std::rc::Rc;

use crate::ui::prelude::*;
use rune::TextEdit;

use crate::ui::select::Select;
use crate::ui::toggle::Checkbox;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransferColumnMapping {
    pub source_column: String,
    pub target_column: String,
    pub skip: bool,
    pub target_native_type: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ColumnMappingPatch {
    pub target_column: Option<String>,
    pub skip: Option<bool>,
    pub target_native_type: Option<Option<String>>,
}

impl ColumnMappingPatch {
    pub fn apply_to(&self, row: &mut TransferColumnMapping) {
        if let Some(target_column) = &self.target_column {
            row.target_column = target_column.clone();
        }
        if let Some(skip) = self.skip {
            row.skip = skip;
        }
        if let Some(target_native_type) = &self.target_native_type {
            row.target_native_type = target_native_type.clone();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetOption {
    pub value: String,
    pub label: String,
}

impl TargetOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

pub fn target_options(
    target_columns: &[String],
    current: &str,
    pick_label: &str,
) -> Vec<TargetOption> {
    let mut options: Vec<TargetOption> = target_columns
        .iter()
        .map(|col| TargetOption::new(col.clone(), col.clone()))
        .collect();
    if !current.is_empty() && !target_columns.iter().any(|col| col == current) {
        options.insert(0, TargetOption::new(current, current));
    }
    if !options.iter().any(|o| o.value.is_empty()) {
        options.insert(0, TargetOption::new(String::new(), pick_label));
    }
    options
}

pub fn is_unmapped(row: &TransferColumnMapping) -> bool {
    !row.skip && row.target_column.trim().is_empty()
}

crate::state_macros::state_with_defaults! {
    #[derive(Clone, Debug)]
    pub struct ColumnMappingRowVm {
        pub row: TransferColumnMapping = TransferColumnMapping::default(),
        pub create_new: bool,
        pub show_target_type: bool,
        pub source_type: Option<String>,
        pub suggested_target_type: Option<String>,
        pub type_text_updates_live: bool,
        pub target_options: Vec<TargetOption>,
        pub target_select_open: bool,
        pub disabled: bool,
    }
}

type Change<S> = Rc<dyn Fn(&mut S, ColumnMappingPatch)>;
type EditFn<S> = Rc<dyn for<'a> Fn(&'a mut S) -> &'a mut TextEdit>;
type Action<S> = Rc<dyn Fn(&mut S)>;

pub struct ColumnMappingRow<'a, S: 'static> {
    key: String,
    vm: ColumnMappingRowVm,
    dark: bool,
    target_column_edit: Option<&'a TextEdit>,
    target_native_type_edit: Option<&'a TextEdit>,
    on_change: Option<Change<S>>,
    on_target_column_edit: Option<EditFn<S>>,
    on_target_native_type_edit: Option<EditFn<S>>,
    on_toggle_select: Option<Action<S>>,
    on_close_select: Option<Action<S>>,
}

impl<'a, S: 'static> ColumnMappingRow<'a, S> {
    pub fn new(key: impl Into<String>, vm: ColumnMappingRowVm) -> Self {
        Self {
            key: key.into(),
            vm,
            dark: true,
            target_column_edit: None,
            target_native_type_edit: None,
            on_change: None,
            on_target_column_edit: None,
            on_target_native_type_edit: None,
            on_toggle_select: None,
            on_close_select: None,
        }
    }

    crate::ui::callbacks! {
        on_change(&mut S, ColumnMappingPatch);
        on_toggle_select(&mut S);
        on_close_select(&mut S);
    }

    crate::ui::setters! {
        pub target_column_edit: &'a TextEdit => Some;
        pub target_native_type_edit: &'a TextEdit => Some;
    }

    pub fn on_target_column_edit(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        let f: EditFn<S> = Rc::new(f);
        self.on_target_column_edit = Some(f);
        self
    }

    pub fn on_target_native_type_edit(
        mut self,
        f: impl for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static,
    ) -> Self {
        let f: EditFn<S> = Rc::new(f);
        self.on_target_native_type_edit = Some(f);
        self
    }

    pub fn build(self, dark: bool) -> El {
        let (root, layer) = self.build_inner(dark);
        rune_kit::root(root, layer)
    }

    pub fn build_inner(mut self, dark: bool) -> (El, Vec<El>) {
        self.dark = dark;
        let k = kit(dark);
        let vm = &self.vm;
        let source = vm.row.source_column.clone();
        let key = self.key.clone();
        let mut layer = Vec::new();

        let mut root = crate::ui::layout::control_group(key.clone(), 12.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
            .px(12.0)
            .py(6.0)
            .fit_width();
        if is_unmapped(&vm.row) {
            root = root.fill(k.alpha(k.c.warning.fg, 0.05));
        }

        root = root.child(
            crate::ui::typography::code(k, source.clone())
                .key(format!("{key}-source"))
                .truncate()
                .flex_width(),
        );

        if vm.show_target_type {
            let mut cell = text(vm.source_type.clone().unwrap_or_else(|| "—".to_owned()))
                .key(format!("{key}-source-type"))
                .font(TextStyle {
                    size: 11.0,
                    ..k.ty.mono
                })
                .color(k.c.text_muted)
                .truncate()
                .w(112.0);
            if let Some(source_type) = &vm.source_type {
                cell = cell.help(source_type.clone());
            }
            root = root.child(cell);
        }

        root = root.child(self.build_target_cell(k, &key, &source, &mut layer));
        root.push_if(vm.show_target_type, || {
            self.build_target_type_cell(k, &key, &source)
        });

        let skip = vm.row.skip;
        let disabled = vm.disabled;
        let change = self.on_change.clone().unwrap_or_else(|| Rc::new(|_, _| {}));
        let mut skip_cell = row().key(format!("{key}-skip-cell")).w(64.0).center();
        let mut checkbox =
            Checkbox::new(format!("data-transfer-skip-{source}"), skip).disabled(disabled);
        checkbox = checkbox.on_toggle(move |s: &mut S| {
            if disabled {
                return;
            }
            change(
                s,
                ColumnMappingPatch {
                    skip: Some(!skip),
                    ..ColumnMappingPatch::default()
                },
            );
        });
        skip_cell = skip_cell.child(checkbox.build(k));
        root = root.child(skip_cell);

        (root, layer)
    }

    fn build_target_cell(
        &self,
        k: &'static Kit,
        key: &str,
        source: &str,
        layer: &mut Vec<El>,
    ) -> El {
        let mut cell = col().key(format!("{key}-target")).flex_width();
        if self.vm.create_new {
            cell = cell.child(self.build_target_input(k, source));
        } else {
            cell = cell.child(self.build_target_select(k, source, layer));
        }
        cell
    }

    fn build_target_input(&self, k: &'static Kit, source: &str) -> El {
        let Some(edit) = self.target_column_edit else {
            debug_assert!(
                false,
                "a create-new target input needs target_column_edit + on_target_column_edit"
            );
            return text(self.vm.row.target_column.clone())
                .key(format!("data-transfer-target-col-{source}"))
                .font(TextStyle {
                    size: 13.0,
                    ..k.ty.mono
                })
                .truncate();
        };
        self.build_text_input(
            format!("data-transfer-target-col-{source}"),
            edit,
            self.on_target_column_edit.clone(),
            None,
            TextStyle {
                size: 13.0,
                ..k.ty.mono
            },
            true,
        )
    }

    fn build_target_select(&self, k: &'static Kit, source: &str, layer: &mut Vec<El>) -> El {
        let vm = &self.vm;
        let mut select = Select::from_pairs(
            format!("data-transfer-target-select-{source}-field"),
            vm.target_options.iter().map(|o| (&o.value, &o.label)),
        )
        .selected_or(&vm.row.target_column, None)
        .placeholder(t("transfer.mapping.pickTargetColumn"))
        .label(t("transfer.mapping.targetColumn"))
        .disabled(vm.disabled)
        .open(vm.target_select_open);
        let toggle = self
            .on_toggle_select
            .clone()
            .unwrap_or_else(|| Rc::new(|_: &mut S| {}));
        select = select.on_toggle(move |s: &mut S| toggle(s));
        let close = self
            .on_close_select
            .clone()
            .unwrap_or_else(|| Rc::new(|_: &mut S| {}));
        select = select.on_close(move |s: &mut S| close(s));
        let disabled = vm.disabled;
        let change = self.on_change.clone().unwrap_or_else(|| Rc::new(|_, _| {}));
        select = select.on_choose(move |s: &mut S, value: &str, _tx: &mut Tx| {
            if disabled {
                return;
            }
            change(
                s,
                ColumnMappingPatch {
                    target_column: Some(value.to_owned()),
                    skip: Some(value.trim().is_empty()),
                    ..ColumnMappingPatch::default()
                },
            );
        });
        crate::ui::layout::split_column(format!("data-transfer-target-select-{source}"))
            .child(select.build(k, layer).h(37.0))
    }

    fn build_target_type_cell(&self, k: &'static Kit, key: &str, source: &str) -> El {
        let mut cell = col().key(format!("{key}-target-type")).w(144.0);
        let Some(edit) = self.target_native_type_edit else {
            debug_assert!(
                false,
                "a target-type input needs target_native_type_edit + on_target_native_type_edit"
            );
            return cell.child(
                text(self.vm.row.target_native_type.clone().unwrap_or_default())
                    .key(format!("data-transfer-target-type-{source}"))
                    .font(TextStyle {
                        size: 11.0,
                        ..k.ty.mono
                    })
                    .truncate(),
            );
        };
        let field = self.build_text_input(
            format!("data-transfer-target-type-{source}"),
            edit,
            self.on_target_native_type_edit.clone(),
            self.vm
                .suggested_target_type
                .as_deref()
                .or(Some("VARCHAR(255)")),
            TextStyle {
                size: 11.0,
                ..k.ty.mono
            },
            false,
        );
        cell = cell.child(field);
        cell
    }

    fn build_text_input(
        &self,
        key: String,
        edit: &TextEdit,
        on_edit: Option<EditFn<S>>,
        placeholder: Option<&str>,
        style: TextStyle,
        is_target_column: bool,
    ) -> El {
        let disabled = self.vm.disabled;
        let change = self.on_change.clone().unwrap_or_else(|| Rc::new(|_, _| {}));
        let mut field = TextField::standard(key, edit)
            .text_style(style)
            .height(40.0)
            .pad_x(10.0)
            .disabled(disabled);
        if let Some(placeholder) = placeholder {
            field = field.placeholder(placeholder.to_owned());
        }
        if let Some(edit_fn) = on_edit.clone() {
            field = field.on_edit(move |s: &mut S| edit_fn(s));
        }
        if let Some(edit_fn) = on_edit {
            let commit = move |s: &mut S, _tx: &mut Tx| {
                if disabled {
                    return;
                }
                let value = edit_fn(s).display().0.to_string();
                if is_target_column {
                    change(
                        s,
                        ColumnMappingPatch {
                            target_column: Some(value.clone()),
                            skip: Some(value.trim().is_empty()),
                            ..ColumnMappingPatch::default()
                        },
                    );
                } else {
                    change(
                        s,
                        ColumnMappingPatch {
                            target_native_type: Some(if value.trim().is_empty() {
                                None
                            } else {
                                Some(value)
                            }),
                            ..ColumnMappingPatch::default()
                        },
                    );
                }
            };
            field = if self.vm.type_text_updates_live {
                field.on_change(commit)
            } else {
                field.on_submit(commit)
            };
        }
        field.build(self.dark)
    }
}
