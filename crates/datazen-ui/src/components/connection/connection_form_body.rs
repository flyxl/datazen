
use crate::ui::prelude::*;
use std::rc::Rc;

use rune::TextEdit;

use super::connection_defaults::{DEFAULT_ENGINE, DEFAULT_FORM};
use crate::components::connection::connection_advanced_settings::{
    AdvancedAction, AdvancedSettingsVm, ConnectionAdvancedSettings,
};
use crate::components::connection::file_connection_fields::{
    FileConnectionFields, FileFieldsAction, FileFieldsState,
};
use crate::components::connection::standard_connection_fields::{
    StandardConnectionFields, StandardFieldsValue,
};
use crate::ui::bind_action as press;
use crate::ui::copyable::CopyableError;
use crate::ui::label::Label;
use crate::ui::toggle::Checkbox;

crate::state_macros::named_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum FormVariant {
        File => "file",
        Index => "index",
        Standard => "standard",
    }
    pub fn value;
}

impl FormVariant {
    pub fn from_value(value: &str) -> Self {
        match value {
            "file" => FormVariant::File,
            "index" => FormVariant::Index,
            _ => FormVariant::Standard,
        }
    }
}

pub const DEFAULT_DB_TYPES: [(&str, &str); 5] = [
    (DEFAULT_ENGINE, "PostgreSQL"),
    ("mysql", "MySQL"),
    ("sqlite", "SQLite"),
    ("redis", "Redis"),
    ("mongodb", "MongoDB"),
];

#[derive(Clone, Debug)]
pub struct FormBodyVm {
    pub name: TextEdit,
    pub form_variant: FormVariant,
    pub is_window: bool,
    pub database_type: String,
    pub host: TextEdit,
    pub port: TextEdit,
    pub database: TextEdit,
    pub username: TextEdit,
    pub password: TextEdit,
    pub has_username: bool,
    pub host_error: String,
    pub port_error: String,
    pub database_error: String,
    pub is_editing: bool,
    pub supports_clear_credentials: bool,
    pub clear_stored_credentials: bool,
    pub test_ok: String,
    pub test_err: String,
    pub advanced: AdvancedSettingsVm,
    pub file_fields: FileFieldsState,
}

impl Default for FormBodyVm {
    fn default() -> Self {
        FormBodyVm {
            name: TextEdit::new(String::new()),
            form_variant: FormVariant::Standard,
            is_window: false,
            database_type: DEFAULT_ENGINE.to_owned(),
            host: TextEdit::new(DEFAULT_FORM.default_host),
            port: TextEdit::new(DEFAULT_FORM.default_port.to_string()),
            database: TextEdit::new(DEFAULT_FORM.default_database),
            username: TextEdit::new(DEFAULT_FORM.default_user),
            password: TextEdit::new(String::new()),
            has_username: true,
            host_error: String::new(),
            port_error: String::new(),
            database_error: String::new(),
            is_editing: false,
            supports_clear_credentials: false,
            clear_stored_credentials: false,
            test_ok: String::new(),
            test_err: String::new(),
            advanced: AdvancedSettingsVm::default(),
            file_fields: FileFieldsState::default(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FormAction {
    DatabaseType(String),
    ClearStoredCredentials(bool),
    Advanced(AdvancedAction),
}

type VmFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut FormBodyVm + 'static>;
type EditFn<S> = Rc<dyn for<'b> Fn(&'b mut S) -> &'b mut TextEdit + 'static>;
type ActionFn<S> = Rc<dyn Fn(&mut S, FormAction) + 'static>;

fn field_edit<S: 'static>(
    vm: Option<&VmFn<S>>,
    pick: for<'a> fn(&'a mut FormBodyVm) -> &'a mut TextEdit,
) -> Option<EditFn<S>> {
    vm.map(|vm| {
        let vm = vm.clone();
        Rc::new(rune::edit_access(move |s: &mut S| pick(vm(s)))) as EditFn<S>
    })
}

fn input_field<S: 'static>(
    key: &str,
    value: &TextEdit,
    edit: Option<&EditFn<S>>,
    placeholder: Option<&str>,
    error: bool,
    secure: bool,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut field = TextField::standard(key, value)
        .height(32.0)
        .pad_x(10.0)
        .invalid(error, k.c.danger.border);
    if let Some(ph) = placeholder {
        field = field.placeholder(ph);
    }
    if secure {
        field = field.secure();
    }
    match edit {
        Some(edit) => {
            let edit = edit.clone();
            field = field.on_edit(rune::edit_access(move |s: &mut S| edit(s)));
        }
        None => field = field.disabled(true),
    }
    field.build(dark)
}

fn field_block(
    key: &str,
    label: &str,
    required: bool,
    field: El,
    error: Option<(&str, &str)>,
    dark: bool,
) -> El {
    let k = kit(dark);
    let mut block = col()
        .key(format!("{key}-block"))
        .grow(1.0)
        .min_w(210.0)
        .gap(4.0)
        .child(
            Label::new(format!("{key}-label"), label)
                .required(required)
                .build(dark),
        )
        .child(field);
    if let Some((error_key, message)) = error {
        block = block.child(
            crate::ui::typography::error_caption(k, message)
                .key(error_key)
                .min_w(0.0)
                .wrap(),
        );
    }
    block
}

pub struct ConnectionFormBody<'a, S: 'static> {
    vm: &'a FormBodyVm,
    is_window: bool,
    onboarding_width: Option<f32>,
    on_vm: Option<VmFn<S>>,
    on_action: Option<ActionFn<S>>,
    on_file_fields: Option<Rc<dyn Fn(&mut S, FileFieldsAction) + 'static>>,
}

impl<'a, S: 'static> ConnectionFormBody<'a, S> {
    pub fn new(vm: &'a FormBodyVm) -> Self {
        ConnectionFormBody {
            vm,
            is_window: vm.is_window,
            onboarding_width: None,
            on_vm: None,
            on_action: None,
            on_file_fields: None,
        }
    }

    crate::ui::setters! {
        pub(crate) onboarding_width: Option<f32>;
        pub(crate) is_window: bool;
    }

    crate::ui::callbacks! {
        on_vm<'b>(&'b mut S) -> &'b mut FormBodyVm;
        on_action(&mut S, FormAction);
        on_file_fields(&mut S, FileFieldsAction);
    }

    pub fn build(self, dark: bool, layer: &mut Vec<El>) -> El {
        let ConnectionFormBody {
            vm,
            is_window,
            onboarding_width,
            on_vm,
            on_action,
            on_file_fields,
        } = self;
        let k = kit(dark);
        let name_edit = field_edit(on_vm.as_ref(), |vm| &mut vm.name);
        let host_edit = field_edit(on_vm.as_ref(), |vm| &mut vm.host);
        let port_edit = field_edit(on_vm.as_ref(), |vm| &mut vm.port);
        let database_edit = field_edit(on_vm.as_ref(), |vm| &mut vm.database);
        let username_edit = field_edit(on_vm.as_ref(), |vm| &mut vm.username);
        let password_edit = field_edit(on_vm.as_ref(), |vm| &mut vm.password);

        let name_field = input_field(
            "new-conn-name",
            &vm.name,
            name_edit.as_ref(),
            Some(t("newConn.namePlaceholder")),
            false,
            false,
            dark,
        );
        let mut grid = layout::stack("connection-form-body-grid", 12.0);

        grid = grid.child(
            layout::full_column("new-conn-name-block")
                .gap(if onboarding_width.is_some() { 2.0 } else { 4.0 })
                .child(
                    Label::new("new-conn-name-label", t("newConn.connName"))
                        .required(true)
                        .build(dark),
                )
                .child(if onboarding_width.is_some() {
                    name_field.h(40.0)
                } else {
                    name_field
                }),
        );

        let host_placeholder = if is_window {
            "prod-db.example.com"
        } else {
            "127.0.0.1"
        };
        let database_placeholder = if is_window {
            Some("myapp_production")
        } else {
            None
        };
        let standard_value = StandardFieldsValue {
            host: &vm.host,
            port: &vm.port,
            database: &vm.database,
            username: &vm.username,
            password: &vm.password,
            host_error: &vm.host_error,
            port_error: &vm.port_error,
            database_error: &vm.database_error,
            has_username: vm.has_username,
        };
        let mut fields = layout::full_row("new-conn-fields-row")
            .gap(12.0)
            .flex_wrap();
        match vm.form_variant {
            FormVariant::File => {
                let mut file_fields = FileConnectionFields::<S>::new(
                    &vm.file_fields,
                    &vm.database,
                    &vm.database_error,
                );
                if let Some(edit) = database_edit.as_ref() {
                    let edit = edit.clone();
                    file_fields = file_fields.database_edit(move |s: &mut S| edit(s));
                }
                let filter_edit =
                    field_edit(on_vm.as_ref(), |vm| &mut vm.file_fields.package_filter);
                if let Some(edit) = filter_edit {
                    file_fields = file_fields.filter_edit(move |s: &mut S| edit(s));
                }
                if let Some(handler) = on_file_fields.as_ref() {
                    let handler = handler.clone();
                    file_fields =
                        file_fields.on_action(move |s: &mut S, action| handler(s, action));
                }
                fields = fields.child(file_fields.build(dark, layer));
            }
            FormVariant::Index => {
                let standard = StandardConnectionFields::new(
                    standard_value.clone(),
                    host_edit.clone(),
                    port_edit.clone(),
                    None,
                    username_edit.clone(),
                    password_edit.clone(),
                )
                .database_field(Some(index_field(
                    database_edit.as_ref(),
                    &vm.database,
                    dark,
                )))
                .onboarding_width(onboarding_width)
                .host_placeholder(host_placeholder)
                .database_placeholder(database_placeholder)
                .build(dark);
                for block in standard {
                    fields = fields.child(block);
                }
            }
            FormVariant::Standard => {
                let standard = StandardConnectionFields::new(
                    standard_value.clone(),
                    host_edit.clone(),
                    port_edit.clone(),
                    database_edit.clone(),
                    username_edit.clone(),
                    password_edit.clone(),
                )
                .onboarding_width(onboarding_width)
                .host_placeholder(host_placeholder)
                .database_placeholder(database_placeholder)
                .build(dark);
                for block in standard {
                    fields = fields.child(block);
                }
            }
        }
        grid = grid.child(fields);

        let mut root = layout::flexible_stack("connection-form-body", 12.0).child(grid);

        if vm.is_editing && vm.supports_clear_credentials {
            root = root.child(
                Checkbox::new(
                    "new-conn-clear-stored-credentials",
                    vm.clear_stored_credentials,
                )
                .label(t("newConn.clearStoredCredentials"))
                .description(t("newConn.clearStoredCredentialsHint"))
                .on_toggle(press(
                    &on_action,
                    FormAction::ClearStoredCredentials(!vm.clear_stored_credentials),
                ))
                .build(k),
            );
        }

        let mut advanced_layer: Vec<El> = Vec::new();
        let advanced_action = on_action.clone();
        let advanced = ConnectionAdvancedSettings::<S>::new(&vm.advanced)
            .on_action(move |s: &mut S, a| {
                if let Some(cb) = &advanced_action {
                    cb(s, FormAction::Advanced(a));
                }
            })
            .build(k, &mut advanced_layer);
        root = root.child(advanced);
        layer.extend(advanced_layer);

        let mut result = layout::flexible_stack("new-conn-test-result", 8.0);
        if !vm.test_ok.is_empty() {
            let message = format!("{}{}", t("newConn.testSuccess"), vm.test_ok);
            result = result.child(
                col()
                    .key("new-conn-test-ok")
                    .role("status")
                    .fit_width()
                    .radius(k.radius.md)
                    .fill(k.alpha(k.c.success.fg, 0.10))
                    .border(1.0, k.alpha(k.c.success.fg, 0.20))
                    .padding(12.0)
                    .child(
                        k.success_text(message, k.ty.text_xsmall)
                            .key("new-conn-test-ok-text")
                            .min_w(0.0)
                            .wrap(),
                    ),
            );
        }
        result.push_if(!vm.test_err.is_empty(), || {
            CopyableError::new("new-conn-test-error", vm.test_err.clone())
                .copy_button(true)
                .build::<S>(k)
        });
        root.child(result)
    }
}

fn index_field<S: 'static>(edit: Option<&EditFn<S>>, value: &TextEdit, dark: bool) -> El {
    field_block(
        "new-conn-database-index",
        t("newConn.databaseIndex"),
        false,
        input_field(
            "new-conn-database-index",
            value,
            edit,
            Some("0"),
            false,
            false,
            dark,
        ),
        None,
        dark,
    )
}
