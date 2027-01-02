use super::*;
use std::cell::RefCell;
use std::rc::Rc;

fn step_two(saved: Rc<RefCell<Vec<AiModelProfile>>>, ok: bool) -> Journey {
    let port = move |profile: AiModelProfile| {
        saved.borrow_mut().push(profile);
        if ok {
            Ok(())
        } else {
            Err(())
        }
    };
    Journey {
        state: WizardState {
            step: Step::S2,
            ..WizardState::initial()
        },
        ai_save: Some(Box::new(port)),
        ..Default::default()
    }
}

#[test]
fn finish_without_credentials_finishes_unconfigured() {
    let saved = Rc::new(RefCell::new(Vec::new()));
    let mut s = step_two(saved.clone(), true);
    assert!(!s.ai_draft.has_credentials());
    finish_ai(&mut s);
    assert_eq!(s.state.step, Step::S3);
    assert!(!s.state.ai_configured);
    assert_eq!(s.state.ai_label, None);
    assert!(
        saved.borrow().is_empty(),
        "nothing may persist without credentials"
    );
}

#[test]
fn finish_with_credentials_saves_the_default_and_reports_its_name() {
    let saved = Rc::new(RefCell::new(Vec::new()));
    let mut s = step_two(saved.clone(), true);
    s.ai_draft.name = TextEdit::new("My model".to_owned());
    s.ai_draft.api_key = TextEdit::new("sk-test".to_owned());
    assert!(s.ai_draft.has_credentials());
    finish_ai(&mut s);
    assert_eq!(s.state.step, Step::S3);
    assert!(s.state.ai_configured);
    assert_eq!(s.state.ai_label.as_deref(), Some("My model"));
    let written = saved.borrow();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].name, "My model");
    assert_eq!(written[0].is_default, Some(true));
    assert!(!s.ai_error);
    assert!(!s.ai_draft.saving);
}

#[test]
fn a_failed_save_keeps_step_two_and_raises_the_error() {
    let saved = Rc::new(RefCell::new(Vec::new()));
    let mut s = step_two(saved.clone(), false);
    s.ai_draft.api_key = TextEdit::new("sk-test".to_owned());
    finish_ai(&mut s);
    assert_eq!(
        s.state.step,
        Step::S2,
        "a failed save keeps the journey on step 2"
    );
    assert!(!s.state.ai_configured);
    assert!(s.ai_error);
    assert_eq!(saved.borrow().len(), 1, "the port ran once");
    assert!(!s.ai_draft.saving);
}

#[test]
fn the_s2_back_remounts_the_step_one_halves() {
    let mut s = Journey {
        state: WizardState {
            step: Step::S2,
            entry: Entry::Manual,
            ..WizardState::initial()
        },
        ..Default::default()
    };
    s.manual_form.name = TextEdit::new("Draft".to_owned());
    back_from_ai(&mut s);
    assert_eq!(s.state.step, Step::S1);
    assert_eq!(s.manual_form.name.text, "");
    assert_eq!(s.manual_form.database_type, "postgresql");
}

fn mounted(s: Journey) -> rune::Runtime<Journey> {
    let mut rt = rune::Runtime::new(
        s,
        view,
        (960.0, 720.0),
        rune::Env {
            system_dark: true,
            scale: 1.0,
        },
    );
    settle(&mut rt);
    rt
}

fn settle(rt: &mut rune::Runtime<Journey>) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
}

fn element(rt: &rune::Runtime<Journey>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn press(rt: &mut rune::Runtime<Journey>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is laid out"));
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

#[test]
fn journey_footer_has_the_actual_step_and_readiness_guards() {
    for (step, entry, show_continue, show_finish) in [
        (Step::S0, Entry::Manual, false, false),
        (Step::S0, Entry::Import, false, false),
        (Step::S1, Entry::Manual, false, false),
        (Step::S1, Entry::Import, true, false),
        (Step::S1, Entry::Sample, true, false),
        (Step::S2, Entry::Import, false, true),
        (Step::S3, Entry::Sample, false, false),
    ] {
        let mut rt = mounted(Journey {
            state: WizardState {
                step,
                entry,
                ..WizardState::initial()
            },
            ..Default::default()
        });
        assert_eq!(element(&rt, "onboarding-continue").is_some(), show_continue);
        assert_eq!(element(&rt, "onboarding-finish").is_some(), show_finish);
        assert_eq!(element(&rt, "onboarding-skip").is_some(), step != Step::S3);
        assert_eq!(
            element(&rt, "onboarding-back").is_some(),
            matches!(step, Step::S1 | Step::S2)
        );
        if show_continue {
            assert!(!element(&rt, "onboarding-continue").unwrap().focusable);
            press(&mut rt, "onboarding-continue");
            assert_eq!(rt.state.state.step, Step::S1);
        }
    }
    let import = wizard_reducer(&WizardState::initial(), &WizardAction::EnterImport);
    let import = wizard_reducer(
        &import,
        &WizardAction::ImportSuccess {
            result: crate::views::onboarding::wizard_state::ImportSummary {
                imported: 1,
                overwritten: 0,
                source: "JSON".to_owned(),
            },
        },
    );
    let mut rt = mounted(Journey {
        state: import,
        ..Default::default()
    });
    assert!(element(&rt, "onboarding-continue").unwrap().focusable);
    press(&mut rt, "onboarding-continue");
    assert_eq!(rt.state.state.step, Step::S2);
    let mut busy = Journey {
        state: WizardState {
            step: Step::S2,
            ..WizardState::initial()
        },
        ..Default::default()
    };
    busy.ai_draft.saving = true;
    let mut rt = mounted(busy);
    assert!(!element(&rt, "onboarding-finish").unwrap().focusable);
    press(&mut rt, "onboarding-finish");
    assert_eq!(rt.state.state.step, Step::S2);
}

#[test]
fn journey_detects_the_current_import_source_only_when_entering() {
    use crate::views::onboarding::ImportApp;
    for hit in [false, true] {
        let mut s = Journey::default();
        let stale = s.detected.resync_detection(true);
        let current = s.detected.resync_detection(true);
        s.detected
            .report_probes(stale, &[ImportProbe::Fulfilled { found: true }; 5]);
        assert_eq!(s.detected.detected(), None);
        s.detected.report_probes(
            current,
            &[
                ImportProbe::Fulfilled { found: hit },
                ImportProbe::Rejected,
                ImportProbe::Rejected,
                ImportProbe::Fulfilled { found: hit },
                ImportProbe::Rejected,
            ],
        );
        assert_eq!(s.import_initial, ImportSource::File);
        let mut rt = mounted(s);
        press(&mut rt, "onboarding-entry-import");
        assert_eq!(rt.state.state.step, Step::S1);
        assert_eq!(rt.state.state.entry, Entry::Import);
        assert!(rt.state.import.requested);
        let expected = if hit {
            ImportSource::App(ImportApp::Dbeaver)
        } else {
            ImportSource::File
        };
        assert_eq!(rt.state.import_initial, expected);
        let next = rt.state.detected.resync_detection(true);
        rt.state.detected.report_probes(
            next,
            &[
                ImportProbe::Rejected,
                ImportProbe::Rejected,
                ImportProbe::Fulfilled { found: true },
            ],
        );
        assert_eq!(
            rt.state.import_initial, expected,
            "late detection does not replace the chosen source"
        );
        press(&mut rt, "onboarding-back");
        assert_eq!(rt.state.state.step, Step::S0);
        press(&mut rt, "onboarding-entry-import");
        assert_eq!(
            rt.state.import_initial,
            ImportSource::App(ImportApp::Navicat)
        );
        press(&mut rt, "onboarding-skip");
        assert_eq!(rt.state.state.step, Step::S3);
        assert!(!rt.state.import.requested);
    }
}

#[test]
fn journey_sample_footer_and_open_pass_the_same_proof_once() {
    let proof: Proof = Arc::new("disposable sample proof");
    let seed_proof = proof.clone();
    let save_proof = proof.clone();
    let saves = Rc::new(RefCell::new(0));
    let save_count = saves.clone();
    let shown = Rc::new(RefCell::new(Vec::new()));
    let show_receipt = shown.clone();
    let mut rt = mounted(Journey {
        seed_sample: Some(Box::new(move || {
            Ok(("disposable.db".to_owned(), seed_proof.clone()))
        })),
        save: Some(Box::new(move |version, choice, ai| {
            assert_eq!(version, completed_onboarding_state().version);
            assert!(!ai);
            let Choice::Sample(received) = choice else {
                panic!("expected seeded sample proof")
            };
            assert!(Arc::ptr_eq(&received, &save_proof));
            *save_count.borrow_mut() += 1;
            Ok(Some("sample-id".to_owned()))
        })),
        show: Some(Box::new(move |sample, id| {
            show_receipt.borrow_mut().push((sample, id))
        })),
        ..Default::default()
    });
    press(&mut rt, "onboarding-entry-sample");
    assert_eq!(rt.state.state.step, Step::S1);
    assert!(Arc::ptr_eq(rt.state.sample_proof.as_ref().unwrap(), &proof));
    assert!(element(&rt, "onboarding-continue").unwrap().focusable);
    press(&mut rt, "onboarding-continue");
    assert_eq!(rt.state.state.step, Step::S2);
    assert_eq!(
        rt.state.state.connection_name.as_deref(),
        Some(SAMPLE_CONNECTION_NAME)
    );
    press(&mut rt, "onboarding-finish");
    assert_eq!(rt.state.state.step, Step::S3);
    assert!(!rt.state.state.ai_configured);
    assert!(element(&rt, "onboarding-wizard-footer").is_none());
    press(&mut rt, "onboard-open-datazen");
    press(&mut rt, "onboard-open-datazen");
    assert_eq!(*saves.borrow(), 1);
    assert_eq!(&*shown.borrow(), &[(true, Some("sample-id".to_owned()))]);
    assert!(rt.state.show.is_none());
}

#[test]
fn journey_done_keeps_the_owner_on_save_failure_and_does_not_replay_without_show() {
    let saves = Rc::new(RefCell::new(0));
    let save_count = saves.clone();
    let shown = Rc::new(RefCell::new(0));
    let show_count = shown.clone();
    let mut rt = mounted(Journey {
        state: WizardState {
            step: Step::S3,
            entry: Entry::Manual,
            ..WizardState::initial()
        },
        save: Some(Box::new(move |_, choice, ai| {
            assert!(matches!(choice, Choice::Skip));
            assert!(!ai);
            *save_count.borrow_mut() += 1;
            Err(())
        })),
        show: Some(Box::new(move |_, _| *show_count.borrow_mut() += 1)),
        ..Default::default()
    });
    press(&mut rt, "onboard-open-datazen");
    assert_eq!(*saves.borrow(), 1);
    assert_eq!(*shown.borrow(), 0);
    assert!(rt.state.show.is_some());
    assert!(rt.state.error);
    assert!(element(&rt, "onboarding-save-error").is_some());
    rt.state.show = None;
    open(&mut rt.state);
    assert_eq!(*saves.borrow(), 1, "no owner means no save or callback");
}

#[test]
fn sample_prefill_is_generation_and_connection_owned() {
    let mut state = AppState::without_demo_data();
    state.connection.onboarding_sample_open = Some((7, "sample-id".to_owned(), true));
    assert_eq!(take_sample_open(&mut state, 6, "sample-id"), None);
    assert_eq!(take_sample_open(&mut state, 7, "other-id"), None);
    assert!(state.connection.onboarding_sample_open.is_none());
    state.connection.onboarding_sample_open = Some((8, "sample-id".to_owned(), true));
    assert_eq!(take_sample_open(&mut state, 8, "sample-id"), Some(true));
    assert_eq!(take_sample_open(&mut state, 8, "sample-id"), None);
    let count = state.tabs.tabs().len();
    state.connection.desktop_connection = Some("other-id".to_owned());
    assert!(!prefill_sample(&mut state, "sample-id"));
    assert_eq!(state.tabs.tabs().len(), count);
    state.connection.desktop_connection = Some("sample-id".to_owned());
    assert!(prefill_sample(&mut state, "sample-id"));
    assert_eq!(state.tabs.tabs().len(), count + 1);
    assert_eq!(state.query.active_editor.sql.doc(), SAMPLE_PRESET_SQL);
    assert!(
        state.query.query_loading.is_none(),
        "prefill is not an execution"
    );
}
