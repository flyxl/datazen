//! Native driver-command dialogs for creating databases and schemas.

use crate::{
    components::admin::{
        AdminCreateDialog, AdminCreateDialogConfig, AdminCreateDialogState, AdminSchemaField,
    },
    i18n::t,
    state_def::AppState,
};
use datazen_ui_api::NativeQueryToolTarget;
use rune::{El, Tx};
use std::{sync::mpsc::TryRecvError, time::Duration};

pub(crate) const CREATE_DATABASE: &str = "create_database";
pub(crate) const CREATE_SCHEMA: &str = "create_schema";
pub(crate) const CREATE_USER: &str = "create_user";
pub(crate) const GRANT_PRIVILEGES: &str = "grant_privileges";

pub(crate) struct AdminCreate {
    pub(crate) dialog: AdminCreateDialogState,
    target: Option<NativeQueryToolTarget>,
    command: String,
    return_focus: Option<(String, bool)>,
    definition: Option<datazen_ui_api::native_admin_create::DefinitionReply>,
    submitted: usize,
    execution: Option<datazen_ui_api::native_admin_create::ExecuteReply>,
}

impl Default for AdminCreate {
    fn default() -> Self {
        Self {
            dialog: AdminCreateDialogState::new(config("", CREATE_DATABASE, None)),
            target: None,
            command: CREATE_DATABASE.to_owned(),
            return_focus: None,
            definition: None,
            submitted: 0,
            execution: None,
        }
    }
}

fn config(connection_id: &str, command: &str, database: Option<&str>) -> AdminCreateDialogConfig {
    let mut config = match command {
        CREATE_DATABASE => AdminCreateDialogConfig::new(
            connection_id,
            command,
            "common.createDatabase",
            "createDb.name",
            "my_database",
        )
        .field_label("encoding", t("createDb.encoding").to_string())
        .field_label("owner", t("createDb.owner").to_string()),
        CREATE_SCHEMA => AdminCreateDialogConfig::new(
            connection_id,
            command,
            "common.createSchema",
            "createSchema.name",
            "my_schema",
        )
        .field_label("owner", t("createSchema.owner").to_string()),
        CREATE_USER => AdminCreateDialogConfig::new(
            connection_id,
            command,
            "common.createUser",
            "createUser.username",
            "new_user",
        )
        .field_label("password", t("createUser.password").to_string()),
        _ => AdminCreateDialogConfig::new(
            connection_id,
            command,
            "common.createDatabase",
            "createDb.name",
            "my_database",
        ),
    }
    .keep_open_while_running();
    if let Some(database) = database {
        config = config.database(database.to_owned());
    }
    config
}

pub(crate) fn target(state: &AppState, connection_id: &str) -> Option<NativeQueryToolTarget> {
    target_for(state, connection_id, None, CREATE_DATABASE)
}

pub(crate) fn target_for(
    state: &AppState,
    connection_id: &str,
    database: Option<&str>,
    command: &str,
) -> Option<NativeQueryToolTarget> {
    if !matches!(
        command,
        CREATE_DATABASE | CREATE_SCHEMA | CREATE_USER | GRANT_PRIVILEGES
    ) {
        return None;
    }
    let target = state.desktop.native_query_tool_target()?;
    (target.current.connection_id == connection_id
        && database.is_none_or(|database| target.current.database == database)
        && !target.connection_read_only
        && state.desktop.supports_native_admin_create(&target, command))
    .then_some(target)
}

pub(crate) fn open(
    state: &mut AppState,
    target: NativeQueryToolTarget,
    command: &str,
    database: Option<&str>,
    return_focus: String,
    ring: bool,
) {
    if state.desktop.native_query_tool_target().as_ref() != Some(&target)
        || crate::native_create_user::active(state)
        || target_for(state, &target.current.connection_id, database, command).as_ref()
            != Some(&target)
    {
        return;
    }
    if state.native_admin_create.dialog.is_open() {
        return;
    }
    let mut dialog =
        AdminCreateDialogState::new(config(&target.current.connection_id, command, database));
    dialog.open_dialog();
    let definition = state
        .desktop
        .begin_native_admin_create(target.clone(), command.to_owned());
    let mut flow = AdminCreate {
        dialog,
        target: Some(target),
        command: command.to_owned(),
        return_focus: Some((return_focus, ring)),
        ..AdminCreate::default()
    };
    match definition {
        Ok(receiver) => flow.definition = Some(receiver),
        Err(message) => flow.dialog.set_error_message(message),
    }
    state.native_admin_create = flow;
}

fn admin_fields(
    definition: datazen_ui_api::native_admin_create::Definition,
) -> Vec<AdminSchemaField> {
    definition
        .fields
        .into_iter()
        .map(|field| AdminSchemaField {
            name: field.name,
            schema_type: field.schema_type,
            title: field.title,
            description: field.description,
            example: field.example,
            examples: field.examples,
        })
        .collect()
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let flow = &mut state.native_admin_create;
    if !flow.dialog.is_open() && flow.execution.is_none() {
        let mut dirty = flow.target.take().is_some() || flow.definition.take().is_some();
        if let Some((key, ring)) = flow.return_focus.take() {
            tx.focus_when_shown(key, ring);
            dirty = true;
        }
        if dirty {
            return true;
        }
        return false;
    }
    if let Some(target) = flow.target.as_ref() {
        if state.desktop.native_query_tool_target().as_ref() != Some(target)
            && !flow.dialog.running()
        {
            flow.dialog.close();
            flow.target = None;
            flow.definition = None;
            return true;
        }
    }

    if let Some(receiver) = &flow.definition {
        match receiver.try_recv() {
            Ok(Ok(definition)) => {
                flow.dialog.set_definition(admin_fields(definition));
                flow.definition = None;
                return true;
            }
            Ok(Err(message)) => {
                flow.dialog.set_error_message(message);
                flow.definition = None;
                return true;
            }
            Err(TryRecvError::Disconnected) => {
                flow.dialog.set_error_message(
                    "The command definition could not be loaded for this connection.",
                );
                flow.definition = None;
                return true;
            }
            Err(TryRecvError::Empty) => tx.wake_after(Duration::from_millis(30)),
        }
    }

    let request_count = flow.dialog.execute_requests().len();
    if request_count > flow.submitted {
        let request = flow.dialog.execute_requests()[request_count - 1].clone();
        flow.submitted = request_count;
        let Some(target) = flow.target.clone() else {
            flow.dialog.execute_failed(
                "The active database connection changed. Reopen the dialog and try again.",
            );
            return true;
        };
        if state.desktop.native_query_tool_target().as_ref() != Some(&target) {
            flow.dialog.execute_failed(
                "The active database connection changed. Reopen the dialog and try again.",
            );
            return true;
        }
        match state
            .desktop
            .submit_native_admin_create(target, flow.command.clone(), request.input)
        {
            Ok(receiver) => flow.execution = Some(receiver),
            Err(message) => flow.dialog.execute_failed(message),
        }
        return true;
    }

    if let Some(receiver) = &flow.execution {
        match receiver.try_recv() {
            Ok(Ok(())) => {
                flow.dialog.execute_succeeded();
                flow.execution = None;
                flow.target = None;
                state.refresh_catalog();
                return true;
            }
            Ok(Err(message)) => {
                flow.dialog.execute_failed(message);
                flow.execution = None;
                return true;
            }
            Err(TryRecvError::Disconnected) => {
                flow.dialog
                    .execute_failed("The database operation worker stopped.");
                flow.execution = None;
                return true;
            }
            Err(TryRecvError::Empty) => tx.wake_after(Duration::from_millis(30)),
        }
    }
    false
}

pub(crate) fn active(state: &AppState) -> bool {
    state.native_admin_create.dialog.is_open()
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    AdminCreateDialog::new(&state.native_admin_create.dialog)
        .host_mut(|state: &mut AppState| &mut state.native_admin_create.dialog)
        .build(dark, layer);
}
