
use crate::worker_reply;
use crate::{
    components::admin::{
        AdminCreateDialog, AdminCreateDialogConfig, AdminCreateDialogState, AdminSchemaField,
    },
    state_def::AppState,
};
use datazen_ui_api::NativeQueryToolTarget;
use rune::{El, Tx};
use std::time::Duration;

pub(crate) const CREATE_DATABASE: &str = "create_database";
pub(crate) const CREATE_SCHEMA: &str = "create_schema";
pub(crate) const CREATE_USER: &str = "create_user";
pub(crate) const GRANT_PRIVILEGES: &str = "grant_privileges";

crate::state_macros::state_with_defaults! {
    pub(crate) struct AdminCreate {
        pub(crate) dialog: AdminCreateDialogState =
            AdminCreateDialogState::new(config("", CREATE_DATABASE, None)),
        target: Option<NativeQueryToolTarget>,
        command: String = CREATE_DATABASE.to_owned(),
        return_focus: Option<(String, bool)>,
        definition: Option<datazen_ui_api::native_admin_create::DefinitionReply>,
        submitted: usize,
        execution: Option<datazen_ui_api::native_admin_create::ExecuteReply>,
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
        .field_label_key("encoding", "createDb.encoding")
        .field_label_key("owner", "createDb.owner"),
        CREATE_SCHEMA => AdminCreateDialogConfig::new(
            connection_id,
            command,
            "common.createSchema",
            "createSchema.name",
            "my_schema",
        )
        .field_label_key("owner", "createSchema.owner"),
        CREATE_USER => AdminCreateDialogConfig::new(
            connection_id,
            command,
            "common.createUser",
            "createUser.username",
            "new_user",
        )
        .field_label_key("password", "createUser.password"),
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
    if state.connection.native_admin_create.dialog.is_open() {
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
    state.connection.native_admin_create = flow;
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
    let flow = &mut state.connection.native_admin_create;
    if !flow.dialog.is_open() && flow.execution.is_none() {
        let mut dirty = flow.target.take().is_some();
        dirty |= flow.definition.take().is_some();
        if let Some((key, ring)) = flow.return_focus.take() {
            tx.focus_when_shown(key, ring);
            dirty = true;
        }
        return dirty;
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

    if let Some(result) = worker_reply::take(
        &mut flow.definition,
        tx,
        Duration::from_millis(30),
        "The command definition could not be loaded for this connection.",
    ) {
        match result {
            Ok(definition) => flow.dialog.set_definition(admin_fields(definition)),
            Err(message) => flow.dialog.set_error_message(message),
        }
        return true;
    }

    let request_count = flow.dialog.execute_requests().len();
    if request_count > flow.submitted {
        let request = flow.dialog.execute_requests()[request_count - 1].clone();
        flow.submitted = request_count;
        let Some(target) = flow
            .target
            .clone()
            .filter(|target| state.desktop.native_query_tool_target().as_ref() == Some(target))
        else {
            flow.dialog.execute_failed(
                "The active database connection changed. Reopen the dialog and try again.",
            );
            return true;
        };
        match state
            .desktop
            .submit_native_admin_create(target, flow.command.clone(), request.input)
        {
            Ok(receiver) => flow.execution = Some(receiver),
            Err(message) => flow.dialog.execute_failed(message),
        }
        return true;
    }

    let Some(result) = worker_reply::database(&mut flow.execution, tx) else {
        return false;
    };
    match result {
        Ok(()) => {
            flow.dialog.execute_succeeded();
            flow.target = None;
            state.refresh_catalog();
        }
        Err(message) => flow.dialog.execute_failed(message),
    }
    true
}

pub(crate) fn active(state: &AppState) -> bool {
    state.connection.native_admin_create.dialog.is_open()
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    AdminCreateDialog::new(&state.connection.native_admin_create.dialog)
        .host_mut(|state: &mut AppState| &mut state.connection.native_admin_create.dialog)
        .build(dark, layer);
}

#[cfg(test)]
mod closed_dialog_tests {
    use super::*;
    use std::sync::mpsc;

    fn target() -> NativeQueryToolTarget {
        NativeQueryToolTarget {
            live_generation: 9,
            current: datazen_ui_api::NativeQueryDatabase {
                connection_id: "test-id".into(),
                database: "main".into(),
            },
            engine: "test-engine".into(),
            connection_read_only: false,
        }
    }

    #[test]
    fn actual_database_and_schema_configs_pin_their_real_commands_and_words() {
        let db = config("profile-db", CREATE_DATABASE, None);
        assert_eq!(db.db_session_id, "profile-db");
        assert_eq!(db.command, CREATE_DATABASE);
        assert_eq!(db.title_key, "common.createDatabase");
        assert_eq!(db.name_label_key, "createDb.name");
        assert_eq!(db.name_placeholder, "my_database");
        assert_eq!(db.label_key_override("encoding"), Some("createDb.encoding"));
        assert_eq!(db.label_key_override("owner"), Some("createDb.owner"));
        assert!(db.database.is_none());
        assert!(db.keep_open_while_running);
        let schema = config("profile-schema", CREATE_SCHEMA, Some("exact_db"));
        assert_eq!(schema.db_session_id, "profile-schema");
        assert_eq!(schema.command, CREATE_SCHEMA);
        assert_eq!(schema.title_key, "common.createSchema");
        assert_eq!(schema.name_label_key, "createSchema.name");
        assert_eq!(schema.name_placeholder, "my_schema");
        assert_eq!(schema.label_key_override("owner"), Some("createSchema.owner"));
        assert_eq!(schema.database.as_deref(), Some("exact_db"));
        assert!(schema.keep_open_while_running);
        assert_ne!(crate::i18n::t(&schema.title_key), schema.title_key.as_str());
    }

    #[test]
    fn closing_admin_dialog_releases_the_definition_in_the_same_frame() {
        let mut state = AppState::default();
        let (send, pending) = mpsc::channel();
        let flow = &mut state.connection.native_admin_create;
        flow.target = Some(target());
        flow.dialog.open_dialog();
        flow.definition = Some(pending);
        flow.dialog.close();
        assert!(poll(&mut state, &mut Tx::default()));
        assert!(state.connection.native_admin_create.target.is_none());
        assert!(send.send(Err("late definition".into())).is_err());
        assert!(!poll(&mut state, &mut Tx::default()));
    }
}
