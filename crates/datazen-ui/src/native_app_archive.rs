use std::{path::PathBuf, time::Duration};

use datazen_ui_api::native_app_archive::{Failure, Outcome, Request};
use rune::{text, El, FileDialogOptions, Tx};

use crate::{
    i18n::{t, with_language},
    state_def::AppState,
    ui::{
        confirm_dialog::{ConfirmDialog, ConfirmKind},
        dialog::Dialog,
        kit::kit,
        result_message::MessageKind,
    },
};

crate::state_macros::named_enum! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum Intent {
        Export => "common.exportAppData",
        Import => "common.importAppData",
        BackupKey => "appData.backupKeyTitle",
    }
    fn title;
}

#[derive(Default)]
enum Phase {
    #[default]
    Idle,
    Picking,
    Confirming(PathBuf),
    AfterExport,
    ConfirmBackupKey,
    Working(Intent),
    Restarting,
}

#[derive(Default)]
pub(crate) struct ArchiveDialog {
    phase: Phase,
    picker_epoch: u64,
}

pub(crate) fn active(state: &AppState) -> bool {
    !matches!(state.shell.app_archive.phase, Phase::Idle)
}

pub(crate) fn choose(state: &mut AppState, intent: Intent, tx: &mut Tx) {
    if active(state)
        || state.app_approval_active()
        || crate::native_result_message::active(state)
        || state.shell.running_close_request.is_some()
        || state.query.sql_close_request.is_some()
        || !state.desktop.supports_native_app_archive()
    {
        return;
    }
    let mut options = FileDialogOptions {
        title: with_language(state.builtin_language(), || t(intent.title()).to_owned()),
        ..Default::default()
    };
    options = if intent == Intent::BackupKey {
        options.filter("Encryption Key", &["key"])
    } else {
        options.filter("ZIP", &["zip"])
    };
    state.shell.app_archive.phase = Phase::Picking;
    state.shell.app_archive.picker_epoch = state.shell.app_archive.picker_epoch.wrapping_add(1);
    let epoch = state.shell.app_archive.picker_epoch;
    let answer = move |state: &mut AppState, result: rune::FileDialogResult, _: &mut Tx| {
        if state.shell.app_archive.picker_epoch != epoch
            || !matches!(state.shell.app_archive.phase, Phase::Picking)
        {
            return;
        }
        state.shell.app_archive.phase = Phase::Idle;
        match result {
            Ok(None) if intent == Intent::BackupKey => {
                state.desktop.discard_native_app_archive_key_backup()
            }
            Ok(None) => {}
            Ok(Some(destination)) if intent == Intent::BackupKey => {
                start(state, intent, Request::BackupKey { destination });
            }
            Ok(Some(destination)) if intent == Intent::Export => {
                start(state, intent, Request::Export { destination });
            }
            Ok(Some(source)) => state.shell.app_archive.phase = Phase::Confirming(source),
            Err(_) => {
                if intent == Intent::BackupKey {
                    state.desktop.discard_native_app_archive_key_backup();
                }
                show_failure(state, intent, Failure::Unavailable);
            }
        }
    };
    match intent {
        Intent::Export => {
            options.file_name = Some("datazen-app-data.zip".into());
            tx.save_file(options, answer);
        }
        Intent::Import => tx.open_file(options, answer),
        Intent::BackupKey => {
            options.file_name = Some("datazen.key".into());
            tx.save_file(options, answer);
        }
    }
}

fn start(state: &mut AppState, intent: Intent, request: Request) {
    match state.desktop.begin_native_app_archive(request) {
        Ok(()) => state.shell.app_archive.phase = Phase::Working(intent),
        Err(error) => show_failure(state, intent, error),
    }
}

fn show_success(state: &mut AppState, key: &str) {
    let message = with_language(state.builtin_language(), || t(key).to_owned());
    state.show_result_message(MessageKind::Success, message);
}

fn show_failure(state: &mut AppState, intent: Intent, error: Failure) {
    let key = match error {
        Failure::InvalidArchive => "appData.nativeInvalidArchive",
        Failure::KeyUnavailable => "appData.nativeKeyUnavailable",
        Failure::PathInsideProfile => "appData.nativeInsideProfile",
        Failure::Unavailable if intent == Intent::Export => "common.exportFailed",
        Failure::Unavailable if intent == Intent::BackupKey => "appData.backupKeyFailed",
        Failure::Unavailable => "common.importFailed",
    };
    let message = with_language(state.builtin_language(), || t(key).to_owned());
    state.show_result_message(MessageKind::Error, message);
}

pub(crate) fn poll(state: &mut AppState, tx: &mut Tx) -> bool {
    if let Some(restored) = state.desktop.take_native_app_archive_restore() {
        match restored {
            Ok(()) => show_success(state, "appData.nativeRestored"),
            Err(error) => show_failure(state, Intent::Import, error),
        }
        return true;
    }
    if matches!(state.shell.app_archive.phase, Phase::AfterExport)
        && !crate::native_result_message::active(state)
    {
        state.shell.app_archive.phase = Phase::ConfirmBackupKey;
        return true;
    }
    let Phase::Working(intent) = state.shell.app_archive.phase else {
        return false;
    };
    let Some(result) = state.desktop.poll_native_app_archive() else {
        tx.wake_after(Duration::from_millis(40));
        return false;
    };
    state.shell.app_archive.phase = Phase::Idle;
    match result {
        Ok(Outcome::Exported { key_available }) => {
            show_success(state, "appData.exportSuccess");
            if key_available {
                state.shell.app_archive.phase = Phase::AfterExport;
            }
        }
        Ok(Outcome::KeySaved) => show_success(state, "appData.backupKeySaved"),
        Ok(Outcome::RestoreQueued) => {
            state.shell.app_archive.phase = Phase::Restarting;
            tx.relaunch();
        }
        Err(error) => show_failure(state, intent, error),
    }
    true
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    match &state.shell.app_archive.phase {
        Phase::Confirming(_) => ConfirmDialog::new(
            "app-data-restore-confirm",
            t("common.importAppData"),
            t("appData.nativeImportConfirm"),
        )
        .desktop_warning_style()
        .on_confirm(|state: &mut AppState| {
            if !matches!(state.shell.app_archive.phase, Phase::Confirming(_)) {
                return;
            }
            if let Phase::Confirming(source) = std::mem::take(&mut state.shell.app_archive.phase) {
                start(state, Intent::Import, Request::RestoreOnRestart { source });
            }
        })
        .on_cancel(|state: &mut AppState| {
            if matches!(state.shell.app_archive.phase, Phase::Confirming(_)) {
                state.shell.app_archive.phase = Phase::Idle;
            }
        })
        .build(dark, layer),
        Phase::ConfirmBackupKey => ConfirmDialog::new(
            "app-data-backup-key-confirm",
            t("appData.backupKeyTitle"),
            t("appData.backupKeyMessage"),
        )
        .kind(ConfirmKind::Info)
        .confirm_label(t("common.save"))
        .desktop_layout()
        .on_confirm_tx(|state: &mut AppState, tx| {
            if matches!(state.shell.app_archive.phase, Phase::ConfirmBackupKey) {
                state.shell.app_archive.phase = Phase::Idle;
                choose(state, Intent::BackupKey, tx);
            }
        })
        .on_cancel(|state: &mut AppState| {
            if matches!(state.shell.app_archive.phase, Phase::ConfirmBackupKey) {
                state.shell.app_archive.phase = Phase::Idle;
                state.desktop.discard_native_app_archive_key_backup();
            }
        })
        .build(dark, layer),
        Phase::Working(_) | Phase::Restarting => {
            let (intent, status) = match &state.shell.app_archive.phase {
                Phase::Working(intent) => (*intent, "common.loading"),
                _ => (Intent::Import, "appData.nativeRestarting"),
            };
            Dialog::new("app-data-archive-progress", t(intent.title()))
                .open(true)
                .width(384.0)
                .fit()
                .child(text(t(status)).role("status"))
                .on_escape_only(|_: &mut AppState| {})
                .build(kit(dark), layer);
        }
        _ => {}
    }
}
