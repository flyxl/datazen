use std::{path::PathBuf, rc::Rc, sync::mpsc, time::Duration};

use datazen_ui_api::{
    BackupWindowSession, BuiltinLanguage, DesktopAdapter, WorkspaceSqlFileTarget,
};
use rune::{El, FileDialogOptions, Tx};

use crate::{
    i18n::{t, with_language},
    state_def::AppState,
    types::Section,
    ui::confirm_dialog::{ConfirmDialog, ConfirmKind},
    views::execute_sql_file_dialog::{
        build_execute_sql_file_dialog, ExecuteSqlFileHostPort, ExecuteSqlFileVm, EXECUTE_KEY,
    },
};

type Port = (Box<dyn DesktopAdapter>, BackupWindowSession);
const POLL: Duration = Duration::from_millis(40);

enum Phase {
    Ready,
    Confirm,
    Pick(Port),
    Stage { port: Port, path: PathBuf },
    Run(mpsc::Receiver<Result<(), String>>),
}

pub(crate) struct Run {
    target: WorkspaceSqlFileTarget,
    origin: String,
    language: BuiltinLanguage,
    lease: Rc<()>,
    vm: ExecuteSqlFileVm,
    phase: Phase,
}

fn still_current(state: &AppState, target: &WorkspaceSqlFileTarget) -> bool {
    matches!(state.active, Section::Workspace | Section::Connections)
        && state.connection.desktop_connection.as_deref() == Some(&target.connection_id)
        && state.connection.connect_loading.is_none()
        && state
            .desktop
            .workspace_sql_file_target(&target.database)
            .as_ref()
            == Some(target)
}

pub(crate) fn target(state: &AppState, id: &str, database: &str) -> Option<WorkspaceSqlFileTarget> {
    if state.query.workspace_sql_file.is_some() {
        return None;
    }
    let target = state.desktop.workspace_sql_file_target(database)?;
    (target.connection_id == id && still_current(state, &target)).then_some(target)
}

pub(crate) fn open(
    state: &mut AppState,
    tx: &mut Tx,
    selected: &WorkspaceSqlFileTarget,
    name: String,
    origin: String,
) {
    if target(state, &selected.connection_id, &selected.database).as_ref() != Some(selected) {
        return;
    }
    tx.focus(&origin, tx.focus_visible());
    state.query.workspace_sql_file = Some(Run {
        target: selected.clone(),
        origin,
        language: state.builtin_language(),
        lease: Rc::new(()),
        vm: ExecuteSqlFileVm {
            open: true,
            connection_name: name,
            database: Some(selected.database.clone()),
            db_session_id: selected.attachment.clone(),
            ..Default::default()
        },
        phase: Phase::Ready,
    });
}

fn close(state: &mut AppState) {
    if state
        .query.workspace_sql_file
        .as_ref()
        .is_some_and(|run| !run.vm.state.running)
    {
        state.query.workspace_sql_file = None;
    }
}

fn ask(state: &mut AppState, _: &mut Tx) {
    let Some(run) = state
        .query.workspace_sql_file
        .as_ref()
        .filter(|run| matches!(run.phase, Phase::Ready))
    else {
        return;
    };
    if !still_current(state, &run.target) {
        return;
    }
    if let Some(run) = state.query.workspace_sql_file.as_mut() {
        with_language(run.language, || {
            run.vm.state.begin(run.vm.database.as_deref())
        });
        run.phase = Phase::Confirm;
    }
}

fn message(language: BuiltinLanguage, key: &str) -> String {
    with_language(language, || t(key).to_owned())
}

fn settle(run: &mut Run, tx: &mut Tx, result: Option<Result<(), String>>) {
    run.phase = Phase::Ready;
    match result {
        Some(Ok(())) => run
            .vm
            .state
            .apply_progress(message(run.language, "sqlFile.executeSuccess"), true),
        Some(Err(error)) => run.vm.state.apply_error(error),
        None => run.vm.state.reset(),
    }
    run.vm.state.settle();
    tx.focus(EXECUTE_KEY, true);
}

fn cancel_confirm(state: &mut AppState, tx: &mut Tx) {
    if let Some(run) = state
        .query.workspace_sql_file
        .as_mut()
        .filter(|run| matches!(run.phase, Phase::Confirm))
    {
        settle(run, tx, None);
    }
}

fn choose(state: &mut AppState, tx: &mut Tx) {
    let Some(run) = state
        .query.workspace_sql_file
        .as_ref()
        .filter(|run| matches!(run.phase, Phase::Confirm))
    else {
        return;
    };
    if !still_current(state, &run.target) {
        return;
    }
    let lease = run.lease.clone();
    let port = state
        .desktop
        .open_workspace_sql_file_port(&run.target, &run.vm.connection_name);
    let Some(run) = state.query.workspace_sql_file.as_mut() else {
        return;
    };
    match port {
        Ok(port) => run.phase = Phase::Pick(port),
        Err(error) => {
            settle(run, tx, Some(Err(error)));
            return;
        }
    }
    let options = FileDialogOptions {
        title: message(run.language, "common.executeSqlFile"),
        ..Default::default()
    }
    .filter("SQL", &["sql"]);
    tx.open_file(options, move |state: &mut AppState, result, tx| {
        let Some(run) = state
            .query.workspace_sql_file
            .as_ref()
            .filter(|run| Rc::ptr_eq(&run.lease, &lease) && matches!(run.phase, Phase::Pick(_)))
        else {
            return;
        };
        if !still_current(state, &run.target) {
            return;
        }
        let Some(run) = state.query.workspace_sql_file.as_mut() else {
            return;
        };
        let Phase::Pick(mut port) = std::mem::replace(&mut run.phase, Phase::Ready) else {
            return;
        };
        match result {
            Ok(Some(path)) => match port.0.stage_backup_window_restore_input(&port.1, &path) {
                Ok(()) => {
                    run.vm
                        .state
                        .apply_progress(message(run.language, "sqlFile.nativePreparing"), false);
                    run.phase = Phase::Stage { port, path };
                    tx.wake_after(POLL);
                }
                Err(error) => settle(run, tx, Some(Err(error))),
            },
            Ok(None) => settle(run, tx, None),
            Err(_) => settle(
                run,
                tx,
                Some(Err(message(run.language, "common.operationFailed"))),
            ),
        }
    });
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(current) = state.query.workspace_sql_file.as_ref() else {
        return false;
    };
    let attached = still_current(state, &current.target);
    if !attached && !matches!(current.phase, Phase::Run(_)) {
        tx.focus(&current.origin, true);
        state.query.workspace_sql_file = None;
        return true;
    }
    let Some(run) = state.query.workspace_sql_file.as_mut() else {
        return false;
    };
    match &mut run.phase {
        Phase::Stage { port, path } => match port.0.poll_backup_window_restore_input() {
            None => {
                tx.wake_after(POLL);
                false
            }
            Some(result) => {
                match result.and_then(|()| {
                    port.0
                        .start_backup_window_restore(&port.1, path.clone(), false)
                }) {
                    Ok(receiver) => {
                        run.vm.state.apply_progress(
                            message(run.language, "sqlFile.nativeExecuting"),
                            false,
                        );
                        run.phase = Phase::Run(receiver);
                        tx.wake_after(POLL);
                    }
                    Err(error) => settle(run, tx, Some(Err(error))),
                }
                true
            }
        },
        Phase::Run(receiver) => {
            let result = match receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => {
                    tx.wake_after(POLL);
                    return false;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(message(run.language, "common.operationFailed"))
                }
            };
            settle(run, tx, Some(result));
            true
        }
        _ => false,
    }
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some(run) = state.query.workspace_sql_file.as_ref() else {
        return;
    };
    let host = ExecuteSqlFileHostPort {
        on_close: Some(Rc::new(close)),
        ..Default::default()
    };
    build_execute_sql_file_dialog(&run.vm, dark, layer, host, Some(ask));
    if matches!(run.phase, Phase::Confirm) {
        ConfirmDialog::new(
            "workspace-sql-file-confirm",
            t("common.executeSqlFile"),
            t("sqlFile.executeConfirm"),
        )
        .kind(ConfirmKind::Warning)
        .desktop_layout()
        .on_confirm_tx(choose)
        .on_cancel_tx(cancel_confirm)
        .build(dark, layer);
    }
}
