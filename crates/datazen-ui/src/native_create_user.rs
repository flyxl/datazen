
use crate::worker_reply;
use std::rc::Rc;

use datazen_ui_api::{
    native_navigator_objects::{Attachment, Operation, Pending, Reply},
    NativeQueryToolTarget,
};
use rune::{El, Tx};

use crate::{
    components::admin::{all_privileges, PrivilegeGroup},
    state_def::AppState,
    views::create_user_dialog::{CreateUserAction, CreateUserState},
};

crate::state_macros::state_with_defaults! {
    pub(crate) struct NativeCreateUser {
        pub(crate) dialog: CreateUserState = CreateUserState::default(),
        active: bool,
        target: Option<NativeQueryToolTarget>,
        attachment: Option<Attachment>,
        definition: Option<datazen_ui_api::native_admin_create::DefinitionReply>,
        create_result: Option<datazen_ui_api::native_admin_create::ExecuteReply>,
        create_username: Option<String>,
        grant_result: Option<Pending>,
        return_focus: Option<(String, bool)>,
    }
}

fn attached_to_target(attachment: &Attachment, target: &NativeQueryToolTarget) -> bool {
    attachment.connection == target.current.connection_id
        && attachment.generation == target.live_generation
        && attachment.default_database.as_deref() == Some(target.current.database.as_str())
        && attachment.engine.eq_ignore_ascii_case(&target.engine)
}

fn groups(attachment: Option<&Attachment>) -> Vec<PrivilegeGroup> {
    attachment
        .filter(|attachment| attachment.privileges)
        .map(|attachment| {
            attachment
                .grant_options
                .iter()
                .map(|group| PrivilegeGroup::new(group.label.clone(), group.privileges.clone()))
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn open(
    state: &mut AppState,
    target: NativeQueryToolTarget,
    return_focus: String,
    ring: bool,
) {
    if state.connection.native_create_user.active
        || state.connection.native_create_user.target.is_some()
        || crate::native_admin_create::active(state)
        || state.desktop.native_query_tool_target().as_ref() != Some(&target)
        || crate::native_admin_create::target_for(
            state,
            &target.current.connection_id,
            None,
            crate::native_admin_create::CREATE_USER,
        )
        .as_ref()
            != Some(&target)
    {
        return;
    }

    let attachment = state
        .desktop
        .native_navigator_objects_attachment()
        .filter(|attachment| attached_to_target(attachment, &target));
    let privilege_groups = groups(attachment.as_ref());
    let privileges: Vec<String> = all_privileges(&privilege_groups)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let definition = state
        .desktop
        .supports_native_admin_create(&target, crate::native_admin_create::GRANT_PRIVILEGES)
        .then(|| {
            state.desktop.begin_native_admin_create(
                target.clone(),
                crate::native_admin_create::GRANT_PRIVILEGES.to_owned(),
            )
        })
        .and_then(Result::ok);

    let database = target.current.database.clone();
    let mut dialog = CreateUserState {
        target_database: database.clone(),
        databases: vec![database],
        privileges,
        privilege_groups,
        current_database_only: true,
        focus_name_request: true,
        ..CreateUserState::default()
    };
    dialog.reset();
    dialog.focus_name_request = true;
    state.connection.native_create_user = NativeCreateUser {
        dialog,
        active: true,
        target: Some(target),
        attachment,
        definition,
        create_result: None,
        create_username: None,
        grant_result: None,
        return_focus: Some((return_focus, ring)),
    };
}

fn close(state: &mut AppState) {
    let flow = &mut state.connection.native_create_user;
    flow.active = false;
    flow.definition = None;
    flow.dialog.reset();
}

fn dispatch_action(state: &mut AppState, event: CreateUserAction) {
    match event {
        CreateUserAction::Close => close(state),
        CreateUserAction::Create { username, password } => {
            let target = state.connection.native_create_user.target.clone();
            let Some(target) = target.filter(|target| {
                state.desktop.native_query_tool_target().as_ref() == Some(target)
                    && crate::native_admin_create::target_for(
                        state,
                        &target.current.connection_id,
                        None,
                        crate::native_admin_create::CREATE_USER,
                    )
                    .as_ref()
                        == Some(target)
            }) else {
                state.connection.native_create_user.dialog.apply_create(
                    Err(
                        "The active database connection changed. Reopen the dialog and try again."
                            .into(),
                    ),
                    &username,
                );
                return;
            };
            let mut fields = vec![("username".to_owned(), username.clone())];
            if !password.is_empty() {
                fields.push(("password".to_owned(), password));
            }
            match state.desktop.submit_native_admin_create(
                target,
                crate::native_admin_create::CREATE_USER.to_owned(),
                fields,
            ) {
                Ok(receiver) => {
                    state.connection.native_create_user.create_result = Some(receiver);
                    state.connection.native_create_user.create_username = Some(username);
                }
                Err(message) => {
                    state
                        .connection.native_create_user
                        .dialog
                        .apply_create(Err(message), &username);
                }
            }
        }
        CreateUserAction::Grant {
            username,
            database,
            privileges,
            grant_option,
        } => {
            let target = state.connection.native_create_user.target.clone();
            let attachment = state.connection.native_create_user.attachment.clone();
            let valid = target.as_ref().is_some_and(|target| {
                state.desktop.native_query_tool_target().as_ref() == Some(target)
                    && crate::native_admin_create::target_for(
                        state,
                        &target.current.connection_id,
                        Some(&target.current.database),
                        crate::native_admin_create::GRANT_PRIVILEGES,
                    )
                    .as_ref()
                        == Some(target)
                    && database == target.current.database
            }) && attachment.as_ref().is_some_and(|attachment| {
                state.desktop.native_navigator_objects_attachment().as_ref() == Some(attachment)
                    && attachment.privileges
                    && !privileges.is_empty()
                    && privileges.iter().all(|privilege| {
                        attachment
                            .grant_privileges()
                            .any(|allowed| allowed == privilege)
                    })
            });
            if !valid {
                state.connection.native_create_user.dialog.apply_grant(Err(
                    "The privilege grant is unavailable for the current database connection."
                        .into(),
                ));
                return;
            }
            let Some(attachment) = attachment else {
                return;
            };
            match state.desktop.begin_native_navigator_objects(
                datazen_ui_api::native_navigator_objects::Request {
                    attachment,
                    operation: Operation::GrantPrivileges {
                        database,
                        username,
                        privileges,
                        grant_option,
                    },
                },
            ) {
                Ok(receiver) => state.connection.native_create_user.grant_result = Some(receiver),
                Err(message) => {
                    state.connection.native_create_user.dialog.apply_grant(Err(message));
                }
            }
        }
        CreateUserAction::Created { .. } | CreateUserAction::Skip { .. } => {}
    }
}

fn on_action() -> Rc<dyn Fn(&mut AppState, CreateUserAction)> {
    Rc::new(dispatch_action)
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let flow = &mut state.connection.native_create_user;
    let mut dirty = false;

    if let Some(target) = flow.target.as_ref() {
        if flow.active
            && state.desktop.native_query_tool_target().as_ref() != Some(target)
            && flow.create_result.is_none()
            && flow.grant_result.is_none()
        {
            close(state);
            return true;
        }
    }

    if let Some(result) = worker_reply::database(&mut flow.definition, tx) {
        flow.dialog.show_grant_step = !flow.dialog.privileges.is_empty();
        if let Ok(definition) = result {
            flow.dialog.show_grant_step |= definition
                .fields
                .iter()
                .any(|field| field.name == "database");
            flow.dialog.show_grant_option = definition.fields.iter().any(|field| {
                field.name == "grantOption" && field.schema_type.as_deref() == Some("boolean")
            });
        }
        dirty = true;
    }

    if let Some(result) = worker_reply::database(&mut flow.create_result, tx) {
        let username = flow.create_username.take().unwrap_or_default();
        if flow.active {
            flow.dialog.apply_create(result, &username);
        }
        dirty = true;
    }

    if let Some(result) = worker_reply::database(&mut flow.grant_result, tx) {
        if flow.active {
            let outcome = result.and_then(|reply| match reply {
                Reply::PrivilegesGranted => Ok(()),
                _ => Err("The privilege operation returned an unexpected result.".into()),
            });
            if flow
                .dialog
                .apply_grant(outcome)
                .contains(&CreateUserAction::Close)
            {
                flow.active = false;
            }
        }
        dirty = true;
    }

    if !flow.active
        && flow.definition.is_none()
        && flow.create_result.is_none()
        && flow.grant_result.is_none()
    {
        dirty |= flow.target.take().is_some();
        dirty |= flow.attachment.take().is_some();
        if let Some((key, ring)) = flow.return_focus.take() {
            tx.focus_when_shown(key, ring);
            dirty = true;
        }
    }
    dirty
}

pub(crate) fn active(state: &AppState) -> bool {
    state.connection.native_create_user.active
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let on_action = on_action();
    let state_edit: Rc<dyn Fn(&mut AppState) -> &mut CreateUserState> =
        Rc::new(|state| &mut state.connection.native_create_user.dialog);
    crate::views::create_user_dialog::build::<AppState>(
        &state.connection.native_create_user.dialog,
        None,
        Some(state_edit),
        Some(on_action),
        dark,
        layer,
        None,
    );
}

#[cfg(test)]
mod closed_dialog_tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn closing_user_dialog_discards_the_definition_but_keeps_pending_writes() {
        let mut state = AppState::default();
        let (definition, pending) = mpsc::channel();
        let (reply, write) = mpsc::channel();
        let flow = &mut state.connection.native_create_user;
        flow.active = true;
        flow.definition = Some(pending);
        flow.create_result = Some(write);
        flow.create_username = Some("guest".into());
        close(&mut state);
        assert!(definition.send(Err("late definition".into())).is_err());
        assert!(state.connection.native_create_user.create_result.is_some());
        assert!(!poll(&mut state, &mut Tx::default()));
        reply.send(Ok(())).unwrap();
        assert!(poll(&mut state, &mut Tx::default()));
        assert!(state.connection.native_create_user.create_result.is_none());
        assert!(state.connection.native_create_user.create_username.is_none());
        assert!(!poll(&mut state, &mut Tx::default()));
    }
}
