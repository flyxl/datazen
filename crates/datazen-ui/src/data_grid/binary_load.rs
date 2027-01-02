use std::sync::Arc;

use datazen_ui_api::NATIVE_BINARY_CELL_EXTENSIONS;
use rune::{El, FileDialogOptions, Tx};

use super::freeze::{header_lease, HeaderLease};
use crate::{
    i18n::{t, with_language},
    ui::confirm_dialog::{ConfirmDialog, ConfirmKind},
    AppState,
};

const GRID: &str = "data-grid-scroll";
const DIALOG: &str = "table-binary-load-confirm";

#[derive(Clone)]
struct Target {
    lease: HeaderLease,
    row: u32,
    column: u32,
    name: String,
    draft: Option<Arc<[u8]>>,
    nonce: u64,
    ring: bool,
}

enum Phase {
    Picking,
    Confirm { name: String, bytes: Arc<[u8]> },
    Failed(String),
}

#[derive(Default)]
pub(crate) struct State {
    pending: Option<(Target, Phase)>,
}

pub(super) fn offered(state: &AppState, row: u32, column: u32) -> bool {
    state.desktop.supports_native_binary_cell_write()
        && header_lease(state).is_some()
        && state.table.active.grid.binary_edit_source(row, column).is_some()
}

fn owns(state: &AppState, target: &Target) -> bool {
    header_lease(state) == Some(target.lease)
        && state
            .table.active.grid
            .binary_edit_source(target.row, target.column)
            .is_some_and(|(name, _)| name == target.name)
        && state.table.active.grid.staged_binary(target.row, target.column) == target.draft.as_ref()
}

pub(super) fn open(
    state: &mut AppState,
    lease: HeaderLease,
    row: u32,
    column: u32,
    nonce: u64,
    tx: &mut Tx,
) {
    if !offered(state, row, column) || header_lease(state) != Some(lease) {
        return;
    }
    let Some((name, _)) = state.table.active.grid.binary_edit_source(row, column) else {
        return;
    };
    let target = Target {
        lease,
        row,
        column,
        name,
        nonce,
        draft: state.table.active.grid.staged_binary(row, column).cloned(),
        ring: tx.by_keys() || tx.focus_visible(),
    };
    state.table.table_binary_load.pending = Some((target.clone(), Phase::Picking));
    let options = with_language(state.builtin_language(), || {
        FileDialogOptions {
            title: t("dataTable.loadBinaryFromFile").into(),
            ..Default::default()
        }
        .filter(
            t("dataTable.binaryFileFilterName"),
            NATIVE_BINARY_CELL_EXTENSIONS,
        )
    });
    tx.open_file(options, move |state: &mut AppState, answer, tx| {
        if !owns(state, &target)
            || !state
                .table.table_binary_load
                .pending
                .as_ref()
                .is_some_and(|(current, phase)| {
                    current.nonce == nonce && matches!(phase, Phase::Picking)
                })
        {
            return;
        }
        let phase = match answer {
            Ok(None) => {
                state.table.table_binary_load.pending = None;
                tx.return_focus(GRID, target.ring);
                return;
            }
            Ok(Some(path)) => match state.desktop.read_native_binary_cell_file(&path) {
                Ok(bytes) => {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| {
                            with_language(state.builtin_language(), || t("common.file").to_owned())
                        });
                    tx.focus("table-binary-load-confirm-close", target.ring);
                    Phase::Confirm {
                        name,
                        bytes: Arc::from(bytes),
                    }
                }
                Err(error) => Phase::Failed(error),
            },
            Err(_) => Phase::Failed(with_language(state.builtin_language(), || {
                t("dataTable.binaryPickerUnavailable").into()
            })),
        };
        if matches!(phase, Phase::Failed(_)) {
            tx.return_focus(GRID, target.ring);
        }
        state.table.table_binary_load.pending = Some((target.clone(), phase));
    });
}

fn answer(state: &mut AppState, nonce: u64, accept: bool, tx: &mut Tx) {
    if !state
        .table.table_binary_load
        .pending
        .as_ref()
        .is_some_and(|(target, _)| target.nonce == nonce)
    {
        return;
    }
    let Some((target, Phase::Confirm { bytes, .. })) = state.table.table_binary_load.pending.take()
    else {
        return;
    };
    if !owns(state, &target) {
        return;
    }
    if accept {
        state
            .table.active.grid
            .stage_binary_file(target.row, target.column, bytes);
    }
    tx.return_focus(GRID, target.ring || tx.by_keys());
}

pub(crate) fn active(state: &AppState) -> bool {
    state
        .table.table_binary_load
        .pending
        .as_ref()
        .is_some_and(|(target, phase)| !matches!(phase, Phase::Failed(_)) && owns(state, target))
}

pub(crate) fn current_error(state: &AppState) -> Option<&str> {
    let (target, Phase::Failed(error)) = state.table.table_binary_load.pending.as_ref()? else {
        return None;
    };
    owns(state, target).then_some(error.as_str())
}

pub(crate) fn retire_stale(state: &mut AppState) -> bool {
    if state
        .table.table_binary_load
        .pending
        .as_ref()
        .is_some_and(|(target, _)| !owns(state, target))
    {
        state.table.table_binary_load.pending = None;
        return true;
    }
    false
}

pub(crate) fn mount(state: &AppState, dark: bool, layer: &mut Vec<El>) {
    let Some((target, Phase::Confirm { name, bytes })) = state.table.table_binary_load.pending.as_ref()
    else {
        return;
    };
    if !owns(state, target) {
        return;
    }
    let message = format!("{name} · {} {}", bytes.len(), t("detail.bytes"));
    let description = t("dataTable.binaryLoadConfirm").replace("{column}", &target.name);
    let nonce = target.nonce;
    ConfirmDialog::new(DIALOG, t("dataTable.loadBinaryFromFile"), &message)
        .kind(ConfirmKind::Info)
        .desktop_layout()
        .description(&description)
        .on_cancel_tx(move |state, tx| answer(state, nonce, false, tx))
        .on_confirm_tx(move |state, tx| answer(state, nonce, true, tx))
        .build(dark, layer);
}
