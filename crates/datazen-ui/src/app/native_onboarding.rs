//! Native first-run window. The real Main spec is registered but hidden until
//! completion. Its live adapter is constructed only after the durable commit.
//!
//! The window shell, the S0 welcome cards, the S1 sample panel and the S3
//! done review are the ported components (T072/T247/T226/T177); the S1
//! manual and import bodies keep their native slice forms until the shared
//! form machines (T103's FormBodyVm / T346's ImportVm) are wired, and the
//! S2 AI step stays out of this slice (the journey jumps S1 → S3), so
//! `ai_configured` reports false.
use crate::{AppState, constants::{APP_FONTS, APP_FONT_FAMILIES}, i18n::t, views::onboarding::{
    SAMPLE_PRESET_SQL, OnboardingWizard, Step, WizardFooter, completed_onboarding_state,
    wizard_state::{WizardAction, WizardState, wizard_reducer},
    OnboardingWindow, wizard_state::ImportSummary,
    steps::sample_step::{SAMPLE_CONNECTION_NAME, SampleStepVm},
    steps::{DoneStep, SampleStep, WelcomeStep},
}};
use datazen_ui_api::{BuiltinLanguage, DesktopAdapter};
use rune_kit::Button;
use crate::ui::field::TextField;
use rune::TextEdit;
use crate::ui::kit::kit;
use rune::{App, AppHandle, AppSpec, Cx, El, WindowSpec, col, text};

mod import;
pub use import::{ImportPorts, PickedImport};

pub type Proof = std::sync::Arc<dyn std::any::Any + Send + Sync>;

pub enum Choice { Skip, Sample, Manual(Proof), Import(Proof) }

type Save = Box<dyn FnMut(i32, Choice) -> Result<Option<String>, ()>>;
type Show = Box<dyn FnOnce(bool, Option<String>)>;
type Probe = std::sync::Arc<dyn Fn(&str, &str) -> Result<Proof, ()> + Send + Sync>;

struct ManualDraft {
    name: TextEdit,
    path: TextEdit,
    checked: Option<(String, String, Proof)>,
    failed: bool,
}

impl Default for ManualDraft {
    fn default() -> Self {
        Self { name: TextEdit::new(String::new()), path: TextEdit::new(String::new()), checked: None, failed: false }
    }
}

impl ManualDraft {
    fn valid(&self) -> bool {
        self.checked.as_ref().is_some_and(|(name, path, _)| name == &self.name.text && path == &self.path.text)
    }
}

#[derive(Default)]
struct Journey {
    state: WizardState,
    save: Option<Save>,
    show: Option<Show>,
    sample_available: bool,
    locale: Option<BuiltinLanguage>,
    sample_requested: bool,
    manual_requested: bool,
    manual: ManualDraft,
    import: import::ImportDraft,
    sample_vm: SampleStepVm,
    probe: Option<Probe>,
    probe_epoch: u64,
    probe_busy: bool,
    child: Option<AppHandle<Journey>>,
    cancel: Option<Box<dyn Fn()>>,
    error: bool,
}

fn open(s: &mut Journey) {
    if s.show.is_none() { return; }
    let choice = if s.sample_requested { Choice::Sample } else if s.manual_requested {
        if !s.manual.valid() { s.error = true; return; }
        let Some((_, _, proof)) = &s.manual.checked else { return; };
        Choice::Manual(proof.clone())
    } else if s.import.requested {
        let Some(proof) = &s.import.tested else { return; };
        Choice::Import(proof.clone())
    } else { Choice::Skip };
    let sample = matches!(&choice, Choice::Sample);
    let Some(Ok(id)) = s.save.as_mut().map(|save| save(completed_onboarding_state().version, choice)) else {
        s.error = true;
        return;
    };
    s.cancel = None;
    if let Some(show) = s.show.take() { show(sample, id); }
}

fn view(s: &Journey, cx: &mut Cx<Journey>) -> El {
    let _ = cx;
    crate::i18n::with_language(s.locale.unwrap_or(BuiltinLanguage::English), || content(s))
}

fn content(s: &Journey) -> El {
    let dark = false;
    // The S0 cards: the ported WelcomeStep (T247). The detected-client
    // sub-line stays absent until the detection track (T306) feeds it.
    let welcome = WelcomeStep::<Journey>::new(s.state.entry)
        .on_import(|s: &mut Journey| {
            s.import.reset();
            s.import.requested = true;
            s.state = wizard_reducer(&s.state, &WizardAction::EnterImport);
        })
        .on_manual(|s: &mut Journey| {
            s.manual_requested = true;
            s.manual = ManualDraft::default();
            s.state = wizard_reducer(&s.state, &WizardAction::EnterManual);
        })
        .on_sample(|s: &mut Journey| {
            // React's seeding effect: one run per entry into the step. A
            // re-entry after back resets the VM (the component unmounted).
            if s.sample_vm.begin_seeding() {
                if s.sample_available {
                    // The playground is published on open; the path line
                    // stays hidden (empty path) exactly like a pending seed.
                    s.sample_vm.seed_succeeded(String::new());
                } else {
                    s.sample_vm.seed_failed(t("onboarding.native.sampleUnavailable").to_owned());
                }
            }
            s.sample_requested = true;
            s.state = wizard_reducer(&s.state, &WizardAction::EnterSample);
        })
        .build(dark);
    let footer = WizardFooter::<Journey>::new(Step::S0)
        .on_skip(|s| s.state = wizard_reducer(&s.state, &WizardAction::Skip)).build(dark);
    // The S1 sample panel: the ported SampleStep (T226) over the seeding VM.
    let sample = SampleStep::new(s.sample_vm.clone()).build(dark);
    let done = done_step(s, dark);
    let footer = if (s.sample_requested || s.manual_requested || s.import.requested) && s.state.step == Step::S1 {
        WizardFooter::<Journey>::new(Step::S1)
            .show_continue(s.sample_requested || s.import.requested)
            .can_continue((s.sample_requested && s.sample_available) || s.import.tested.is_some())
            .on_back(|s| {
                s.sample_requested = false;
                s.sample_vm = SampleStepVm::default();
                reset_manual(s);
                s.import.reset();
                s.state = WizardState::initial();
            })
            .on_skip(|s| {
                s.sample_requested = false;
                s.sample_vm = SampleStepVm::default();
                reset_manual(s);
                s.import.reset();
                s.state = wizard_reducer(&WizardState::initial(), &WizardAction::Skip);
            })
            // The ported SampleStep has no in-card button; the footer's
            // Continue is the way forward (this slice jumps S1 -> S3).
            .on_continue(|s| {
                s.state = wizard_reducer(&s.state, &WizardAction::Finish { ai_label: None });
            })
            .build(dark)
    } else { footer };
    let wizard = OnboardingWizard::<Journey>::new().step(s.state.step).entry(s.state.entry).welcome(welcome)
        .sample(sample).manual(manual_step(s)).import(import::step(s)).done(done).footer(footer).build();
    OnboardingWindow::<Journey>::new()
        .version(env!("CARGO_PKG_VERSION"))
        .wizard(wizard)
        .build(dark)
}

/// The S3 review: the ported DoneStep (T177) over the journey's real
/// choices. The AI row reports the not-configured label — this slice
/// jumps S1 → S3, so step 2 never happened.
fn done_step(s: &Journey, dark: bool) -> El {
    let mut step = DoneStep::<Journey>::new()
        .entry(s.state.entry)
        .ai_label(t("onboarding.s3.aiNotConfigured"))
        .ai_configured(false)
        .on_open(open);
    if s.import.requested {
        if let Some(preview) = &s.import.preview {
            step = step
                .import_result(ImportSummary {
                    imported: 1,
                    overwritten: 0,
                    source: preview.name.clone(),
                })
                .connection_name(preview.name.clone());
        }
    } else if s.manual_requested {
        step = step.connection_name(s.manual.name.text.trim().to_owned());
    } else if s.sample_requested {
        step = step.connection_name(SAMPLE_CONNECTION_NAME.to_owned());
    }
    let review = step.build(dark);
    if s.error {
        // The save failure line rides outside the ported card (DoneStep has
        // no error slot; React surfaces the failure through the wizard's
        // open handler before S3 is reached).
        let k = crate::ui::kit::kit(dark);
        return col().key("onboarding-done-with-error").w_full().grow(1.0).min_h(0.0)
            .child(review)
            .child(rune::text(t("onboarding.native.saveFailure").to_owned())
                .key("onboarding-save-error").color(k.c.text_base));
    }
    review
}

fn manual_step(s: &Journey) -> El {
    let k = kit(false);
    let mut step = col().key("onboarding-manual-form").gap(12.)
        .child(text(t("onboarding.native.manualSQLite")).font(rune::TextStyle::new(20., 700.)).color(k.c.text_base))
        .child(text(t("onboarding.native.manualReadOnly")).wrap().color(k.c.text_muted))
        .child(text(t("onboarding.native.manualName")).color(k.c.text_base))
        .child(TextField::new("onboarding-manual-name", &s.manual.name)
            .label(t("onboarding.native.manualName"))
            .on_edit(|s: &mut Journey| &mut s.manual.name)
            .on_change(|s: &mut Journey, _| invalidate_manual_probe(s)).build(false))
        .child(text(t("onboarding.native.manualPath")).color(k.c.text_base))
        .child(TextField::new("onboarding-manual-path", &s.manual.path)
            .label(t("onboarding.native.manualPath"))
            .on_edit(|s: &mut Journey| &mut s.manual.path)
            .on_change(|s: &mut Journey, _| invalidate_manual_probe(s)).build(false));
    if s.manual.valid() || s.manual.failed {
        step = step.child(text(t(if s.manual.valid() { "onboarding.s1.testSuccess" } else { "onboarding.native.manualFailed" }))
            .key("onboarding-manual-probe-status").wrap().color(k.c.text_base));
    }
    step.child(Button::new(t("onboarding.s1.testBtn")).disabled(s.probe_busy)
        .on_press(probe_manual).build(k).key("onboarding-manual-test"))
    .child(Button::new(t("onboarding.common.continue")).disabled(!s.manual.valid())
        .on_press(|s: &mut Journey| {
            if s.manual.valid() {
                s.state = wizard_reducer(&s.state, &WizardAction::Finish { ai_label: None });
            }
        }).build(k).key("onboarding-manual-continue"))
}

fn invalidate_manual_probe(s: &mut Journey) {
    s.manual.checked = None;
    s.manual.failed = false;
    s.probe_epoch = s.probe_epoch.wrapping_add(1);
}

fn reset_manual(s: &mut Journey) {
    s.manual_requested = false;
    s.manual = ManualDraft::default();
    invalidate_manual_probe(s);
    // A single worker remains in flight until its delivery. Late results
    // clear that busy flag but cannot attest a different draft.
}

fn probe_manual(s: &mut Journey) {
    if s.probe_busy || !s.manual_requested { return; }
    let (Some(probe), Some(child)) = (s.probe.clone(), s.child.clone()) else { return; };
    s.manual.checked = None;
    s.manual.failed = false;
    s.probe_busy = true;
    s.probe_epoch = s.probe_epoch.wrapping_add(1);
    let epoch = s.probe_epoch;
    let (name, path) = (s.manual.name.text.clone(), s.manual.path.text.clone());
    if std::thread::Builder::new().name("onboarding-sqlite-probe".into()).spawn(move || {
        let result = probe(&name, &path);
        child.update(move |s, _| {
            s.probe_busy = false;
            if s.probe_epoch != epoch || !s.manual_requested || s.manual.name.text != name || s.manual.path.text != path {
                return;
            }
            match result {
                Ok(proof) => s.manual.checked = Some((name, path, proof)),
                Err(()) => s.manual.failed = true,
            }
        });
    }).is_err() {
        s.probe_busy = false;
        s.manual.failed = true;
    }
}

pub fn first_run(
    sample_available: bool,
    import: ImportPorts,
    probe: impl Fn(&str, &str) -> Result<Proof, ()> + Send + Sync + 'static,
    save: impl FnMut(i32, Choice) -> Result<Option<String>, ()> + 'static,
    adapter: impl FnOnce() -> Box<dyn DesktopAdapter> + Send + 'static,
    ready: impl FnOnce(AppHandle<AppState>) + Send + 'static,
) -> App<AppState> {
    let mut main = super::app_with_adapter(Box::new(datazen_ui_api::UnimplementedAdapter))
        .init(AppState::default).windowless().on_close(|_, tx| tx.quit());
    let owner = main.handle();
    let cancel = owner.clone();
    let child = App::new(AppSpec {
        fonts: APP_FONTS, families: APP_FONT_FAMILIES, min_size: Some((640.,480.)),
        ..AppSpec::new("Welcome to DataZen", (960.,720.), Journey::default, view)
    });
    let child_handle = child.handle();
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter()
        .filter_map(|key| std::env::var(key).ok()).find(|value| !value.is_empty());
    let locale = if locale.is_some_and(|value| value.starts_with("zh")) {
        BuiltinLanguage::SimplifiedChinese
    } else { BuiltinLanguage::English };
    let child = child.init(move || Journey {
        save: Some(Box::new(save)),
        probe: Some(std::sync::Arc::new(probe)),
        import: import::ImportDraft::new(import),
        child: Some(child_handle.clone()),
        sample_available,
        locale: Some(locale),
        show: Some(Box::new(move |prefill, sample| {
            let handle = owner.clone();
            owner.update(move |s, _| {
                *s = crate::bootstrap::start_shared_app_state(Some(adapter()));
                s.migration_window_opener = Some(handle.clone());
                #[cfg(target_os = "macos")]
                crate::views::shell_menu::refresh_tools(&handle, s.desktop.as_ref());
                if let Some(id) = sample {
                    if s.visible_connections().iter().any(|profile| profile.id == id && profile.engine == "sqlite") {
                        s.open_connection(&id);
                        s.onboarding_sample_open = s.connect_loading.map(|generation| (generation, id, prefill));
                    }
                }
                ready(handle.clone());
                handle.open();
                child_handle.close();
            });
        })),
        cancel: Some(Box::new(move || cancel.quit())),
        ..Default::default()
    }).on_close(|s, _| { if let Some(cancel) = s.cancel.take() { cancel(); } });
    main.window(WindowSpec::from_app("onboarding", child).on_created(|window| window.center()));
    main
}

/// Consume only the exact job's result, including failures. An unrelated late
/// result cannot borrow the sample's editor directive.
pub(crate) fn take_sample_open(state: &mut AppState, generation: u32, id: &str) -> Option<bool> {
    if state.onboarding_sample_open.as_ref().is_some_and(|(owned, _, _)| *owned == generation) {
        return state.onboarding_sample_open.take().and_then(|(_, owned_id, prefill)| (owned_id == id).then_some(prefill));
    }
    None
}

pub(crate) fn prefill_sample(state: &mut AppState, id: &str) -> bool {
    if !state.desktop_connection.as_deref().is_some_and(|current| current == id) {
        return false;
    }
    let target = state.desktop.native_query_database_context();
    if target.as_ref().is_some_and(|target| target.current.connection_id != id) {
        return false;
    }
    let Some(tab) = state.open_query_tab("Query") else { return false; };
    if let Some(target) = target {
        state.query_database_targets.insert(tab, target.current);
    }
    state.sql = crate::sql_editor::SqlEditor::from_doc(SAMPLE_PRESET_SQL.to_owned());
    true
}
