//! The detached Backup window (WIN.backup / T026 host): the ported
//! three-column `BackupWindow` mounted in its own OS window, with the
//! same singleton lifecycle contract as the migration tool windows
//! (`native_sync_window`). The window keeps its own lane — its connects
//! are fresh read-only opens through the Backup port, never the main
//! window's SQL session, and its jobs run on the shared host lane.
//!
//! Sizes follow the React/Tauri reference (`windowManager.ts`
//! `openBackupWindow`): 750×520 default, 600×400 minimum, singleton
//! `backup-singleton`, title `win.backup`.
use std::{cell::Cell, rc::Rc, time::Duration};

use crate::{
    app::native_sync_window::Life,
    constants::{APP_FONTS, APP_FONT_FAMILIES},
    i18n::{t, with_language},
    state_def::AppState,
    views::appearance_section::ThemeMode,
    views::backup_run,
    views::{
        BackupConnection, BackupProgress, BackupProgressPhase, BackupWindow, BackupWindowEdits,
        BackupWindowVm, SelectConnectionOutcome, SessionConnected,
    },
};
use rune::{
    App, AppHandle, AppSpec, Cx, El, FileDialogOptions, FileDialogResult, Titlebar, Tx,
    WindowHandle, WindowSpec,
};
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
    app: AppHandle<AppState>,
    life: Rc<Cell<Life>>,
}

/// Convert the port's connection profiles into the Backup window's view
/// connections. The port lists SQLite profiles only, and the shared store
/// has no per-connection group here, so every connection lands in the
/// default group — the same shape React's window sees with no groups.
fn backup_connections(
    profiles: &[datazen_ui_api::ConnectionProfile],
) -> (Vec<BackupConnection>, Vec<String>) {
    (
        profiles
            .iter()
            .map(|profile| BackupConnection {
                id: profile.id.clone(),
                name: profile.name.clone(),
                database_type: profile.engine.clone(),
                host: profile.host.clone(),
                database: None,
                group: None,
                pinned: false,
                last_connected_at: None,
            })
            .collect(),
        Vec::new(),
    )
}

/// The `handleSelectConnection` middle: the port's bounded read-only
/// connect feeds the Vm's session, or the honest error becomes the
/// status line. `database` is the prefill's preferred database, if any.
fn select_connection(state: &mut AppState, connection_id: &str, database: Option<&str>) {
    match state
        .desktop
        .open_backup_window_session(connection_id, database)
    {
        Ok(session) => {
            state
                .backup_window_vm
                .apply_session_connected(SessionConnected {
                    db_session_id: format!("backup-window/{}", session.connection_id),
                    server_version: None,
                    databases: session.databases.clone(),
                    default_database: Some(session.database.clone()),
                });
            state.backup_window_session = Some(session);
        }
        Err(message) => state.backup_window_vm.apply_select_error(&message),
    }
}

/// React `handleBackup`: arm the run, then the save dialog, then the
/// port's backup start. A cancelled dialog ends the run with nothing
/// written; a start error becomes the run's failure line.
fn start_backup(state: &mut AppState, tx: &mut Tx) {
    state
        .backup_window_edits
        .sync_into_vm(&mut state.backup_window_vm);
    if !state.backup_window_vm.can_start() {
        return;
    }
    let Some(session) = state.backup_window_session.clone() else {
        return;
    };
    if state.backup_window_vm.selected_db.as_deref() != Some(session.database.as_str()) {
        state.backup_window_vm.apply_select_error(
            "The selected database is not the connected one. Choose the connection again.",
        );
        return;
    }
    let file_name = state.backup_window_vm.default_file_name();
    let extension = state.backup_window_vm.file_extension();
    backup_run::begin_backup(&mut state.backup_window_vm, &mut state.backup_window_pump);
    state.backup_window_picker_open = true;
    let options = FileDialogOptions {
        title: t(TITLE_KEY).to_owned(),
        file_name: Some(file_name),
        ..Default::default()
    }
    .filter("SQL dump", &[extension]);
    tx.save_file(
        options,
        move |state: &mut AppState, result: FileDialogResult, _| {
            if !std::mem::take(&mut state.backup_window_picker_open) {
                return;
            }
            let path = match result {
                Ok(Some(path)) => path,
                Ok(None) => {
                    backup_run::finish_backup(
                        &mut state.backup_window_vm,
                        &mut state.backup_window_pump,
                        false,
                    );
                    return;
                }
                Err(_) => {
                    backup_run::fail_run(
                        &mut state.backup_window_vm,
                        &mut state.backup_window_pump,
                        "The save dialog is unavailable; nothing was written.",
                    );
                    return;
                }
            };
            match state.desktop.start_backup_window_backup(&session, &path) {
                Ok(job) => {
                    state.backup_window_job = Some(job);
                    state.backup_window_log_seen = 0;
                }
                Err(message) => {
                    backup_run::fail_run(
                        &mut state.backup_window_vm,
                        &mut state.backup_window_pump,
                        &message,
                    );
                }
            }
        },
    );
}

/// The log copy button: the clipboard write plus the copied
/// confirmation window (`ProgressLogState`).
fn copy_log(state: &mut AppState, tx: &mut Tx) {
    let request = state.backup_window_log.copy_pressed();
    let _request = request; // a clipboard write cannot fail here; the mark just expires
    let joined = state.backup_window_vm.progress_log.join("\n");
    tx.copy(joined);
    let expires = tx.clock() + crate::views::COPIED_FEEDBACK_MS as f64 / 1000.0;
    state.backup_window_copied_at = Some((expires, request));
    tx.wake_after(Duration::from_millis(crate::views::COPIED_FEEDBACK_MS));
}

/// Replay the job's new log lines as progress events, then settle the
/// run on a terminal status. Returns true when anything changed.
fn poll_backup_job(state: &mut AppState, tx: &mut Tx) -> bool {
    let Some(job) = state.backup_window_job else {
        return false;
    };
    let Some(snapshot) = state.desktop.host_job_progress(job) else {
        return false;
    };
    let seen = state.backup_window_log_seen;
    for line in snapshot.log.iter().skip(seen) {
        backup_run::apply_backup_progress(
            &mut state.backup_window_vm,
            &mut state.backup_window_pump,
            &BackupProgress {
                current: snapshot.percent as u64,
                total: 100,
                object_name: line.clone(),
                phase: BackupProgressPhase::Writing,
            },
        );
    }
    state.backup_window_log_seen = snapshot.log.len();
    match snapshot.status.as_str() {
        "completed" => {
            backup_run::finish_backup(
                &mut state.backup_window_vm,
                &mut state.backup_window_pump,
                true,
            );
            state.backup_window_job = None;
        }
        "failed" | "stopped" => {
            let message = snapshot
                .log
                .last()
                .cloned()
                .unwrap_or_else(|| snapshot.status.clone());
            backup_run::fail_run(
                &mut state.backup_window_vm,
                &mut state.backup_window_pump,
                &message,
            );
            state.backup_window_job = None;
        }
        _ => tx.wake_after(POLL),
    }
    true
}

/// Open (or focus) the detached Backup window. `prefill` is the
/// connection to preselect, exactly like the React `connectionId` /
/// `database` URL params. Returns false when only the embedded Tools
/// pane can serve the request.
pub(crate) fn open_backup_or_focus(parent: &mut AppState, tx: &mut Tx) -> bool {
    if rune::is_headless() || !parent.supports_tools_backup() {
        return false;
    }
    if let Some(window) = parent.backup_window.as_ref() {
        match window.life.get() {
            Life::Opening => return true,
            Life::Open => {
                window.handle.open();
                return true;
            }
            Life::Failed | Life::Closed => {}
        }
    }
    let Some(port) = parent.desktop.open_backup_window_port() else {
        return false;
    };
    let prefill = parent
        .desktop_connection
        .clone()
        .map(|connection_id| (connection_id, None::<String>));
    let title = with_language(parent.builtin_language(), || t(TITLE_KEY));
    let life = Rc::new(Cell::new(Life::Opening));
    let guard = crate::app::native_sync_window::Lifetime {
        life: life.clone(),
        opener: parent.migration_window_opener.clone(),
    };
    let ready = life.clone();
    let app = App::new(AppSpec {
        min_size: Some(MINIMUM_CLIENT_SIZE),
        fonts: APP_FONTS,
        families: APP_FONT_FAMILIES,
        poll: Some(poll_child),
        ..AppSpec::new(title, DEFAULT_CLIENT_SIZE, AppState::default, view)
    })
    .titlebar(Titlebar::new(TITLEBAR_HEIGHT))
    .init(move || {
        // The lifetime guard rides the child state, so cancellation and
        // teardown stay visible even when on_close has no chance to run.
        let mut state = AppState::default();
        state.backup_window_child_lifetime = Some(guard);
        state.desktop = port;
        state.backup_window_vm = BackupWindowVm::new(false);
        state.backup_window_edits = BackupWindowEdits::new(&state.backup_window_vm);
        let profiles = state.desktop.list_connections().unwrap_or_default();
        let (connections, groups) = backup_connections(&profiles);
        state
            .backup_window_vm
            .apply_connections_loaded(connections, groups);
        if let Some((connection_id, database)) = prefill.as_ref() {
            if let Some(target) = state
                .backup_window_vm
                .take_prefill(Some(connection_id), database.as_deref())
            {
                let preferred = target.preferred_database.clone();
                let connection = target.connection;
                if let SelectConnectionOutcome::NeedsConnect { connection_id } =
                    state.backup_window_vm.begin_select_connection(&connection)
                {
                    select_connection(&mut state, &connection_id, preferred.as_deref());
                }
            }
        }
        state
    })
    .on_quit(|state, _| {
        if let Some(lifetime) = &mut state.backup_window_child_lifetime {
            lifetime.opener = None;
        }
    })
    .on_close(|state, _| {
        // Retire the port before returning focus to the opener.
        state.desktop = Box::new(datazen_ui_api::UnimplementedAdapter);
        if let Some(lifetime) = state.backup_window_child_lifetime.take() {
            let previous = lifetime.life.replace(Life::Closed);
            if previous == Life::Open {
                if let Some(opener) = &lifetime.opener {
                    opener.focus();
                }
            }
        }
    });

    let app_handle = app.handle();
    let handle = rune::open_window(
        WindowSpec::from_app(WINDOW_KEY, app)
            .on_created(|window| window.center())
            .on_ready(move |_| {
                if ready.get() == Life::Opening {
                    ready.set(Life::Open);
                }
            }),
    );
    parent.backup_window = Some(OpenWindow {
        handle,
        app: app_handle,
        life,
    });
    tx.wake_after(POLL);
    true
}

/// The main window's side of the singleton: settle the slot when the
/// child failed or closed, and fall back to the embedded Tools pane on
/// a failed open from the same origin.
pub(crate) fn poll_backup_window(parent: &mut AppState, tx: &mut Tx) -> bool {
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

fn poll_child(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let deliveries = state.desktop.poll_jobs();
    let mut dirty = !deliveries.is_empty();
    for delivery in deliveries {
        state.deliver_host_job(delivery);
    }
    dirty |= poll_backup_job(state, tx);
    if let Some((expires, request)) = state.backup_window_copied_at {
        if now >= expires {
            state.backup_window_log.expire_copy_feedback(request);
            state.backup_window_copied_at = None;
            dirty = true;
        } else {
            tx.wake_after(Duration::from_millis(100));
        }
    }
    dirty
}

fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    with_language(state.builtin_language(), || {
        let dark = match state.theme_mode() {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => cx.system_dark(),
        };
        let window = BackupWindow::new(state.backup_window_vm.clone(), &state.backup_window_edits)
            .on_select_connection(|state: &mut AppState, conn: BackupConnection| {
                if let SelectConnectionOutcome::NeedsConnect { connection_id } =
                    state.backup_window_vm.begin_select_connection(&conn)
                {
                    select_connection(state, &connection_id, None);
                }
            })
            .on_select_database(|state: &mut AppState, database: String| {
                state.backup_window_vm.selected_db = Some(database);
            })
            .on_toggle_group(|state: &mut AppState, group: String| {
                state.backup_window_vm.toggle_group(&group);
            })
            .on_toggle_option(|state: &mut AppState, option: String| {
                state.backup_window_vm.toggle_option(&option);
            })
            .on_toggle_dropdown(|state: &mut AppState| {
                state.backup_window_vm.option_dropdown_open =
                    !state.backup_window_vm.option_dropdown_open;
            })
            .on_close_dropdown(|state: &mut AppState| {
                state.backup_window_vm.option_dropdown_open = false;
            })
            .on_toggle_compress(|state: &mut AppState| {
                state.backup_window_vm.compress_gzip = !state.backup_window_vm.compress_gzip;
            })
            .on_start_backup(|state: &mut AppState, tx: &mut Tx| start_backup(state, tx))
            .on_copy_log(|state: &mut AppState, tx: &mut Tx| copy_log(state, tx))
            .log_copied(state.backup_window_log.copied)
            .log_auto_scroll(state.backup_window_log.auto_scroll)
            .on_file_name_edit(|state: &mut AppState| state.backup_window_edits.file_name_edit())
            .on_search_conn_edit(|state: &mut AppState| {
                state.backup_window_edits.search_conn_edit()
            })
            .on_search_db_edit(|state: &mut AppState| state.backup_window_edits.search_db_edit());
        window.build(dark)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::DesktopAdapter;
    use rune::{Env, Runtime};

    struct Portless;
    impl DesktopAdapter for Portless {
        fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
            Ok(Vec::new())
        }
        fn supports_native_transfer(&self) -> bool {
            true
        }
        fn supports_native_backup(&self) -> bool {
            true
        }
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&datazen_ui_api::ColumnSort>,
            _: Option<&datazen_ui_api::ColumnFilter>,
        ) -> Result<datazen_ui_api::TablePage, String> {
            Err("unused".into())
        }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err("unused".into())
        }
    }

    #[test]
    fn backup_window_sizes_match_the_react_reference() {
        assert_eq!(WINDOW_KEY, "backup-singleton");
        assert_eq!(DEFAULT_CLIENT_SIZE, (750.0, 520.0));
        assert_eq!(MINIMUM_CLIENT_SIZE, (600.0, 400.0));
        assert!(DEFAULT_CLIENT_SIZE.0 >= MINIMUM_CLIENT_SIZE.0);
        assert!(DEFAULT_CLIENT_SIZE.1 >= MINIMUM_CLIENT_SIZE.1);
    }

    #[test]
    fn detached_backup_needs_a_port_and_keeps_the_embedded_fallback() {
        let mut state = AppState::default();
        state.desktop = Box::new(Portless);
        assert!(!open_backup_or_focus(&mut state, &mut Tx::default()));
        assert!(state.backup_window.is_none());
        state.open_native_backup_tool();
        assert!(state.native_tools_backup_open);
    }

    #[test]
    fn child_state_mounts_the_ported_three_column_window() {
        for size in [DEFAULT_CLIENT_SIZE, MINIMUM_CLIENT_SIZE] {
            let mut child = AppState::default();
            child.desktop = Box::new(Portless);
            child.backup_window_vm = BackupWindowVm::new(false);
            child.backup_window_edits = BackupWindowEdits::new(&child.backup_window_vm);
            let (connections, groups) = backup_connections(&[]);
            child
                .backup_window_vm
                .apply_connections_loaded(connections, groups);
            let mut rt = Runtime::new(child, view, size, Env::new(false, 1.0));
            for _ in 0..20 {
                rt.frame(1.0 / 60.0);
            }
            let nodes = rt.elements();
            let has = |key: &str| {
                nodes
                    .iter()
                    .any(|n| !n.exiting && n.key.as_deref() == Some(key))
            };
            assert!(has("backup-window") && has("backup-window-chrome"));
            assert!(has("backup-file-name-row"));
            assert!(!has("datazen-rail") && !has("native-transfer"));
        }
    }
}
