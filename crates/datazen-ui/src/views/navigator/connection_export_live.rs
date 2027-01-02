
use std::{path::PathBuf, time::Duration};

use datazen_ui_api::{native_connection_export as export, native_connection_import as import};
use rune::{El, FileDialogOptions, FileDialogResult, TextEdit, Tx};

use crate::components::connection::{
    connection_share_dialog::{
        BrowseKind, ImportResult, ImportSource, ShareAction, ShareEvent, ShareMode,
    },
    connection_share_dialog_host::{ConnectionShareDialogHost, HostView, ShareHostPort},
};
use crate::{
    i18n::{t, with_language},
    state_def::AppState,
};

const POLL_INTERVAL: Duration = Duration::from_millis(25);
const PRIMARY: &str = "connection-share-dialog-primary";

#[derive(Default)]
pub(crate) struct Slot {
    host: ConnectionShareDialogHost,
    writing: bool,
    copied_until: Option<f64>,
    opener: Option<String>,
}

pub(crate) fn active(state: &AppState) -> bool {
    let host = &state.connection.navigator_connection_export.host;
    host.share.open || host.message.open
}

pub(crate) fn open(state: &mut AppState) {
    open_export_from(state, "navigator-export");
}

pub(crate) fn open_export_from(state: &mut AppState, opener: impl Into<String>) {
    if state.desktop.supports_native_connection_export() {
        open_share(state, ShareMode::Export, ImportSource::File, opener.into());
    }
}

pub(crate) fn open_import(state: &mut AppState, source: ImportSource, opener: impl Into<String>) {
    open_share(state, ShareMode::Import, source, opener.into());
}

fn open_share(state: &mut AppState, mode: ShareMode, source: ImportSource, opener: String) {
    if active(state) {
        return;
    }
    state.connection.navigator_connection_menu = None;
    state.connection.navigator_table_structure_menu = None;
    let slot = &mut state.connection.navigator_connection_export;
    let epoch = slot.host.share.epoch.wrapping_add(1);
    slot.host.open(mode, source);
    slot.host.share.epoch = epoch;
    slot.opener = Some(opener);
    state.connection.import_dialog_open = mode == ShareMode::Import;
    if let Some((path, found)) = source
        .app_label()
        .and_then(|client| state.desktop.detect_native_connection_import_path(client))
    {
        apply(state, ShareEvent::PathDetected { epoch, path, found });
    }
}

fn clear_passwords(slot: &mut Slot) {
    slot.host.share.password = TextEdit::default();
    slot.host.share.confirm_password = TextEdit::default();
    slot.host.share.import.password = TextEdit::default();
}

pub(crate) fn close_import(state: &mut AppState) {
    if state.connection.import_dialog_open && !state.connection.navigator_connection_export.writing {
        close(state);
    }
}

fn close(state: &mut AppState) {
    let slot = &mut state.connection.navigator_connection_export;
    slot.host.close();
    slot.host.share.submitting = false;
    slot.host.share.import = Default::default();
    clear_passwords(slot);
    state.connection.import_dialog_open = false;
}

fn return_to_opener(state: &mut AppState, tx: &mut Tx) {
    if let Some(opener) = state.connection.navigator_connection_export.opener.take() {
        tx.return_focus(opener, tx.by_keys() || tx.focus_visible());
    }
}

fn action(state: &mut AppState, action: ShareAction, tx: &mut Tx) {
    let slot = &mut state.connection.navigator_connection_export;
    if !slot.host.share.open || slot.writing {
        return;
    }
    let share = &mut slot.host.share;
    if action == ShareAction::Close {
        close(state);
        return_to_opener(state, tx);
        return;
    }
    if share.submitting || share.import.busy() {
        return;
    }
    match action {
        ShareAction::ExportSubmit { date } => {
            let Some(request) = share.begin_export(&date) else {
                return;
            };
            clear_passwords(slot);
            let options = FileDialogOptions {
                title: t("common.exportConnections").to_owned(),
                file_name: Some(request.filename),
                ..Default::default()
            }
            .filter("DataZen", &["datazenconnection"]);
            tx.save_file(options, move |state: &mut AppState, result, tx| {
                destination(state, request.epoch, request.password, result, tx);
            });
        }
        ShareAction::ImportSubmit => match share.begin_import() {
            Some(ShareAction::PickImportFile { epoch }) => pick_import_file(epoch, PRIMARY, tx),
            Some(ShareAction::ImportAtPath {
                epoch,
                password,
                path,
            }) => {
                start_import(
                    state,
                    epoch,
                    import::Source::File(path.into()),
                    password,
                    tx,
                );
            }
            Some(ShareAction::ImportFromApp {
                epoch,
                password,
                path,
                source,
            }) => {
                if let Some(client) = source.app_label() {
                    let source = import::Source::App {
                        client,
                        path: PathBuf::from(path.trim()),
                    };
                    start_import(state, epoch, source, password, tx);
                }
            }
            _ => {}
        },
        ShareAction::ChangeImportFile => {
            share.import.local_error.clear();
            share.import.submitting = true;
            share.epoch = share.epoch.wrapping_add(1);
            pick_import_file(share.epoch, "import-change-file", tx);
        }
        ShareAction::BrowsePath { kind, .. } => {
            share.import.detecting = true;
            share.epoch = share.epoch.wrapping_add(1);
            browse_import_path(share.epoch, kind, tx);
        }
        _ => {}
    }
}

fn pick_import_file(epoch: u64, opener: &'static str, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: t("connShare.chooseImportFile").to_owned(),
        ..Default::default()
    }
    .filter(
        "Connections",
        &[
            "datazenconnection",
            "datazenconnections",
            "json",
            "xml",
            "ncx",
            "tableplusconnection",
            "plist",
            "db",
            "sqlite",
        ],
    );
    tx.open_file(options, move |state: &mut AppState, outcome, tx| {
        if !picker_current(state, ShareMode::Import, epoch) {
            return;
        }
        let result = picked_path(outcome);
        let picked = matches!(&result, Ok(Some(_)));
        apply(state, ShareEvent::FilePicked { epoch, result });
        if !state.connection.navigator_connection_export.host.share.open {
            return;
        }
        let key = if picked { PRIMARY } else { opener };
        tx.return_focus(key, tx.by_keys() || tx.focus_visible());
    });
}

fn browse_import_path(epoch: u64, kind: BrowseKind, tx: &mut Tx) {
    let (title, opener) = match kind {
        BrowseKind::Folder => ("connShare.browseFolder", "import-browse-folder"),
        BrowseKind::File => ("connShare.browseFile", "import-browse-file"),
    };
    let options = FileDialogOptions {
        title: t(title).to_owned(),
        ..Default::default()
    };
    let deliver = move |state: &mut AppState, outcome, tx: &mut Tx| {
        if !picker_current(state, ShareMode::Import, epoch) {
            return;
        }
        let result = match picked_path(outcome) {
            Ok(None) => {
                state
                    .connection.navigator_connection_export
                    .host
                    .share
                    .import
                    .detecting = false;
                tx.return_focus(opener, tx.by_keys() || tx.focus_visible());
                return;
            }
            Ok(Some(path)) => {
                state
                    .connection.navigator_connection_export
                    .host
                    .share
                    .import
                    .local_error
                    .clear();
                Ok(path)
            }
            Err(error) => Err(error),
        };
        apply(state, ShareEvent::PathPicked { epoch, result });
        if state.connection.navigator_connection_export.host.share.open {
            tx.return_focus(opener, tx.by_keys() || tx.focus_visible());
        }
    };
    match kind {
        BrowseKind::Folder => tx.open_folder(options, deliver),
        BrowseKind::File => tx.open_file(options, deliver),
    }
}

fn picked_path(outcome: FileDialogResult) -> Result<Option<String>, String> {
    outcome
        .map_err(|_| String::new())?
        .map(|path| {
            path.into_os_string()
                .into_string()
                .map_err(|_| String::new())
        })
        .transpose()
}

fn picker_current(state: &AppState, mode: ShareMode, epoch: u64) -> bool {
    let share = &state.connection.navigator_connection_export.host.share;
    share.open && share.mode == mode && share.epoch == epoch
}

fn start_import(
    state: &mut AppState,
    epoch: u64,
    source: import::Source,
    password: String,
    tx: &mut Tx,
) {
    clear_passwords(&mut state.connection.navigator_connection_export);
    match state
        .desktop
        .begin_native_connection_import(import::Request {
            epoch,
            source,
            password,
        }) {
        Ok(()) => {
            state.connection.navigator_connection_export.writing = true;
            tx.wake_after(POLL_INTERVAL);
        }
        Err(failure) => deliver_import(
            state,
            import::Delivery {
                epoch,
                result: Err(failure),
            },
        ),
    }
}

fn destination(
    state: &mut AppState,
    epoch: u64,
    password: String,
    result: FileDialogResult,
    tx: &mut Tx,
) {
    if !picker_current(state, ShareMode::Export, epoch) {
        return;
    }
    let destination = match result {
        Ok(Some(path)) => path,
        Ok(None) => {
            close(state);
            return_to_opener(state, tx);
            return;
        }
        Err(_) => {
            deliver_export(
                state,
                export::Delivery {
                    epoch,
                    result: Err(export::Failure::Unavailable),
                },
            );
            return;
        }
    };
    match state
        .desktop
        .begin_native_connection_export(export::Request {
            epoch,
            destination,
            password,
        }) {
        Ok(()) => {
            state.connection.navigator_connection_export.writing = true;
            tx.wake_after(POLL_INTERVAL);
        }
        Err(failure) => deliver_export(
            state,
            export::Delivery {
                epoch,
                result: Err(failure),
            },
        ),
    }
}

impl ShareHostPort for AppState {
    fn refresh_connections(&mut self) {
        self.sync_desktop_connections();
    }
}

fn apply(state: &mut AppState, event: ShareEvent) {
    let share = &state.connection.navigator_connection_export.host.share;
    if !share.open || share.epoch != event.epoch() {
        return;
    }
    let mut host = std::mem::take(&mut state.connection.navigator_connection_export.host);
    let fallback = if host.share.mode == ShareMode::Export {
        "common.exportFailed"
    } else {
        "common.importFailed"
    };
    with_language(state.builtin_language(), || {
        host.apply_event(event, t(fallback), state)
    });
    state.connection.navigator_connection_export.host = host;
    if !state.connection.navigator_connection_export.host.share.open {
        close(state);
        state.connection.navigator_connection_export.writing = false;
    }
}

fn deliver_export(state: &mut AppState, delivery: export::Delivery) {
    let result = delivery.result.map_err(|failure| match failure {
        export::Failure::InvalidPassword => "Password is required".to_owned(),
        _ => String::new(),
    });
    apply(
        state,
        ShareEvent::Exported {
            epoch: delivery.epoch,
            result,
        },
    );
}

fn deliver_import(state: &mut AppState, delivery: import::Delivery) {
    let result = delivery
        .result
        .map(|result| ImportResult {
            imported: result.imported,
            overwritten: result.overwritten,
            groups_added: result.groups_added,
            skipped: result.skipped.unwrap_or_default(),
            source_format: None,
        })
        .map_err(|failure| {
            match failure {
                import::Failure::Read => "Failed to read connection export",
                import::Failure::Empty => "No connection files to import",
                import::Failure::PasswordRequired => {
                    "Password is required for encrypted connection import"
                }
                import::Failure::WrongPassword => "Decryption failed: wrong password",
                import::Failure::Format => "Unrecognized connection import format",
                import::Failure::Unavailable | import::Failure::Write => "",
            }
            .to_owned()
        });
    apply(
        state,
        ShareEvent::Imported {
            epoch: delivery.epoch,
            result,
        },
    );
}

pub(crate) fn poll(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let slot = &mut state.connection.navigator_connection_export;
    let dirty = slot.copied_until.is_some_and(|until| until <= now);
    if dirty {
        slot.copied_until = None;
    }
    if !slot.writing {
        return dirty;
    }
    match slot.host.share.mode {
        ShareMode::Export => {
            if let Some(delivery) = state.desktop.poll_native_connection_export() {
                deliver_export(state, delivery);
                return true;
            }
        }
        ShareMode::Import => {
            if let Some(delivery) = state.desktop.poll_native_connection_import() {
                deliver_import(state, delivery);
                return true;
            }
        }
    }
    tx.wake_after(POLL_INTERVAL);
    dirty
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let slot = &state.connection.navigator_connection_export;
    HostView::new(
        &slot.host,
        |s: &mut AppState| &mut s.connection.navigator_connection_export.host.share.password,
        |s: &mut AppState| &mut s.connection.navigator_connection_export.host.share.confirm_password,
        |s: &mut AppState| &mut s.connection.navigator_connection_export.host.share.import.password,
        |s: &mut AppState| &mut s.connection.navigator_connection_export.host.share.import.data_path,
    )
    .on_action_tx(|state, event, tx| {
        with_language(state.builtin_language(), || action(state, event, tx));
    })
    .copied(slot.copied_until.is_some())
    .on_message_close_tx(|s, tx| {
        s.connection.navigator_connection_export.host.close_message();
        s.connection.navigator_connection_export.copied_until = None;
        return_to_opener(s, tx);
    })
    .on_copy(|s, tx| {
        s.connection.navigator_connection_export.copied_until = Some(tx.clock() + 1.5);
    })
    .build(dark, layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        native_connection_export::{Delivery, Failure, Request},
        DesktopAdapter,
    };
    use rune::{Env, FileDialogKind, Runtime};
    use std::{cell::Cell, rc::Rc};

    struct ExportAdapter {
        requests: Rc<Cell<u32>>,
        reply: Option<Delivery>,
    }

    datazen_ui_api::default_desktop_ports!(ExportAdapter);

    impl datazen_ui_api::ports::ConnectionPort for ExportAdapter {
        fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
            Ok(Vec::new())
        }

        fn supports_native_connection_export(&self) -> bool {
            true
        }

        fn begin_native_connection_export(&mut self, request: Request) -> Result<(), Failure> {
            self.requests.set(self.requests.get() + 1);
            assert_eq!(request.password, "test-share-password");
            assert_eq!(
                request.destination.extension().and_then(|ext| ext.to_str()),
                Some("datazenconnection")
            );
            self.reply = Some(Delivery {
                epoch: request.epoch,
                result: Ok(1),
            });
            Ok(())
        }

        fn poll_native_connection_export(&mut self) -> Option<Delivery> {
            self.reply.take()
        }
    }

    impl datazen_ui_api::ports::TablePort for ExportAdapter {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&datazen_ui_api::ColumnSort>,
            _: Option<&datazen_ui_api::ColumnFilter>,
        ) -> Result<datazen_ui_api::TablePage, String> {
            panic!("connection export must not read table rows")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("connection export must not write table rows")
        }
    }

    impl DesktopAdapter for ExportAdapter {}

    fn tap(rt: &mut Runtime<AppState>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0);
    }

    #[test]
    fn navigator_export_validates_before_picker_and_only_writes_after_confirmation() {
        let requests = Rc::new(Cell::new(0));
        let mut state = AppState::default();
        state.desktop = Box::new(ExportAdapter {
            requests: requests.clone(),
            reply: None,
        });
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            (1280.0, 800.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.poll = Some(crate::app::app_poll);
        rt.frame(0.0);

        tap(&mut rt, "navigator-export");
        tap(&mut rt, "connection-share-dialog-primary");
        assert!(rt.find("connection-share-dialog-password-error").is_some());
        assert!(rt.file_dialog().is_none());
        assert_eq!(requests.get(), 0);

        for confirm in [false, true] {
            if confirm {
                tap(&mut rt, "navigator-export");
            }
            let share = &mut rt.state.connection.navigator_connection_export.host.share;
            share.password = TextEdit::new("test-share-password");
            share.confirm_password = TextEdit::new("test-share-password");
            rt.invalidate();
            rt.frame(0.0);
            tap(&mut rt, "connection-share-dialog-primary");
            let (kind, opts) = rt.file_dialog().expect("native save picker");
            assert_eq!(kind, FileDialogKind::Save);
            assert!(opts
                .file_name
                .as_deref()
                .is_some_and(|name| name.ends_with(".datazenconnection")));
            assert!(rt
                .state
                .connection.navigator_connection_export
                .host
                .share
                .password
                .text
                .is_empty());
            let destination =
                confirm.then(|| std::env::temp_dir().join("native-export.datazenconnection"));
            rt.resolve_file_dialog(destination).unwrap();
            rt.frame(1.0);
            assert_eq!(requests.get(), u32::from(confirm));
            assert!(rt.find("connection-share-dialog").is_none());
            assert_eq!(rt.find("result-message-dialog").is_some(), confirm);
        }
    }
}
