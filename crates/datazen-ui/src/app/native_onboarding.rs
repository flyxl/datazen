use crate::ui::layout;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::components::connection::connection_form_body::FormBodyVm;
use crate::views::ai::model_profile_form::{
    native_profile_slots, ModelFormSelect, ModelProfileFormSlots,
};
use crate::views::ai::use_model_profile_draft::{ModelProfileDraft, SaveRequest};
use crate::views::onboarding::steps::import_step::ImportStepVm;
use crate::views::onboarding::steps::manual_connection_step::ManualStepVm;
use crate::{
    constants::{APP_FONTS, APP_FONT_FAMILIES},
    i18n::t,
    views::onboarding::{
        completed_onboarding_state,
        steps::sample_step::{SampleStepVm, SAMPLE_CONNECTION_NAME},
        steps::{AiProviderStep, DoneStep, SampleStep, WelcomeStep},
        use_detected_import_source::{DetectedImportSource, ImportProbe, IMPORT_APP_ORDER},
        wizard_state::{wizard_reducer, WizardAction, WizardState},
        Entry, ImportSource, OnboardingWindow, OnboardingWizard, Step, WizardFooter,
        SAMPLE_PRESET_SQL,
    },
    AppState,
};
use datazen_ui_api::{AiModelProfile, BuiltinLanguage, DesktopAdapter};
use rune::TextEdit;
use rune::{App, AppHandle, AppSpec, Cx, El, WindowSpec};

mod import;
mod local_models;
pub use local_models::CatalogRequest;
mod manual;
pub use import::{ImportPorts, PickedImport};

pub type Proof = Arc<dyn std::any::Any + Send + Sync>;

pub enum Choice {
    Skip,
    Sample(Proof),
    Manual(Proof),
    Import(Proof),
}

type Save = Box<dyn FnMut(i32, Choice, bool) -> Result<Option<String>, ()>>;
type Show = Box<dyn FnOnce(bool, Option<String>)>;
type Probe = Arc<dyn Fn(&str, &str) -> Result<Proof, ()> + Send + Sync>;
type Detect = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;
type AiSave = Box<dyn Fn(AiModelProfile) -> Result<(), ()>>;

crate::state_macros::state_with_defaults! {
    struct Journey {
        state: WizardState = WizardState::initial(),
        save: Option<Save>,
        show: Option<Show>,
        seed_sample: Option<Box<dyn FnMut() -> Result<(String, Proof), ()>>>,
        locale: Option<BuiltinLanguage>,
        sample_proof: Option<Proof>,
        sample_vm: SampleStepVm = SampleStepVm::default(),
        probe: Option<Probe>,
        probe_epoch: u64,
        manual_vm: ManualStepVm,
        manual_form: FormBodyVm = manual::fresh_form(),
        manual_snapshots: BTreeMap<String, manual::ManualSnapshot> = BTreeMap::new(),
        manual_proof: Option<(Proof, String, String)>,
        import_vm: ImportStepVm,
        import_initial: ImportSource = ImportSource::File,
        import: import::ImportDraft,
        detect: Option<Detect>,
        ai_draft: ModelProfileDraft = ModelProfileDraft::default(),
        ai_open: Option<ModelFormSelect>,
        ai_catalog: local_models::Catalog,
        ai_error: bool,
        ai_save: Option<AiSave>,
        detected: DetectedImportSource = DetectedImportSource::default(),
        child: Option<AppHandle<Journey>>,
        cancel: Option<Box<dyn Fn()>>,
        error: bool,
    }
}

impl Journey {
    fn manual_active(&self) -> bool {
        self.state.step == Step::S1 && self.state.entry == Entry::Manual
    }
}

fn open(s: &mut Journey) {
    if s.show.is_none() {
        return;
    }
    let choice = match s.state.entry {
        Entry::Sample => match s.sample_proof.clone() {
            Some(proof) => Choice::Sample(proof),
            None => Choice::Skip,
        },
        Entry::Manual if s.state.connection_name.is_some() => {
            let Some((proof, _, _)) = s.manual_proof.clone() else {
                s.error = true;
                return;
            };
            Choice::Manual(proof)
        }
        Entry::Import if s.import.requested && s.state.import_result.is_some() => {
            let Some(token) = import::stash_token(&s.import) else {
                s.error = true;
                return;
            };
            Choice::Import(token)
        }
        _ => Choice::Skip,
    };
    let sample = matches!(&choice, Choice::Sample(_));
    let ai_configured = s.state.ai_configured;
    let Some(Ok(id)) = s
        .save
        .as_mut()
        .map(|save| save(completed_onboarding_state().version, choice, ai_configured))
    else {
        s.error = true;
        return;
    };
    s.cancel = None;
    if let Some(show) = s.show.take() {
        show(sample, id);
    }
}

fn view(s: &Journey, cx: &mut Cx<Journey>) -> El {
    let dark = cx.system_dark();
    let (width, height) = cx.window_size();
    cx.foreground(crate::ui::kit::kit(dark).c.text_base);
    crate::i18n::with_language(s.locale.unwrap_or(BuiltinLanguage::English), || {
        content(s, dark, width, height)
    })
}

fn content(s: &Journey, dark: bool, width: f32, height: f32) -> El {
    let mut layer = Vec::new();
    let mut welcome = WelcomeStep::<Journey>::new(s.state.entry)
        .on_import(|s: &mut Journey| {
            let source = s
                .detected
                .detected()
                .map(ImportSource::App)
                .unwrap_or(ImportSource::File);
            s.import_initial = source;
            import::reset(s, source);
            s.state = wizard_reducer(&s.state, &WizardAction::EnterImport);
        })
        .on_manual(|s: &mut Journey| {
            manual::reset(s);
            s.state = wizard_reducer(&s.state, &WizardAction::EnterManual);
        })
        .on_sample(|s: &mut Journey| {
            if s.sample_vm.begin_seeding() {
                match s.seed_sample.as_mut().and_then(|seed| seed().ok()) {
                    Some((path, proof)) => {
                        s.sample_vm.seed_succeeded(path);
                        s.sample_proof = Some(proof);
                    }
                    None => s
                        .sample_vm
                        .seed_failed(t("onboarding.native.sampleUnavailable").to_owned()),
                }
            }
            s.state = wizard_reducer(&s.state, &WizardAction::EnterSample);
        });
    if let Some(app) = s.detected.detected() {
        welcome = welcome.detected_app(app);
    }
    let welcome = welcome.build(dark);
    let sample = SampleStep::new(s.sample_vm.clone()).build(dark);
    let ai = AiProviderStep::<Journey>::new(ai_slots(s))
        .catalog_connection_test(Journey::retire_catalog, s.show_unavailable_openai_catalog())
        .build(s, dark, &mut layer);
    let done = done_step(s, dark);
    let footer = footer_step(s, dark);
    let wizard = OnboardingWizard::<Journey>::new()
        .step(s.state.step)
        .entry(s.state.entry)
        .has_credentials(s.ai_draft.has_credentials())
        .busy(s.ai_draft.saving)
        .can_continue(match s.state.entry {
            Entry::Import => s.state.can_continue_from_step_one(),
            Entry::Sample => s.sample_proof.is_some(),
            Entry::Manual => false,
        })
        .welcome(welcome)
        .sample(sample)
        .manual(manual::step(
            s,
            dark,
            width - crate::views::onboarding::onboarding_layout::aside_width_for(width) - 96.0,
            &mut layer,
        ))
        .import(import::step(s, dark))
        .ai(ai)
        .done(done)
        .footer(footer)
        .build_for_height(height);
    let window = OnboardingWindow::<Journey>::new()
        .version(env!("CARGO_PKG_VERSION"))
        .viewport_width(width)
        .wizard(wizard)
        .build(dark);
    layout::full_column("onboarding-root")
        .h_full()
        .child(window)
        .children(layer)
}

fn footer_step(s: &Journey, dark: bool) -> El {
    if s.state.step == Step::S1 {
        WizardFooter::<Journey>::new(Step::S1)
            .show_continue(s.state.entry != Entry::Manual)
            .can_continue(match s.state.entry {
                Entry::Import => s.state.can_continue_from_step_one(),
                Entry::Sample => s.sample_proof.is_some(),
                Entry::Manual => false,
            })
            .on_back(|s| {
                leave_step_one(s);
                s.state = wizard_reducer(&s.state, &WizardAction::Back);
            })
            .on_skip(|s| {
                leave_step_one(s);
                s.state = wizard_reducer(&s.state, &WizardAction::Skip);
            })
            .on_continue(|s| match s.state.entry {
                Entry::Import => {
                    s.state = wizard_reducer(&s.state, &WizardAction::Continue);
                }
                Entry::Sample if s.sample_proof.is_some() => {
                    s.state = wizard_reducer(
                        &s.state,
                        &WizardAction::SaveSuccess {
                            connection_name: SAMPLE_CONNECTION_NAME.to_owned(),
                        },
                    );
                }
                _ => {}
            })
            .build(dark)
    } else if s.state.step == Step::S2 {
        WizardFooter::<Journey>::new(Step::S2)
            .show_finish(true)
            .busy(s.ai_draft.saving)
            .on_back(back_from_ai)
            .on_skip(|s| {
                s.retire_catalog();
                s.state = wizard_reducer(&s.state, &WizardAction::Skip);
            })
            .on_finish(finish_ai)
            .build(dark)
    } else {
        WizardFooter::<Journey>::new(Step::S0)
            .on_skip(|s| s.state = wizard_reducer(&s.state, &WizardAction::Skip))
            .build(dark)
    }
}

fn back_from_ai(s: &mut Journey) {
    s.retire_catalog();
    s.state = wizard_reducer(&s.state, &WizardAction::Back);
    if s.state.step == Step::S1 {
        match s.state.entry {
            Entry::Manual => manual::reset(s),
            Entry::Import => import::reset(s, s.import_initial),
            Entry::Sample => {}
        }
    }
}

fn leave_step_one(s: &mut Journey) {
    s.sample_proof = None;
    s.sample_vm = SampleStepVm::default();
    manual::reset(s);
    import::leave(s);
    s.import_vm = Default::default();
}

fn done_step(s: &Journey, dark: bool) -> El {
    let mut step = DoneStep::<Journey>::new()
        .entry(s.state.entry)
        .ai_label(
            s.state
                .ai_label
                .clone()
                .unwrap_or_else(|| t("onboarding.s3.aiNotConfigured").to_owned()),
        )
        .ai_configured(s.state.ai_configured)
        .on_open(open);
    if let Some(result) = &s.state.import_result {
        step = step.import_result(result.clone());
    }
    if let Some(name) = &s.state.connection_name {
        step = step.connection_name(name.clone());
    }
    let review = step.build(dark);
    if s.error {
        let k = crate::ui::kit::kit(dark);
        return layout::pane("onboarding-done-with-error")
            .child(review)
            .child(
                rune::text(t("onboarding.native.saveFailure").to_owned())
                    .key("onboarding-save-error")
                    .color(k.c.text_base),
            );
    }
    review
}


fn ai_slots(s: &Journey) -> ModelProfileFormSlots<Journey> {
    native_profile_slots! {
        ai_draft;
        reset_catalog: Journey::retire_catalog;
        open: |s| s.ai_open,
        set_open: |s, value| s.ai_open = value,
        validating: |s| s.ai_catalog.pending == Some(true),
        config_error: |s| {
            if s.ai_catalog.failed {
                let key = if s.ai_draft.is_ollama() {
                    "settings.ai.localCatalogFailed"
                } else {
                    "onboarding.native.officialCatalogFailed"
                };
                Some(t(key).to_owned())
            } else {
                s.ai_error
                    .then(|| t("settings.ai.nativeModelSaveFailed").to_owned())
            }
        },
        fetching_remote_models: |s| s.ai_catalog.pending == Some(false),
        remote_models: |s| &s.ai_catalog.models,
        validate_ok: |s| s.ai_catalog.reachable,
        on_fetch_models: s
            .allows_catalog(false)
            .then_some(|s: &mut Journey| s.start_catalog(false)),
        on_model_change: |s, value| {
            s.invalidate_catalog_result();
            s.ai_draft.model = TextEdit::new(value);
        },
        on_validate: s
            .allows_catalog(true)
            .then_some(|s: &mut Journey| s.start_catalog(true)),
        on_cancel: |_| {},
        on_save: finish_ai,
        on_cancel_high_risk: |s| s.ai_draft.show_high_risk_modal = false,
        on_confirm_high_risk: confirm_high_risk_ai,
    }
}

fn finish_ai(s: &mut Journey) {
    s.retire_catalog();
    if !s.ai_draft.has_credentials() {
        s.state = wizard_reducer(&s.state, &WizardAction::Finish { ai_label: None });
        return;
    }
    match s.ai_draft.request_save(&[]) {
        SaveRequest::ConfirmHighRisk => {}
        SaveRequest::Save(payload) => save_ai_profile(s, payload),
    }
}

fn confirm_high_risk_ai(s: &mut Journey) {
    if let SaveRequest::Save(payload) = s.ai_draft.confirm_high_risk(&[]) {
        save_ai_profile(s, payload);
    }
}

fn save_ai_profile(s: &mut Journey, mut payload: AiModelProfile) {
    payload.is_default = Some(true);
    let name = payload.name.clone();
    s.ai_draft.begin_save();
    let saved = s
        .ai_save
        .as_ref()
        .map(|save| save(payload))
        .unwrap_or(Err(()));
    s.ai_draft.end_save();
    match saved {
        Ok(()) => {
            s.ai_error = false;
            s.state = wizard_reducer(
                &s.state,
                &WizardAction::Finish {
                    ai_label: Some(name),
                },
            );
        }
        Err(()) => s.ai_error = true,
    }
}

pub fn first_run(
    seed_sample: impl FnMut() -> Result<(String, Proof), ()> + 'static,
    import_ports: ImportPorts,
    local_models: local_models::Dispatch,
    probe: impl Fn(&str, &str) -> Result<Proof, ()> + Send + Sync + 'static,
    ai_save: impl Fn(AiModelProfile) -> Result<(), ()> + 'static,
    detect: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
    save: impl FnMut(i32, Choice, bool) -> Result<Option<String>, ()> + 'static,
    adapter: impl FnOnce() -> (
            Box<dyn DesktopAdapter>,
            Option<std::rc::Rc<dyn crate::views::wapp_page_host::WappPageSurfaceHost>>,
        ) + Send
        + 'static,
    ready: impl FnOnce(AppHandle<AppState>) + Send + 'static,
) -> App<AppState> {
    let mut main = super::app_with_adapter(Box::new(datazen_ui_api::UnimplementedAdapter))
        .init(AppState::without_demo_data)
        .windowless()
        .on_close(|state, tx| {
            if let Some(host) = state.wapp.wapp_page_surface_host.as_ref() {
                host.release_window();
            }
            tx.quit();
        });
    let owner = main.handle();
    let bind_page_host = owner.clone();
    let release_page_host = owner.clone();
    main = main
        .on_window(move |window| {
            let window = window.clone();
            bind_page_host.update(move |state, _| {
                if let Some(host) = state.wapp.wapp_page_surface_host.as_ref() {
                    host.attach_window(window);
                }
            });
        })
        .on_window_released(move |_| {
            release_page_host.update(|state, _| {
                if let Some(host) = state.wapp.wapp_page_surface_host.as_ref() {
                    host.release_window();
                }
            });
        });
    let cancel = owner.clone();
    let child = App::new(AppSpec {
        fonts: APP_FONTS,
        families: APP_FONT_FAMILIES,
        min_size: Some((640., 480.)),
        ..AppSpec::new("Welcome to DataZen", (960., 720.), Journey::default, view)
    });
    let child_handle = child.handle();
    let detect_child = child_handle.clone();
    let detect = Arc::new(detect);
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|key| std::env::var(key).ok())
        .find(|value| !value.is_empty());
    let locale = if locale.is_some_and(|value| value.starts_with("zh")) {
        BuiltinLanguage::SimplifiedChinese
    } else {
        BuiltinLanguage::English
    };
    let child = child
        .init(move || {
            let mut journey = Journey {
                save: Some(Box::new(save)),
                probe: Some(Arc::new(probe)),
                detect: Some(detect.clone()),
                ai_save: Some(Box::new(ai_save)),
                import: import::ImportDraft::new(import_ports),
                child: Some(child_handle.clone()),
                seed_sample: Some(Box::new(seed_sample)),
                locale: Some(locale),
                show: Some(Box::new(move |prefill, sample| {
                    let handle = owner.clone();
                    owner.update(move |s, _| {
                        let (adapter, page_host) = adapter();
                        *s = crate::bootstrap::start_main_window(adapter);
                        s.wapp.wapp_page_surface_host = page_host;
                        s.set_native_app_handle(handle.clone());
                        #[cfg(target_os = "macos")]
                        crate::views::shell_menu::refresh_tools(&handle, s.desktop.as_ref());
                        if let Some(id) = sample {
                            if s.visible_profiles()
                                .iter()
                                .any(|profile| profile.id == id && profile.engine == "sqlite")
                            {
                                s.open_connection(&id);
                                s.connection.onboarding_sample_open = s
                                    .connection.connect_loading
                                    .map(|generation| (generation, id, prefill));
                            }
                        }
                        ready(handle.clone());
                        handle.open();
                        child_handle.close();
                    });
                })),
                cancel: Some(Box::new(move || cancel.quit())),
                ..Default::default()
            };
            journey.ai_catalog.dispatch = Some(local_models);
            journey.ai_draft.reseed(None, "", &[]);
            let round = journey.detected.resync_detection(true);
            let detect_round = detect.clone();
            let spawned = std::thread::Builder::new()
                .name("onboarding-import-detect".into())
                .spawn(move || {
                    let results: Vec<ImportProbe> = IMPORT_APP_ORDER
                        .iter()
                        .map(|app| ImportProbe::Fulfilled {
                            found: detect_round(app.source_id()).is_some(),
                        })
                        .collect();
                    detect_child.update(move |s, _| s.detected.report_probes(round, &results));
                });
            if spawned.is_err() {
                journey.detected.report_probes(round, &[]);
            }
            journey
        })
        .on_close(|s, _| {
            if let Some(cancel) = s.cancel.take() {
                cancel();
            }
        });
    main.window(WindowSpec::from_app("onboarding", child).on_created(|window| window.center()));
    main
}

pub(crate) fn take_sample_open(state: &mut AppState, generation: u32, id: &str) -> Option<bool> {
    if state
        .connection.onboarding_sample_open
        .as_ref()
        .is_some_and(|(owned, _, _)| *owned == generation)
    {
        return state
            .connection.onboarding_sample_open
            .take()
            .and_then(|(_, owned_id, prefill)| (owned_id == id).then_some(prefill));
    }
    None
}

pub(crate) fn prefill_sample(state: &mut AppState, id: &str) -> bool {
    if !state
        .connection.desktop_connection
        .as_deref()
        .is_some_and(|current| current == id)
    {
        return false;
    }
    let target = state.desktop.native_query_database_context();
    if target
        .as_ref()
        .is_some_and(|target| target.current.connection_id != id)
    {
        return false;
    }
    let Some(tab) = state.open_query_tab("Query") else {
        return false;
    };
    if let Some(target) = target {
        state.query.query_database_targets.insert(tab, target.current);
    }
    state.query.active_editor.sql = crate::sql_editor::SqlEditor::from_doc(SAMPLE_PRESET_SQL.to_owned());
    true
}

#[cfg(test)]
mod tests {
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
}
