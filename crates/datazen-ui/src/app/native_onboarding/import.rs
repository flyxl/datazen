//! The S1 import body's host wiring: the ported `ImportStep` (T177) over the
//! T346 `useConnectionImport` machine. The source picker, the inline import
//! fields and the submit footer, with the first-run window's real seams:
//!
//! - **The machine** is the T346 [`ImportState`] verbatim — the two-step file
//!   flow (the first Submit picks a file, the second imports), the
//!   generation-guarded detection and the password policy. The host drives it
//!   through [`ImportState::step`] and executes the returned effects; the
//!   persistent edit buffers (`ImportVm`'s `TextEdit`s) live in the journey
//!   and sync with the machine's strings at each step boundary (React's
//!   controlled inputs — the hook state is the source, the field holds the
//!   caret).
//! - **DetectPath** runs the kernel's known-config detection (T306's port,
//!   now with the path) on a spare thread and feeds `Detected` back through
//!   the machine's own generation guard.
//! - **BrowsePath** opens the system folder/file dialog for the app-config
//!   path (the child-handle hop — the action seams carry no `Tx`).
//! - **ImportAtPath** is the first-run import's whole verification: the
//!   kernel parse gate plus the read-only database test (the `verify` port,
//!   one shot on a spare thread). Success reports through the machine's
//!   `ImportOk`, whose event dispatches the wizard's `IMPORT_SUCCESS` in
//!   place — exactly React's `handleSuccess`. The durable publish stays
//!   deferred to the commit (the window's documented semantics): the
//!   verified pair is stashed as the commit's proof, and the summary reports
//!   `imported: 1` (the fresh profile has no rows to overwrite).
//! - **ImportFromApp** answers the honest first-run boundary: reading a
//!   client's local config is the main window's import flow, not the
//!   first-run window's (`onboarding.native.importAppUnsupported`) — the
//!   picker still renders every source with its detection checkmark, and
//!   the data-path fields stay live (React parity for everything the window
//!   can honestly do).
//! - **The source switch** rebuilds the machine (React's hook remounts on
//!   the new `source` prop): the step's `on_source_change` slot is the cue.
use std::{path::PathBuf, sync::Arc};

use crate::ui::field::TextField;
use rune::{FileDialogOptions, TextEdit, Tx};

use crate::components::connection::connection_import_fields::{ImportAction, ImportVm};
use crate::components::connection::connection_share_dialog::{
    BrowseKind, ImportResult, ImportSource as MachineSource,
};
use crate::components::connection::use_connection_import::{
    ImportEffect, ImportEvent, ImportInput, ImportState, ImportStrings,
};
use crate::i18n::t;
use crate::views::onboarding::steps::import_step::{
    import_summary, ImportOutcome, ImportStep, ImportStepVm,
};
use crate::views::onboarding::wizard_state::{wizard_reducer, WizardAction};
use crate::views::onboarding::{ImportApp, ImportSource};

use super::{Journey, Proof};

/// A verified import: the kernel-parsed export plus its read-only-tested
/// database — the commit's `Choice::Import` proof — with the summary's
/// source label.
pub struct PickedImport {
    pub name: String,
    pub format: &'static str,
    pub token: Proof,
}

/// The import ports the first-run window owns.
pub struct ImportPorts {
    /// The T346 `ImportAtPath` effect: the kernel parse gate plus the
    /// read-only database test, one shot (the deferred-commit import's
    /// whole verification).
    pub verify: fn(PathBuf, String) -> Result<PickedImport, ()>,
}

/// The import halves the journey owns: the machine, its persistent edit
/// buffers and the verified stash.
pub(super) struct ImportDraft {
    /// S1-import active (the seat's mount flag).
    pub(super) requested: bool,
    /// The T346 machine (the hook's state).
    machine: ImportState,
    /// The machine's edit buffers (the fields' persistent `TextEdit`s —
    /// `to_vm` snapshots lose the caret, so the buffers live here).
    fields: ImportVm,
    /// The verified import (the commit's proof).
    stash: Option<PickedImport>,
    manual_file_active: bool,
    manual_file: TextEdit,
    ports: Option<Arc<ImportPorts>>,
    /// The verify thread's guard (the machine's own generations cover the
    /// detect/browse answers; the import submit carries none, React relies
    /// on unmount — the epoch is the port's equivalent).
    epoch: u64,
}

impl Default for ImportDraft {
    fn default() -> Self {
        Self {
            requested: false,
            machine: ImportState::new(MachineSource::File, false),
            fields: ImportVm::default(),
            stash: None,
            manual_file_active: false,
            manual_file: TextEdit::new(String::new()),
            ports: None,
            epoch: 0,
        }
    }
}

impl ImportDraft {
    pub(super) fn new(ports: ImportPorts) -> Self {
        Self {
            ports: Some(Arc::new(ports)),
            ..Self::default()
        }
    }
}

/// The commit's `Choice::Import` payload: the verified import's proof
/// (cloned — a failed commit must not consume it).
pub(super) fn stash_token(draft: &ImportDraft) -> Option<Proof> {
    draft.stash.as_ref().map(|picked| picked.token.clone())
}

/// React's `ImportStrings` — the three translated strings the hook reads.
fn strings() -> ImportStrings {
    ImportStrings {
        path_required: t("connShare.pathRequired").to_owned(),
        password_required: t("connShare.encryptedImportPasswordRequired").to_owned(),
        import_failed: t("common.importFailed").to_owned(),
        choose_file: t("connShare.chooseImportFile").to_owned(),
        import_action: t("connShare.importAction").to_owned(),
    }
}

/// The share dialog's source enum (the machine's) from the wizard's.
fn machine_source(source: ImportSource) -> MachineSource {
    match source {
        ImportSource::File => MachineSource::File,
        ImportSource::App(ImportApp::Dbeaver) => MachineSource::Dbeaver,
        ImportSource::App(ImportApp::Datagrip) => MachineSource::DataGrip,
        ImportSource::App(ImportApp::Navicat) => MachineSource::Navicat,
        ImportSource::App(ImportApp::Tableplus) => MachineSource::TablePlus,
        ImportSource::App(ImportApp::Dbx) => MachineSource::Dbx,
    }
}

/// The client source id behind a machine source (T306's probe key).
fn source_id(source: MachineSource) -> &'static str {
    match source {
        MachineSource::File => "file",
        MachineSource::Dbeaver => "dbeaver",
        MachineSource::DataGrip => "datagrip",
        MachineSource::Navicat => "navicat",
        MachineSource::TablePlus => "tableplus",
        MachineSource::Dbx => "dbx",
    }
}

/// Reset the import halves for a fresh mount: the machine at the picked
/// source (the wizard's `initialSource`), its detection effect armed. The
/// verified stash SURVIVES — React's import already wrote at submit (the
/// deferred port's write rides the commit), so a remount (the S2 back, a
/// source switch) keeps the proof; only a journey exit ([`leave`]) drops
/// it, and a later verified import replaces it.
pub(super) fn reset(s: &mut Journey, source: ImportSource) {
    s.import.requested = true;
    s.import.manual_file_active = false;
    s.import.manual_file = TextEdit::new(String::new());
    s.import.machine = ImportState::new(machine_source(source), true);
    s.import.fields = ImportVm {
        inline: true,
        ..ImportVm::default()
    };
    s.import.epoch = s.import.epoch.wrapping_add(1);
    drive(s, ImportInput::Enabled(true));
}

pub(super) fn leave(s: &mut Journey) {
    s.import.requested = false;
    s.import.manual_file_active = false;
    s.import.manual_file = TextEdit::new(String::new());
    s.import.epoch = s.import.epoch.wrapping_add(1);
    s.import.machine = ImportState::new(MachineSource::File, false);
    s.import.fields = ImportVm::default();
    s.import.stash = None;
}

/// The S1 import seat: the ported step over the step VM and the machine's
/// snapshot (with the persistent edit buffers), the wizard's import result
/// for the success banner and T306's detected apps for the checkmarks.
pub(super) fn step(s: &Journey, dark: bool) -> rune::El {
    let mut imp = s.import.machine.to_vm(true);
    // The persistent buffers keep the caret; the machine's strings are the
    // value (React's controlled inputs).
    imp.password = s.import.fields.password.clone();
    imp.data_path = s.import.fields.data_path.clone();
    let mut built = ImportStep::<Journey>::new(s.import_vm.clone(), imp)
        .detecting(s.import.machine.detecting())
        .detected_apps(s.detected.detected_apps().to_vec())
        .on_step(|s: &mut Journey| &mut s.import_vm)
        .on_source_change(on_source_change)
        .on_vm(|s: &mut Journey| &mut s.import.fields)
        .on_action(on_action)
        .on_submit(on_submit);
    if s.import.manual_file_active {
        let mut field = TextField::new("onboarding-import-manual-file", &s.import.manual_file)
            .height(36.0)
            .placeholder(t("onboarding.native.importAbsolutePath"))
            .label(t("onboarding.native.importAbsolutePath"));
        if s.import.machine.to_vm(true).busy {
            field = field.disabled(true);
        } else {
            field = field.on_edit(rune::edit_access(|s: &mut Journey| {
                &mut s.import.manual_file
            }));
        }
        built = built.manual_file(field.build(dark));
    }
    if let Some(result) = &s.state.import_result {
        built = built.import_result(result.clone());
    }
    built.build(dark)
}

/// The picker's `setSource` machine half: rebuild the machinery for the new
/// source (React's hook remounts on the `source` prop) — the detection
/// effect re-arms for an app source, the file flow starts clean.
fn on_source_change(s: &mut Journey) {
    reset(s, s.import_vm.source);
}

/// The fields' actions: the browse buttons and the change-file button (the
/// machine's `BrowsePath` / `PickImportFile` arms).
fn on_action(s: &mut Journey, action: ImportAction) {
    match action {
        ImportAction::BrowsePath(kind) => drive(
            s,
            ImportInput::BrowsePath(match kind {
                crate::components::connection::connection_import_fields::BrowseKind::Folder => {
                    BrowseKind::Folder
                }
                crate::components::connection::connection_import_fields::BrowseKind::File => {
                    BrowseKind::File
                }
            }),
        ),
        ImportAction::PickImportFile => drive(s, ImportInput::PickImportFile),
    }
}

/// `imp.submit()`: push the buffers into the machine, then drive `Submit`.
fn on_submit(s: &mut Journey) {
    if !s.import.requested {
        return;
    }
    if s.import.manual_file_active {
        let path = s.import.manual_file.text.trim();
        if !is_absolute_export_path(path) {
            let message = fallback_text(s, "onboarding.native.importAbsolutePathRequired");
            s.import.machine.set_local_error(message);
            return;
        }
        if s.import.machine.selected_file() != Some(path) {
            let path = path.to_owned();
            drive(s, ImportInput::FilePicked(Some(path)));
        }
    }
    s.import
        .machine
        .set_password(s.import.fields.password.text.clone());
    s.import
        .machine
        .set_data_path(s.import.fields.data_path.text.clone());
    drive(s, ImportInput::Submit);
}

fn fallback_text(s: &Journey, key: &str) -> String {
    crate::i18n::with_language(
        s.locale.unwrap_or(datazen_ui_api::BuiltinLanguage::English),
        || t(key).to_owned(),
    )
}

fn is_absolute_export_path(path: &str) -> bool {
    std::path::Path::new(path).is_absolute()
        && !path.chars().any(char::is_control)
        && path.len() <= 4096
}

/// Drive the machine with one input, then execute its effects and deliver
/// its events. The buffer sync brackets the step: the user's edits flow in
/// first (the controlled inputs), the machine's own writes flow back after
/// (the detected/browsed path replaces the buffer's text).
fn drive(s: &mut Journey, input: ImportInput) {
    let before = (
        s.import.machine.data_path().to_owned(),
        s.import.machine.password().to_owned(),
    );
    let step = s.import.machine.step(input, &strings());
    if s.import.machine.data_path() != before.0 {
        s.import.fields.data_path = rune::TextEdit::new(s.import.machine.data_path().to_owned());
    }
    if s.import.machine.password() != before.1 {
        s.import.fields.password = rune::TextEdit::new(s.import.machine.password().to_owned());
    }
    for effect in step.effects {
        run_effect(s, effect);
    }
    for event in step.events {
        deliver_event(s, event);
    }
}

/// Execute one machine effect through the first-run ports.
fn run_effect(s: &mut Journey, effect: ImportEffect) {
    match effect {
        ImportEffect::DetectPath { source, generation } => detect_path(s, source, generation),
        ImportEffect::BrowsePath {
            kind,
            source: _,
            generation,
        } => browse_path(s, kind, generation),
        ImportEffect::PickImportFile => pick_import_file(s),
        ImportEffect::ImportAtPath { password, file } => import_at_path(s, password, file),
        ImportEffect::ImportFromApp {
            source: _,
            password: _,
            data_path: _,
        } => {
            // The honest first-run boundary: reading a client's local config
            // is the main window's import flow. The machine's `ImportFailed`
            // would map the message through the IPC error table, so the
            // boundary message lands as the local error directly.
            s.import
                .machine
                .set_local_error(t("onboarding.native.importAppUnsupported").to_owned());
        }
    }
}
/// Deliver one machine event: the success dispatches the wizard's
/// `IMPORT_SUCCESS` in place (React's `handleSuccess` → `onImported`); the
/// error's local line is already set by the machine.
fn deliver_event(s: &mut Journey, event: ImportEvent) {
    match event {
        ImportEvent::Success(result) => dispatch_import_success(s, result),
        ImportEvent::Error(_) => {}
    }
}

/// React's `handleSuccess`: the summary (the backend's format name when it
/// reports one, else the picker's label) rides the wizard's in-place
/// `IMPORT_SUCCESS` — step 1 stays until the footer's Continue.
fn dispatch_import_success(s: &mut Journey, result: ImportResult) {
    let outcome = ImportOutcome {
        imported: result.imported as u32,
        overwritten: result.overwritten as u32,
        source_format: result.source_format,
    };
    let summary = import_summary(s.import_vm.source, &outcome);
    s.state = wizard_reducer(&s.state, &WizardAction::ImportSuccess { result: summary });
}

/// The detection effect (T306's port with the path) on a spare thread; the
/// answer rides the machine's own generation guard. Without the detect port
/// or the child handle the effect degrades to `DetectFailed` (nothing
/// detected) — the honest arm, never a stuck `detecting` flag.
fn detect_path(s: &mut Journey, source: MachineSource, generation: u64) {
    let (Some(detect), Some(child)) = (s.detect.clone(), s.child.clone()) else {
        drive(s, ImportInput::DetectFailed { generation });
        return;
    };
    let id = source_id(source).to_owned();
    let _ = std::thread::Builder::new()
        .name("onboarding-import-detect".into())
        .spawn(move || {
            let found = detect(&id);
            child.update(move |s: &mut Journey, _| deliver_detected(s, generation, found));
        });
}

/// The detection thread's delivery (the machine's generation guard is the
/// staleness check — a stale answer is ignored by `Detected` itself).
fn deliver_detected(s: &mut Journey, generation: u64, found: Option<String>) {
    if !s.import.requested {
        return;
    }
    match found {
        Some(path) => drive(
            s,
            ImportInput::Detected {
                path,
                found: true,
                generation,
            },
        ),
        None => drive(s, ImportInput::DetectFailed { generation }),
    }
}

/// The app-config path browse: the folder (or file) dialog, answered through
/// the machine's generation guard. The dialog request itself hops through
/// the child handle (the action seams carry no `Tx`).
fn browse_path(s: &mut Journey, kind: BrowseKind, generation: u64) {
    let Some(child) = s.child.clone() else { return };
    let title = t("onboarding.native.importBrowseFolderTitle").to_owned();
    let _ = std::thread::Builder::new()
        .name("onboarding-import-browse".into())
        .spawn(move || {
            child.update(move |s: &mut Journey, tx: &mut Tx| {
                if !s.import.requested {
                    return;
                }
                let options = FileDialogOptions {
                    title,
                    ..Default::default()
                };
                let answer = move |s: &mut Journey, reply: rune::FileDialogResult, _: &mut Tx| {
                    if !s.import.requested {
                        return;
                    }
                    match reply {
                        Ok(Some(path)) => drive(
                            s,
                            ImportInput::BrowsePicked {
                                path: path.to_string_lossy().into_owned(),
                                generation,
                            },
                        ),
                        Ok(None) => {}
                        Err(error) => drive(
                            s,
                            ImportInput::BrowseFailed {
                                raw: error.to_string(),
                                generation,
                            },
                        ),
                    }
                };
                match kind {
                    BrowseKind::Folder => tx.open_folder(options, answer),
                    BrowseKind::File => tx.open_file(options, answer),
                }
            });
        });
}

/// The file flow's first Submit: the connection-export picker. A pick feeds
/// `FilePicked` (the machine stores the file); a cancelled dialog reports
/// `None` (React's `FilePicked(null)` arm).
fn pick_import_file(s: &mut Journey) {
    let Some(child) = s.child.clone() else { return };
    let title = t("onboarding.native.importPickTitle").to_owned();
    let epoch = s.import.epoch;
    let _ = std::thread::Builder::new()
        .name("onboarding-import-pick".into())
        .spawn(move || {
            child.update(move |s: &mut Journey, tx: &mut Tx| {
                if !s.import.requested || s.import.epoch != epoch {
                    return;
                }
                let options = FileDialogOptions {
                    title,
                    ..Default::default()
                }
                .filter(
                    "Connection exports",
                    &[
                        "json",
                        "datazenconnection",
                        "datazenconnections",
                        "tableplusconnection",
                    ],
                );
                tx.open_file(options, move |s: &mut Journey, reply, _| {
                    if !s.import.requested || s.import.epoch != epoch {
                        return;
                    }
                    match reply {
                        Ok(path) => {
                            if path.is_some() {
                                s.import.manual_file_active = false;
                                s.import.manual_file = TextEdit::new(String::new());
                            }
                            drive(
                                s,
                                ImportInput::FilePicked(
                                    path.map(|path| path.to_string_lossy().into_owned()),
                                ),
                            );
                        }
                        Err(_) => {
                            s.import.manual_file_active = true;
                            s.import.manual_file = TextEdit::new(String::new());
                            drive(s, ImportInput::FilePickFailed(String::new()));
                            let message =
                                fallback_text(s, "onboarding.native.importPickerUnavailable");
                            s.import.machine.set_local_error(message);
                        }
                    }
                });
            });
        });
}

/// The file flow's second Submit: the one-shot verification (the kernel
/// parse gate plus the read-only database test) on a spare thread. The
/// epoch guard drops a late answer the form no longer waits for; without
/// the child handle the flow degrades to the machine's `ImportFailed`.
fn import_at_path(s: &mut Journey, password: String, file: String) {
    let (Some(ports), Some(child)) = (s.import.ports.clone(), s.child.clone()) else {
        drive(s, ImportInput::ImportFailed(String::new()));
        return;
    };
    s.import.epoch = s.import.epoch.wrapping_add(1);
    let epoch = s.import.epoch;
    let path = PathBuf::from(file);
    let _ = std::thread::Builder::new()
        .name("onboarding-import-verify".into())
        .spawn(move || {
            let result = (ports.verify)(path, password);
            child.update(move |s: &mut Journey, _| deliver_verify(s, epoch, result));
        });
}

/// The verify thread's delivery: success stashes the proof and reports
/// `ImportOk` (whose event dispatches the in-place `IMPORT_SUCCESS`); a
/// rejection feeds the machine's `ImportFailed` (the generic IPC-failure
/// message, exactly React's catch arm).
fn deliver_verify(s: &mut Journey, epoch: u64, result: Result<PickedImport, ()>) {
    if s.import.epoch != epoch || !s.import.requested {
        return;
    }
    match result {
        Ok(picked) => {
            let found = ImportResult {
                imported: 1,
                overwritten: 0,
                groups_added: 0,
                skipped: Vec::new(),
                source_format: Some(picked.format.to_owned()),
            };
            s.import.stash = Some(picked);
            s.import.manual_file_active = false;
            s.import.manual_file = TextEdit::new(String::new());
            drive(s, ImportInput::ImportOk(found));
        }
        Err(()) => drive(s, ImportInput::ImportFailed(String::new())),
    }
}

#[cfg(test)]
#[test]
fn manual_export_path_is_absolute_and_bounded() {
    assert!(!is_absolute_export_path(""));
    assert!(!is_absolute_export_path("relative/export.json"));
    assert!(!is_absolute_export_path(&format!(
        "{}/bad\nexport.json",
        std::env::temp_dir().display()
    )));
    let valid = std::env::temp_dir().join("export with spaces.json");
    assert!(is_absolute_export_path(valid.to_str().unwrap()));
    assert!(!is_absolute_export_path(
        &valid.join("a".repeat(4096)).to_string_lossy()
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::onboarding::wizard_state::WizardState;
    use crate::views::onboarding::{Entry, Step};

    fn import_journey(ports: ImportPorts) -> Journey {
        let mut s = Journey {
            state: WizardState {
                step: Step::S1,
                entry: Entry::Import,
                ..WizardState::initial()
            },
            ..Journey::default()
        };
        s.import = ImportDraft::new(ports);
        s
    }

    fn ok_ports() -> ImportPorts {
        ImportPorts {
            verify: |_, _| {
                Ok(PickedImport {
                    name: "Local DB".to_owned(),
                    format: "DBX",
                    token: std::sync::Arc::new(()),
                })
            },
        }
    }

    #[test]
    fn a_verified_import_dispatches_import_success_in_place() {
        let mut s = import_journey(ok_ports());
        reset(&mut s, ImportSource::File);
        // The two-step file flow: the pick stores the file, the submit emits
        // the `ImportAtPath` effect (its thread needs the runloop, so the
        // unit journey answers the delivery directly — the verify port's
        // stub result).
        drive(
            &mut s,
            ImportInput::FilePicked(Some("/tmp/export.json".to_owned())),
        );
        assert_eq!(s.import.machine.selected_file(), Some("/tmp/export.json"));
        drive(&mut s, ImportInput::Submit);
        let picked = PickedImport {
            name: "Local DB".to_owned(),
            format: "DBX",
            token: std::sync::Arc::new(()),
        };
        let epoch = s.import.epoch;
        deliver_verify(&mut s, epoch, Ok(picked));
        assert_eq!(s.state.step, Step::S1, "IMPORT_SUCCESS reports in place");
        let summary = s.state.import_result.as_ref().unwrap();
        assert_eq!(summary.imported, 1);
        assert_eq!(
            summary.source, "DBX",
            "the backend's format name is the summary's source"
        );
        assert!(s.import.stash.is_some(), "the commit's proof is stashed");
        assert!(s.state.can_continue_from_step_one());
    }

    #[test]
    fn a_rejected_export_fails_without_dispatching() {
        let mut s = import_journey(ImportPorts {
            verify: |_, _| Err(()),
        });
        reset(&mut s, ImportSource::File);
        drive(
            &mut s,
            ImportInput::FilePicked(Some("/tmp/export.json".to_owned())),
        );
        drive(&mut s, ImportInput::Submit);
        let epoch = s.import.epoch;
        deliver_verify(&mut s, epoch, Err(()));
        assert!(s.state.import_result.is_none());
        assert!(!s.import.machine.local_error().is_empty());
        assert!(!s.state.can_continue_from_step_one());
    }

    #[test]
    fn a_stale_verify_delivery_cannot_hijack_a_fresh_form() {
        let mut s = import_journey(ok_ports());
        reset(&mut s, ImportSource::File);
        drive(
            &mut s,
            ImportInput::FilePicked(Some("/tmp/export.json".to_owned())),
        );
        // The form moved on (a reset bumps the epoch) — the late answer drops.
        reset(&mut s, ImportSource::File);
        let stale_epoch = s.import.epoch.wrapping_sub(1);
        deliver_verify(
            &mut s,
            stale_epoch,
            Ok(PickedImport {
                name: "Local DB".to_owned(),
                format: "DBX",
                token: std::sync::Arc::new(()),
            }),
        );
        assert!(s.state.import_result.is_none());
        assert!(s.import.stash.is_none());
    }

    #[test]
    fn the_app_source_answers_the_honest_boundary() {
        let mut s = import_journey(ok_ports());
        reset(&mut s, ImportSource::App(ImportApp::Dbeaver));
        assert!(s.import.machine.app_import());
        // The detect thread needs the runloop; the delivery lands directly.
        deliver_detected(&mut s, 1, Some("/home/user/.dbeaver".into()));
        assert!(!s.import.machine.detecting());
        assert_eq!(s.import.machine.data_path(), "/home/user/.dbeaver");
        assert_eq!(s.import.fields.data_path.text, "/home/user/.dbeaver");
        s.import
            .machine
            .set_data_path("/home/user/.dbeaver".to_owned());
        drive(&mut s, ImportInput::Submit);
        assert_eq!(
            s.import.machine.local_error(),
            t("onboarding.native.importAppUnsupported")
        );
        assert!(s.state.import_result.is_none());
    }

    #[test]
    fn the_password_policy_gates_the_encrypted_export() {
        let mut s = import_journey(ok_ports());
        reset(&mut s, ImportSource::File);
        drive(
            &mut s,
            ImportInput::FilePicked(Some("/tmp/export.datazenconnection".to_owned())),
        );
        drive(&mut s, ImportInput::Submit);
        assert_eq!(
            s.import.machine.local_error(),
            t("connShare.encryptedImportPasswordRequired"),
            "the machine refuses the encrypted export without a password"
        );
        assert!(s.state.import_result.is_none());
    }
}
