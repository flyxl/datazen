//! Owner-bound real file picker and two-stage DBX import preview.
use super::*;
use std::{path::PathBuf, sync::Arc};
use rune::{FileDialogOptions, Tx};

pub struct PickedImport {
    pub name: String,
    pub database: String,
    pub token: Proof,
}

pub struct ImportPorts {
    pub inspect: fn(PathBuf) -> Result<PickedImport, ()>,
    pub test: fn(&Proof) -> Result<Proof, ()>,
}

#[derive(Default)]
pub(super) struct ImportDraft {
    pub(super) requested: bool,
    pub(super) preview: Option<PickedImport>,
    pub(super) tested: Option<Proof>,
    ports: Option<Arc<ImportPorts>>,
    epoch: u64,
    busy: bool,
    error: Option<&'static str>,
}

impl ImportDraft {
    pub(super) fn new(ports: ImportPorts) -> Self {
        Self { ports: Some(Arc::new(ports)), ..Self::default() }
    }

    pub(super) fn reset(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        self.requested = false;
        self.preview = None;
        self.tested = None;
        self.busy = false;
        self.error = None;
    }
}

fn choose(s: &mut Journey, tx: &mut Tx) {
    if !s.import.requested || s.import.busy { return; }
    let (Some(ports), Some(child)) = (s.import.ports.clone(), s.child.clone()) else { return; };
    s.import.epoch = s.import.epoch.wrapping_add(1);
    let epoch = s.import.epoch;
    s.import.preview = None;
    s.import.tested = None;
    s.import.error = None;
    s.import.busy = true;
    let options = FileDialogOptions { title: t("onboarding.native.pickDbx").into(), ..Default::default() };
    tx.open_file(options, move |s: &mut Journey, reply, _| {
        if !s.import.requested || s.import.epoch != epoch { return; }
        match reply {
            Ok(Some(path)) => {
                if std::thread::Builder::new().name("onboarding-dbx-preview".into()).spawn(move || {
                    let result = (ports.inspect)(path);
                    child.update(move |s, _| {
                        if !s.import.requested || s.import.epoch != epoch { return; }
                        s.import.busy = false;
                        match result {
                            Ok(preview) => s.import.preview = Some(preview),
                            Err(()) => s.import.error = Some("onboarding.native.importFailed"),
                        }
                    });
                }).is_err() {
                    s.import.busy = false;
                    s.import.error = Some("onboarding.native.importFailed");
                }
            }
            Ok(None) => s.import.busy = false,
            Err(_) => {
                s.import.busy = false;
                s.import.error = Some("onboarding.native.pickerUnavailable");
            }
        }
    });
}

fn test(s: &mut Journey) {
    if !s.import.requested || s.import.busy { return; }
    let (Some(ports), Some(child), Some(preview)) = (s.import.ports.clone(), s.child.clone(), s.import.preview.as_ref()) else { return; };
    let token = preview.token.clone();
    let epoch = s.import.epoch;
    s.import.busy = true;
    s.import.tested = None;
    s.import.error = None;
    if std::thread::Builder::new().name("onboarding-dbx-test".into()).spawn(move || {
        let result = (ports.test)(&token);
        child.update(move |s, _| {
            if !s.import.requested || s.import.epoch != epoch { return; }
            s.import.busy = false;
            match result {
                Ok(proof) => s.import.tested = Some(proof),
                Err(()) => s.import.error = Some("onboarding.native.manualFailed"),
            }
        });
    }).is_err() {
        s.import.busy = false;
        s.import.error = Some("onboarding.native.manualFailed");
    }
}

pub(super) fn step(s: &Journey) -> El {
    let k = kit(false);
    let mut step = col().gap(12.).key("onboarding-dbx-import")
        .child(text(t("onboarding.native.importDbx")).font(rune::TextStyle::new(20.,700.)).color(k.c.text_base))
        .child(text(t("onboarding.native.importScope")).wrap().color(k.c.text_muted))
        .child(Button::new(t("onboarding.native.pickDbx")).disabled(s.import.busy)
            .on_press_tx(choose).build(k).key("onboarding-import-choose"));
    if let Some(preview) = &s.import.preview {
        step = step.child(text(preview.name.clone()).wrap().color(k.c.text_base).key("onboarding-import-name"))
            .child(text(preview.database.clone()).wrap().color(k.c.text_muted).key("onboarding-import-database"))
            .child(Button::new(t("onboarding.native.testImportedFile")).disabled(s.import.busy)
                .on_press(test).build(k).key("onboarding-import-test"));
    }
    if let Some(error) = s.import.error {
        step = step.child(text(t(error)).wrap().color(k.c.text_base).key("onboarding-import-error"));
    }
    if s.import.tested.is_some() {
        step = step.child(text(t("onboarding.s1.testSuccess")).color(k.c.text_base).key("onboarding-import-tested"));
    }
    step.child(Button::new(t("onboarding.common.continue")).disabled(s.import.tested.is_none())
        .on_press(|s: &mut Journey| {
            if s.import.requested && s.import.tested.is_some() {
                // React's inline form dispatches IMPORT_SUCCESS in place
                // once its writes land; this slice defers the write to the
                // commit, so the summary (the done screen's own claim)
                // reports here and the footer-equivalent CONTINUE advances
                // to the AI step.
                let source = s.import.preview.as_ref().map(|p| p.name.clone()).unwrap_or_default();
                s.state = wizard_reducer(&s.state, &WizardAction::ImportSuccess {
                    result: ImportSummary { imported: 1, overwritten: 0, source },
                });
                s.state = wizard_reducer(&s.state, &WizardAction::Continue);
            }
        }).build(k).key("onboarding-import-continue"))
}
