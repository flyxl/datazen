
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;

pub fn import_file_display_name(path: &str) -> &str {
    for (i, c) in path.char_indices().rev() {
        if c == '/' || c == '\\' {
            return &path[i + 1..];
        }
    }
    path
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasswordPolicy {
    Required,
    Optional,
}

impl PasswordPolicy {
    pub fn from_path(path: &str) -> Self {
        let base = import_file_display_name(path);
        let ext = match base.rfind('.') {
            Some(i) => base[i + 1..].to_ascii_lowercase(),
            None => String::new(),
        };
        if ext == "datazenconnection" || ext == "datazenconnections" || ext == "tableplusconnection"
        {
            PasswordPolicy::Required
        } else {
            PasswordPolicy::Optional
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowseKind {
    Folder,
    File,
}

#[derive(Clone, Debug)]
pub struct ImportVm {
    pub password: TextEdit,
    pub data_path: TextEdit,
    pub path_found: bool,
    pub app_import: bool,
    pub busy: bool,
    pub submitting: bool,
    pub local_error: String,
    pub selected_file: Option<String>,
    pub password_required: bool,
    pub inline: bool,
}

impl Default for ImportVm {
    fn default() -> Self {
        ImportVm {
            password: TextEdit::new(String::new()),
            data_path: TextEdit::new(String::new()),
            path_found: false,
            app_import: true,
            busy: false,
            submitting: false,
            local_error: String::new(),
            selected_file: None,
            password_required: false,
            inline: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportAction {
    BrowsePath(BrowseKind),
    PickImportFile,
}

type VmFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut ImportVm + 'static>;
type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;
type ActionFn<S> = Rc<dyn Fn(&mut S, ImportAction, &mut Tx) + 'static>;

fn field_edit<S: 'static>(
    vm: Option<&VmFn<S>>,
    pick: for<'a> fn(&'a mut ImportVm) -> &'a mut TextEdit,
) -> Option<EditFn<S>> {
    vm.map(|vm| {
        let vm = vm.clone();
        Rc::new(rune::edit_access(move |s: &mut S| pick(vm(s)))) as EditFn<S>
    })
}

fn secondary_button<S: 'static>(
    key: &str,
    label: String,
    disabled: bool,
    on_action: &Option<ActionFn<S>>,
    a: ImportAction,
    k: &rune_kit::Kit,
) -> El {
    let disabled = disabled || on_action.is_none();
    let button = button::extra_large(label, ButtonVariant::Outline).disabled(disabled);
    let Some(on_action) = on_action.clone().filter(|_| !disabled) else {
        return button.build_keyed(k, key);
    };
    let activate = move |state: &mut S, tx: &mut Tx| on_action(state, a.clone(), tx);
    button::activated(button, k, key, activate)
}

pub struct ConnectionImportFields<S: 'static> {
    vm: ImportVm,
    on_vm: Option<VmFn<S>>,
    fields: Option<(EditFn<S>, EditFn<S>)>,
    on_action: Option<ActionFn<S>>,
}

impl<S: 'static> ConnectionImportFields<S> {
    pub fn new(vm: ImportVm) -> Self {
        ConnectionImportFields {
            vm,
            on_vm: None,
            fields: None,
            on_action: None,
        }
    }

    pub fn on_vm(mut self, f: impl for<'b> Fn(&'b mut S) -> &'b mut ImportVm + 'static) -> Self {
        self.on_vm = Some(Rc::new(f));
        self
    }

    crate::ui::tx_callbacks! {
        on_action(value: ImportAction)
        pub(crate) on_action_tx;
    }

    pub(crate) fn on_fields(mut self, path: EditFn<S>, password: EditFn<S>) -> Self {
        self.fields = Some((path, password));
        self
    }

    pub fn build(self, dark: bool) -> El {
        let ConnectionImportFields {
            vm,
            on_vm,
            fields,
            on_action,
        } = self;
        let k = kit(dark);
        let field_gap = if vm.inline { 10.0 } else { 4.0 };
        let label_font = typography::SMALL_MEDIUM;
        let (data_edit, password_edit) = match fields {
            Some((data, password)) => (Some(data), Some(password)),
            None => (
                field_edit(on_vm.as_ref(), |vm| &mut vm.data_path),
                field_edit(on_vm.as_ref(), |vm| &mut vm.password),
            ),
        };

        let mut root = layout::flexible_stack("connection-import-fields", 16.0);

        root.push_if(!vm.app_import, || {
            k.faint_text(
                t("connShare.importFormatsHint"),
                TextStyle::new(12.0, 400.0).lh(19.5),
            )
            .key("import-formats-hint")
            .min_w(0.0)
            .wrap()
        });

        if vm.app_import {
            let hint = if vm.path_found {
                t("connShare.dataPathFoundHint")
            } else {
                t("connShare.dataPathMissingHint")
            };
            let mut block = layout::full_column("import-data-path-block").gap(field_gap);
            block = block.child(
                typography::caption(k, hint)
                    .key("import-data-path-hint")
                    .min_w(0.0)
                    .wrap(),
            );
            block = block.child(
                k.muted_text(t("connShare.dataPath"), label_font)
                    .key("import-data-path-label"),
            );

            let mut path_field = TextField::standard("import-data-path", &vm.data_path)
                .height(40.0)
                .pad_x(4.0)
                .placeholder(t("connShare.dataPathPlaceholder"));
            if vm.busy {
                path_field = path_field.disabled(true);
            } else {
                match data_edit.as_ref() {
                    Some(edit) => {
                        let edit = edit.clone();
                        path_field =
                            path_field.on_edit(rune::edit_access(move |s: &mut S| edit(s)));
                    }
                    None => path_field = path_field.disabled(true),
                }
            }
            block = block.child(path_field.build(dark));

            let buttons = layout::full_row("import-browse-row")
                .gap(8.0)
                .flex_wrap()
                .child(secondary_button(
                    "import-browse-folder",
                    t("connShare.browseFolder").to_owned(),
                    vm.busy,
                    &on_action,
                    ImportAction::BrowsePath(BrowseKind::Folder),
                    k,
                ))
                .child(secondary_button(
                    "import-browse-file",
                    t("connShare.browseFile").to_owned(),
                    vm.busy,
                    &on_action,
                    ImportAction::BrowsePath(BrowseKind::File),
                    k,
                ));
            root = root.child(block).child(buttons);
        }

        if !vm.app_import {
            if let Some(path) = &vm.selected_file {
                let mut block = layout::full_column("import-selected-file-block").gap(field_gap);
                block = block.child(
                    k.muted_text(t("connShare.selectedImportFile"), label_font)
                        .key("import-selected-file-label"),
                );
                block = block.child(
                    layout::flexible_row("import-selected-file-row")
                        .items_center()
                        .gap(8.0)
                        .flex_wrap()
                        .child(
                            text(import_file_display_name(path))
                                .key("import-selected-file")
                                .help(import_file_display_name(path))
                                .font(typography::BODY)
                                .color(k.c.text_base)
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(secondary_button(
                            "import-change-file",
                            t("connShare.changeImportFile").to_owned(),
                            vm.submitting,
                            &on_action,
                            ImportAction::PickImportFile,
                            k,
                        )),
                );
                root = root.child(block);
            }
        }

        if vm.app_import || vm.selected_file.is_some() {
            let mut label = layout::aligned_row("import-password-label", 4.0)
                .child(k.muted_text(t("connShare.password"), label_font));
            label.push_if(!vm.password_required, || {
                typography::faint_caption(k, format!("({})", t("connShare.passwordOptional")))
                    .key("import-password-optional")
            });
            let mut pf = TextField::standard("import-password-input", &vm.password)
                .height(40.0)
                .pad_x(4.0)
                .secure()
                .placeholder(t("connShare.passwordImportPlaceholder"));
            if vm.submitting {
                pf = pf.disabled(true);
            } else {
                match password_edit.as_ref() {
                    Some(edit) => {
                        let edit = edit.clone();
                        pf = pf.on_edit(rune::edit_access(move |s: &mut S| edit(s)));
                    }
                    None => pf = pf.disabled(true),
                }
            }
            root = root.child(
                layout::stack("import-password-block", field_gap)
                    .child(label)
                    .child(pf.build(dark)),
            );
        }

        if !vm.local_error.is_empty() {
            root = root.child(
                col()
                    .key("connection-import-error")
                    .role("alert")
                    .fit_width()
                    .radius(k.radius.md)
                    .fill(k.alpha(k.c.danger.fg, 0.10))
                    .border(1.0, k.alpha(k.c.danger.fg, 0.20))
                    .padding(8.0)
                    .child(
                        typography::error_caption(k, vm.local_error.clone())
                            .key("connection-import-error-text")
                            .min_w(0.0)
                            .wrap(),
                    ),
            );
        }

        root
    }
}
