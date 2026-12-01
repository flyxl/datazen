//! The Navigator toolbar's formally ported connection-share dialog and native
//! save chooser. The view never serializes profiles or receives credentials.

use std::time::Duration;

use datazen_ui_api::native_connection_export::{Delivery, Failure, Request};
use rune::{El, FileDialogOptions, FileDialogResult, TextEdit, Tx};

use crate::components::connection::{
    connection_share_dialog::{ImportSource, ShareAction, ShareEvent, ShareMode},
    connection_share_dialog_host::{ConnectionShareDialogHost, HostView, ShareHostPort},
};
use crate::{
    i18n::{t, with_language},
    state_def::AppState,
};

const POLL_INTERVAL: Duration = Duration::from_millis(25);

#[derive(Default)]
pub(crate) struct Slot {
    host: ConnectionShareDialogHost,
    writing: bool,
    copied_until: Option<f64>,
}

pub(crate) fn active(state: &AppState) -> bool {
    let host = &state.navigator_connection_export.host;
    host.share.open || host.message.open
}

pub(crate) fn open(state: &mut AppState) {
    if active(state) || !state.desktop.supports_native_connection_export() {
        return;
    }
    state.navigator_connection_menu = None;
    state.navigator_table_structure_menu = None;
    let host = &mut state.navigator_connection_export.host;
    let epoch = host.share.epoch;
    host.open(ShareMode::Export, ImportSource::File);
    host.share.epoch = epoch;
}

fn close(state: &mut AppState) {
    let slot = &mut state.navigator_connection_export;
    slot.host.close();
    slot.host.share.submitting = false;
    slot.host.share.password = TextEdit::default();
    slot.host.share.confirm_password = TextEdit::default();
}

fn action(state: &mut AppState, action: ShareAction, tx: &mut Tx) {
    let share = &mut state.navigator_connection_export.host.share;
    if !share.open || share.submitting {
        return;
    }
    let ShareAction::ExportSubmit { date } = action else {
        if action == ShareAction::Close {
            close(state);
        }
        return;
    };
    let Some(request) = share.begin_export(&date) else {
        return;
    };
    share.password = TextEdit::default();
    share.confirm_password = TextEdit::default();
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

fn destination(
    state: &mut AppState,
    epoch: u64,
    password: String,
    result: FileDialogResult,
    tx: &mut Tx,
) {
    let share = &state.navigator_connection_export.host.share;
    if !share.open || !share.submitting || share.epoch != epoch {
        return;
    }
    let destination = match result {
        Ok(Some(path)) => path,
        Ok(None) => {
            close(state);
            return;
        }
        Err(_) => {
            deliver(
                state,
                Delivery {
                    epoch,
                    result: Err(Failure::Unavailable),
                },
            );
            return;
        }
    };
    match state.desktop.begin_native_connection_export(Request {
        epoch,
        destination,
        password,
    }) {
        Ok(()) => {
            state.navigator_connection_export.writing = true;
            tx.wake_after(POLL_INTERVAL);
        }
        Err(failure) => deliver(
            state,
            Delivery {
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

fn deliver(state: &mut AppState, delivery: Delivery) {
    let share = &state.navigator_connection_export.host.share;
    if !share.open || !share.submitting || share.epoch != delivery.epoch {
        return;
    }
    let mut host = std::mem::take(&mut state.navigator_connection_export.host);
    with_language(state.builtin_language(), || {
        let result = delivery.result.map_err(|failure| match failure {
            Failure::InvalidPassword => t("connShare.passwordRequired").to_owned(),
            _ => t("common.exportFailed").to_owned(),
        });
        host.apply_event(
            ShareEvent::Exported {
                epoch: delivery.epoch,
                result,
            },
            t("common.exportFailed"),
            state,
        );
    });
    state.navigator_connection_export.host = host;
    state.navigator_connection_export.writing = false;
}

pub(crate) fn poll(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let dirty = state
        .navigator_connection_export
        .copied_until
        .is_some_and(|until| until <= now);
    if dirty {
        state.navigator_connection_export.copied_until = None;
    }
    if !state.navigator_connection_export.writing {
        return dirty;
    }
    if let Some(delivery) = state.desktop.poll_native_connection_export() {
        deliver(state, delivery);
        return true;
    }
    tx.wake_after(POLL_INTERVAL);
    dirty
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let slot = &state.navigator_connection_export;
    HostView::new(
        &slot.host,
        |s: &mut AppState| &mut s.navigator_connection_export.host.share.password,
        |s| &mut s.navigator_connection_export.host.share.confirm_password,
        |s| &mut s.navigator_connection_export.host.share.import.password,
        |s| &mut s.navigator_connection_export.host.share.import.data_path,
    )
    .on_action_tx(|state, event, tx| {
        with_language(state.builtin_language(), || action(state, event, tx));
    })
    .copied(slot.copied_until.is_some())
    .on_message_close(|s| {
        s.navigator_connection_export.host.close_message();
        s.navigator_connection_export.copied_until = None;
    })
    .on_copy(|s, tx| {
        s.navigator_connection_export.copied_until = Some(tx.clock() + 1.5);
    })
    .build(dark, layer);
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::DesktopAdapter;
    use rune::{Env, FileDialogKind, Runtime};
    use std::{cell::Cell, rc::Rc};

    struct ExportAdapter {
        requests: Rc<Cell<u32>>,
        reply: Option<Delivery>,
    }

    impl DesktopAdapter for ExportAdapter {
        fn list_connections(&mut self) -> Result<Vec<datazen_ui_api::ConnectionProfile>, String> {
            Ok(Vec::new())
        }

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
            let share = &mut rt.state.navigator_connection_export.host.share;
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
                .navigator_connection_export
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
