//! The detached Backup window (WIN.backup / T026 host): the ported
//! three-column `BackupWindow` mounted in its own OS window, with the
//! same singleton lifecycle contract as the migration tool windows
//! (`native_sync_window`). The window keeps its own lane — its connects
//! are fresh read-only opens through the Backup port, never the main
//! window's SQL session, and its jobs run on the shared host lane.
//!
//! Sizes follow the shared React reference (`windowManager.ts`
//! `openBackupWindow`): 750×520 default, 600×400 minimum, singleton
//! `backup-singleton`, title `win.backup`.
use std::{cell::Cell, path::PathBuf, rc::Rc, sync::mpsc::Receiver, time::Duration};

use crate::{
    app::native_sync_window::{Life, Lifetime},
    constants::{APP_FONTS, APP_FONT_FAMILIES},
    i18n::{t, with_language},
    settings_state::{stored_builtin_language, stored_theme_mode},
    state_def::AppState,
    ui::theme::ThemeMode,
    views::backup_run,
    views::{
        backup_window::RestoreConfirm, BackupConnection, BackupLogPump, BackupWindow,
        BackupWindowEdits, BackupWindowVm, ProgressLogState, SelectConnectionOutcome,
        SessionConnected,
    },
};
use datazen_ui_api::{BackupWindowSession, BuiltinLanguage, DesktopAdapter, UnimplementedAdapter};
use rune::{
    App, AppHandle, AppSpec, Cx, El, FileDialogOptions, FileDialogResult, Titlebar, Tx,
    WindowHandle, WindowSpec,
};
mod restore;
use restore::{cancel_confirmation, choose_restore_file, poll_restore, submit_restore};

const POLL: Duration = Duration::from_millis(40);
const DEFAULT_CLIENT_SIZE: (f32, f32) = (750.0, 520.0);
const MINIMUM_CLIENT_SIZE: (f32, f32) = (600.0, 400.0);
const WINDOW_KEY: &str = "backup-singleton";
const TITLE_KEY: &str = "win.backup";
/// The ported window draws its own 40pt chrome band (`backup-window-chrome`),
/// the same height as the migration wizard's titlebar.
const TITLEBAR_HEIGHT: f32 = 40.0;

pub(crate) struct OpenWindow {
    handle: WindowHandle,
    app: AppHandle<ChildState>,
    life: Rc<Cell<Life>>,
}

/// One independent Backup or Restore lifetime. The main window has no draft,
/// picker, worker, or presentation state for either window.
struct ChildState {
    desktop: Box<dyn DesktopAdapter>,
    vm: BackupWindowVm,
    edits: BackupWindowEdits,
    pump: BackupLogPump,
    log: ProgressLogState,
    session: Option<BackupWindowSession>,
    job: Option<u64>,
    picker_open: bool,
    copied_at: Option<(f64, u64)>,
    restore_confirm: Option<RestoreConfirm>,
    restore_input: Option<PathBuf>,
    restore_staging: Option<RestoreConfirm>,
    restore_result: Option<Receiver<Result<(), String>>>,
    restore_epoch: u64,
    language: BuiltinLanguage,
    theme: ThemeMode,
    lifetime: Lifetime,
}

impl ChildState {
    fn new(restore: bool, desktop: Box<dyn DesktopAdapter>, lifetime: Lifetime) -> Self {
        // Detached adapters already snapshot the host's settings at open.
        // Resolve that snapshot once; System still adapts to the current OS theme.
        let settings = desktop.read_ui_settings().unwrap_or_default();
        let vm = BackupWindowVm::new(restore);
        Self {
            desktop,
            edits: BackupWindowEdits::new(&vm),
            vm,
            pump: BackupLogPump::default(),
            log: ProgressLogState::default(),
            session: None,
            job: None,
            picker_open: false,
            copied_at: None,
            restore_confirm: None,
            restore_input: None,
            restore_staging: None,
            restore_result: None,
            restore_epoch: 0,
            language: stored_builtin_language(&settings),
            theme: stored_theme_mode(&settings),
            lifetime,
        }
    }

    fn close_response(&self) -> rune::CloseResponse {
        if self.restore_result.is_some() {
            rune::CloseResponse::Defer
        } else {
            rune::CloseResponse::Close
        }
    }

    fn close(&mut self) {
        // Retire the child port before returning focus to the opener.
        self.desktop = Box::new(UnimplementedAdapter);
        let opener = self.lifetime.opener.take();
        if self.lifetime.life.replace(Life::Closed) == Life::Open {
            if let Some(opener) = opener {
                opener.focus();
            }
        }
    }
}

fn backup_connections(profiles: Vec<datazen_ui_api::BackupWindowProfile>) -> Vec<BackupConnection> {
    profiles
        .into_iter()
        .map(|profile| BackupConnection {
            id: profile.connection.id,
            name: profile.connection.name,
            database_type: profile.connection.engine,
            host: profile.connection.host,
            database: profile.database,
            group: profile.group,
            pinned: profile.pinned,
            ..BackupConnection::default()
        })
        .collect()
}

/// The `handleSelectConnection` middle: the port's bounded read-only
/// connect feeds the Vm's session, or the honest error becomes the
/// status line. `database` is the prefill's preferred database, if any.
fn select_connection(state: &mut ChildState, connection_id: &str, database: Option<&str>) {
    state.session = None;
    match state
        .desktop
        .open_backup_window_session(connection_id, database)
    {
        Ok(session) => {
            state.vm.apply_session_connected(SessionConnected {
                db_session_id: format!("backup-window/{}", session.connection_id),
                server_version: None,
                databases: session.databases.clone(),
                default_database: Some(session.database.clone()),
            });
            state.session = Some(session);
        }
        Err(message) => {
            state.vm.db_session_id = None;
            state.vm.selected_db = None;
            state.vm.apply_select_error(&message);
        }
    }
}

/// React `handleBackup`: arm the run, then the save dialog, then the
/// port's backup start. A cancelled dialog ends the run with nothing
/// written; a start error becomes the run's failure line.
fn start_backup(state: &mut ChildState, tx: &mut Tx) {
    state.edits.sync_into_vm(&mut state.vm);
    if !state.vm.can_start() {
        return;
    }
    let Some(session) = state.session.clone() else {
        return;
    };
    if state.vm.selected_db.as_deref() != Some(session.database.as_str()) {
        state.vm.apply_select_error(
            "The selected database is not the connected one. Choose the connection again.",
        );
        return;
    }
    let file_name = state.vm.default_file_name();
    let extension = state.vm.file_extension();
    let compress = state.vm.compress_gzip;
    let backup_options: Vec<_> = state.vm.enabled_options.iter().cloned().collect();
    let title = with_language(state.language, || {
        backup_run::begin_backup(&mut state.vm, &mut state.pump);
        t(TITLE_KEY).to_owned()
    });
    state.picker_open = true;
    let options = FileDialogOptions {
        title,
        file_name: Some(file_name),
        ..Default::default()
    }
    .filter("SQL dump", &[extension]);
    tx.save_file(
        options,
        move |state: &mut ChildState, result: FileDialogResult, _| {
            if !std::mem::take(&mut state.picker_open) {
                return;
            }
            let path = match result {
                Ok(Some(path)) => path,
                Ok(None) => {
                    backup_run::finish_backup(&mut state.vm, &mut state.pump, false);
                    return;
                }
                Err(_) => {
                    backup_run::fail_run(
                        &mut state.vm,
                        &mut state.pump,
                        "The save dialog is unavailable; nothing was written.",
                    );
                    return;
                }
            };
            match state.desktop.start_backup_window_backup(
                &session,
                &path,
                compress,
                &backup_options,
            ) {
                Ok(job) => {
                    state.job = Some(job);
                }
                Err(message) => {
                    backup_run::fail_run(&mut state.vm, &mut state.pump, &message);
                }
            }
        },
    );
}

/// The log copy button: the clipboard write plus the copied
/// confirmation window (`ProgressLogState`).
fn copy_log(state: &mut ChildState, tx: &mut Tx) {
    let request = state.log.copy_pressed();
    let joined = state.vm.progress_log.join("\n");
    tx.copy(joined);
    let expires = tx.clock() + crate::views::COPIED_FEEDBACK_MS as f64 / 1000.0;
    state.copied_at = Some((expires, request));
    tx.wake_after(Duration::from_millis(crate::views::COPIED_FEEDBACK_MS));
}

/// Apply the host's measured progress and settle terminal jobs.
fn poll_backup_job(state: &mut ChildState, tx: &mut Tx) -> bool {
    let Some(job) = state.job else {
        return false;
    };
    let Some(snapshot) = state.desktop.host_job_progress(job) else {
        return false;
    };
    match snapshot.status.as_str() {
        "completed" => {
            backup_run::finish_backup(&mut state.vm, &mut state.pump, true);
            state.job = None;
        }
        "failed" | "stopped" => {
            let message = snapshot
                .log
                .last()
                .cloned()
                .unwrap_or_else(|| snapshot.status.clone());
            backup_run::fail_run(&mut state.vm, &mut state.pump, &message);
            state.job = None;
        }
        _ => {
            match snapshot.backup_progress {
                Some(progress) if state.vm.progress.as_ref() != Some(&progress) => {
                    backup_run::apply_backup_progress(&mut state.vm, &mut state.pump, &progress);
                }
                Some(_) => {}
                None => backup_run::apply_host_backup_progress(
                    &mut state.vm,
                    &mut state.pump,
                    snapshot.percent,
                ),
            }
            tx.wake_after(POLL);
        }
    }
    true
}

/// Open (or focus) the detached Backup window. `prefill` is the
/// connection to preselect, exactly like the React `connectionId` /
/// `database` URL params. Returns false when only the embedded Tools
/// pane can serve the request.
pub(crate) fn open_backup_or_focus(parent: &mut AppState, tx: &mut Tx) -> bool {
    open_mode(parent, tx, false, None)
}

pub(crate) fn open_restore_or_focus(parent: &mut AppState, tx: &mut Tx) -> bool {
    open_mode(parent, tx, true, None)
}

pub(crate) fn open_backup_for_target_or_focus(
    parent: &mut AppState,
    tx: &mut Tx,
    connection_id: &str,
    database: &str,
) -> bool {
    open_mode(
        parent,
        tx,
        false,
        Some((connection_id.to_owned(), Some(database.to_owned()))),
    )
}

pub(crate) fn open_restore_for_target_or_focus(
    parent: &mut AppState,
    tx: &mut Tx,
    connection_id: &str,
    database: &str,
) -> bool {
    open_mode(
        parent,
        tx,
        true,
        Some((connection_id.to_owned(), Some(database.to_owned()))),
    )
}

fn open_mode(
    parent: &mut AppState,
    tx: &mut Tx,
    restore: bool,
    requested_prefill: Option<(String, Option<String>)>,
) -> bool {
    let supported = if restore {
        parent.desktop.supports_native_restore()
    } else {
        parent.supports_tools_backup()
    };
    if !super::can_open_detached_window() || !supported {
        return false;
    }
    let slot = if restore {
        &parent.restore_window
    } else {
        &parent.backup_window
    };
    if let Some(window) = slot.as_ref() {
        match window.life.get() {
            Life::Opening => return true,
            Life::Open => {
                window.handle.open();
                return true;
            }
            Life::Failed | Life::Closed => {}
        }
    }
    let port = if restore {
        parent.desktop.open_restore_window_port()
    } else {
        parent.desktop.open_backup_window_port()
    };
    let Some(port) = port else {
        return false;
    };
    let prefill = requested_prefill.or_else(|| {
        parent
            .desktop_connection
            .clone()
            .map(|connection_id| (connection_id, None::<String>))
    });
    let title = with_language(parent.builtin_language(), || {
        t(if restore { "win.restore" } else { TITLE_KEY })
    });
    let life = Rc::new(Cell::new(Life::Opening));
    let guard = Lifetime {
        life: life.clone(),
        opener: parent.native_app_handle.clone(),
    };
    let ready = life.clone();
    let app = App::new(AppSpec {
        min_size: Some(MINIMUM_CLIENT_SIZE),
        fonts: APP_FONTS,
        families: APP_FONT_FAMILIES,
        poll: Some(poll_child),
        ..AppSpec::without_init(title, DEFAULT_CLIENT_SIZE, view)
    })
    .titlebar(Titlebar::new(TITLEBAR_HEIGHT))
    .init(move || {
        let mut state = ChildState::new(restore, port, guard);
        let profiles = state
            .desktop
            .list_backup_window_profiles()
            .unwrap_or_default();
        state
            .vm
            .apply_connections_loaded(backup_connections(profiles), Vec::new());
        if let Some(target) = prefill
            .as_ref()
            .and_then(|(id, database)| state.vm.take_prefill(Some(id), database.as_deref()))
        {
            if let SelectConnectionOutcome::NeedsConnect { connection_id } =
                state.vm.begin_select_connection(&target.connection)
            {
                select_connection(
                    &mut state,
                    &connection_id,
                    target.preferred_database.as_deref(),
                );
            }
        }
        state
    })
    .on_close_request(|state, _| state.close_response())
    .on_quit(|state, _| state.lifetime.opener = None)
    .on_close(|state, _| state.close());

    let app_handle = app.handle();
    let handle = rune::open_window(
        WindowSpec::from_app(
            if restore {
                "backup-restore-singleton"
            } else {
                WINDOW_KEY
            },
            app,
        )
        .on_created(|window| window.center())
        .on_ready(move |_| {
            if ready.get() == Life::Opening {
                ready.set(Life::Open);
            }
        }),
    );
    let window = OpenWindow {
        handle,
        app: app_handle,
        life,
    };
    if restore {
        parent.restore_window = Some(window);
    } else {
        parent.backup_window = Some(window);
    }
    tx.wake_after(POLL);
    true
}

/// The main window's side of the singleton: settle the slot when the
/// child failed or closed, and fall back to the embedded Tools pane on
/// a failed open from the same origin.
pub(crate) fn poll_backup_window(parent: &mut AppState, tx: &mut Tx) -> bool {
    if let Some(window) = &parent.restore_window {
        if window.life.get() == Life::Opening {
            if window.app.window_error().is_some() {
                window.life.set(Life::Failed);
            } else {
                tx.wake_after(POLL);
            }
        }
        if matches!(window.life.get(), Life::Closed | Life::Failed) {
            parent.restore_window = None;
        }
    }
    let Some(window) = parent.backup_window.as_ref() else {
        return false;
    };
    if window.life.get() == Life::Opening {
        if window.app.window_error().is_some() {
            window.life.set(Life::Failed);
        } else {
            tx.wake_after(POLL);
            return false;
        }
    }
    match window.life.get() {
        Life::Failed => {
            let restore_embedded = parent.active == crate::types::Section::Tools
                && !parent.connection_dialog_open
                && !parent.import_dialog_open
                && !parent.native_object_search_is_current();
            parent.backup_window = None;
            if restore_embedded {
                parent.open_native_backup_tool();
                return true;
            }
        }
        Life::Closed => parent.backup_window = None,
        Life::Opening | Life::Open => {}
    }
    false
}

fn poll_child(state: &mut ChildState, now: f64, tx: &mut Tx) -> bool {
    // This child has only the backup progress and restore worker channels.
    // It must not act as a second workspace dispatcher for generic host jobs.
    let mut dirty = with_language(state.language, || {
        poll_backup_job(state, tx) | poll_restore(state, tx)
    });
    if let Some((expires, request)) = state.copied_at {
        if now >= expires {
            state.log.expire_copy_feedback(request);
            state.copied_at = None;
            dirty = true;
        } else {
            tx.wake_after(Duration::from_millis(100));
        }
    }
    dirty
}

fn view(state: &ChildState, cx: &mut Cx<ChildState>) -> El {
    with_language(state.language, || {
        let dark = state.theme.resolve_dark(|| cx.system_dark());
        let mut window = BackupWindow::new(&state.vm, &state.edits)
            .on_select_connection(|state: &mut ChildState, conn: BackupConnection| {
                if state.vm.is_restore && state.vm.backing {
                    return;
                }
                if let SelectConnectionOutcome::NeedsConnect { connection_id } =
                    state.vm.begin_select_connection(&conn)
                {
                    select_connection(state, &connection_id, None);
                }
            })
            .on_select_database(|state: &mut ChildState, database: String| {
                if state.vm.backing {
                    return;
                }
                if state
                    .session
                    .as_ref()
                    .is_some_and(|session| session.database == database)
                {
                    return;
                }
                if let Some(connection) = state.vm.selected_conn_id.clone() {
                    select_connection(state, &connection, Some(&database));
                }
            })
            .on_toggle_group(|state: &mut ChildState, group: String| {
                state.vm.toggle_group(&group);
            })
            .on_toggle_option(|state: &mut ChildState, option: String| {
                state.vm.toggle_option(&option);
            })
            .on_toggle_dropdown(|state: &mut ChildState| {
                state.vm.option_dropdown_open = !state.vm.option_dropdown_open;
            })
            .on_close_dropdown(|state: &mut ChildState| {
                state.vm.option_dropdown_open = false;
            })
            .on_toggle_compress(|state: &mut ChildState| {
                state.vm.compress_gzip = !state.vm.compress_gzip;
            })
            .on_start_restore_tx(choose_restore_file)
            .on_confirm_restore_tx(submit_restore)
            .on_cancel_restore_tx(cancel_confirmation)
            .on_toggle_restore_overwrite(|state: &mut ChildState, epoch| {
                if let Some(confirm) = state
                    .restore_confirm
                    .as_mut()
                    .filter(|confirm| confirm.epoch == epoch)
                {
                    confirm.overwrite = !confirm.overwrite;
                }
            })
            .on_start_backup(start_backup)
            .on_copy_log(copy_log)
            .log_copied(state.log.copied)
            .log_auto_scroll(state.log.auto_scroll)
            .on_file_name_edit(|state: &mut ChildState| state.edits.file_name_edit())
            .on_search_conn_edit(|state: &mut ChildState| state.edits.search_conn_edit())
            .on_search_db_edit(|state: &mut ChildState| state.edits.search_db_edit());
        if let Some(confirm) = &state.restore_confirm {
            window = window.restore_confirm(confirm.clone());
        }
        window.build(dark)
    })
}

#[cfg(test)]
mod tests;
