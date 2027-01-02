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
use crate::views::onboarding::steps::import_step::{import_summary, ImportOutcome, ImportStep};
use crate::views::onboarding::wizard_state::{wizard_reducer, WizardAction};
use crate::views::onboarding::{ImportApp, ImportSource};

use super::{Journey, Proof};

pub struct PickedImport {
    pub name: String,
    pub format: &'static str,
    pub token: Proof,
}

pub struct ImportPorts {
    pub verify: fn(PathBuf, String) -> Result<PickedImport, ()>,
}

crate::state_macros::state_with_defaults! {
    pub(super) struct ImportDraft {
        pub(super) requested: bool,
        machine: ImportState = ImportState::new(MachineSource::File, false),
        fields: ImportVm = ImportVm::default(),
        stash: Option<PickedImport>,
        manual_file_active: bool,
        manual_file: TextEdit = TextEdit::new(String::new()),
        ports: Option<Arc<ImportPorts>>,
        epoch: u64,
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

pub(super) fn stash_token(draft: &ImportDraft) -> Option<Proof> {
    draft.stash.as_ref().map(|picked| picked.token.clone())
}

fn strings() -> ImportStrings {
    ImportStrings {
        path_required: t("connShare.pathRequired").to_owned(),
        password_required: t("connShare.encryptedImportPasswordRequired").to_owned(),
        import_failed: t("common.importFailed").to_owned(),
        choose_file: t("connShare.chooseImportFile").to_owned(),
        import_action: t("connShare.importAction").to_owned(),
    }
}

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

pub(super) fn step(s: &Journey, dark: bool) -> rune::El {
    let mut imp = s.import.machine.to_vm(true);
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
        let mut field = TextField::standard("onboarding-import-manual-file", &s.import.manual_file)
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

fn on_source_change(s: &mut Journey) {
    reset(s, s.import_vm.source);
}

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
            s.import
                .machine
                .set_local_error(t("onboarding.native.importAppUnsupported").to_owned());
        }
    }
}
fn deliver_event(s: &mut Journey, event: ImportEvent) {
    match event {
        ImportEvent::Success(result) => dispatch_import_success(s, result),
        ImportEvent::Error(_) => {}
    }
}

fn dispatch_import_success(s: &mut Journey, result: ImportResult) {
    let outcome = ImportOutcome {
        imported: result.imported as u32,
        overwritten: result.overwritten as u32,
        source_format: result.source_format,
    };
    let summary = import_summary(s.import_vm.source, &outcome);
    s.state = wizard_reducer(&s.state, &WizardAction::ImportSuccess { result: summary });
}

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
