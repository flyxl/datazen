//! Native first-run window. The real Main spec is registered but hidden until
//! completion. Its live adapter is constructed only after the durable commit.
//!
//! The window shell, the S0 welcome cards (with the detected-client
//! sub-line, T306), the S1 sample panel, the S2 AI provider form (T148
//! over the shared model-profile slots, T107/T479) and the S3 done review
//! are the ported components (T072/T247/T226/T148/T177); the S1 manual and
//! import bodies keep their native slice forms until the shared form
//! machines (T103's FormBodyVm / T346's ImportVm) are wired. The durable
//! writes stay deferred to the commit (the host publishes at open), so
//! step 1's success actions fire at its own exits, and the AI save runs
//! through the window's own port before FINISH reports the profile name.
use crate::{AppState, constants::{APP_FONTS, APP_FONT_FAMILIES}, i18n::t, views::onboarding::{
    SAMPLE_PRESET_SQL, OnboardingWizard, Step, WizardFooter, completed_onboarding_state,
    wizard_state::{WizardAction, WizardState, wizard_reducer},
    OnboardingWindow, wizard_state::ImportSummary,
    steps::sample_step::{SAMPLE_CONNECTION_NAME, SampleStepVm},
    steps::{AiProviderStep, DoneStep, SampleStep, WelcomeStep},
    use_detected_import_source::ImportProbe, DetectedImportSource, IMPORT_APP_ORDER,
}};
use crate::views::settings::ai::model_profile_form::{ModelFormSelect, ModelProfileFormSlots};
use crate::views::settings::ai::use_model_profile_draft::{ModelProfileDraft, SaveRequest};
use datazen_ui_api::{AiModelProfile, BuiltinLanguage, DesktopAdapter};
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
/// The journey's AI save port: persists the configured profile through the
/// same encrypted store Settings → AI edits (React's hook `onSave`).
type AiSave = Box<dyn Fn(AiModelProfile) -> Result<(), ()>>;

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
    // The S2 AI draft (T148's seat): the same machine Settings → AI edits,
    // so the journey can never drift from the profile editor.
    ai_draft: ModelProfileDraft,
    ai_open: Option<ModelFormSelect>,
    ai_error: bool,
    ai_save: Option<AiSave>,
    // T306's pre-check state: the probes report into it and the welcome
    // card's detected sub-line reads it.
    detected: DetectedImportSource,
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
    // The S2 form's high-risk egress confirmation pushes into this layer;
    // the root mounts it after the window (the main window's dialog-layer
    // convention — `main_page.rs`'s `.children(layer)`).
    let mut layer = Vec::new();
    // The S0 cards: the ported WelcomeStep (T247). The detected-client
    // sub-line (T306) appears once the probes report a hit.
    let mut welcome = WelcomeStep::<Journey>::new(s.state.entry)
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
        });
    if let Some(app) = s.detected.detected() {
        welcome = welcome.detected_app(app);
    }
    let welcome = welcome.build(dark);
    // The S1 sample panel: the ported SampleStep (T226) over the seeding VM.
    let sample = SampleStep::new(s.sample_vm.clone()).build(dark);
    // The S2 AI form: the ported AiProviderStep (T148) over the shared
    // model-profile slots (T107/T479).
    let ai = AiProviderStep::<Journey>::new(ai_slots()).build(s, dark, &mut layer);
    let done = done_step(s, dark);
    let footer = footer_step(s, dark);
    let wizard = OnboardingWizard::<Journey>::new().step(s.state.step).entry(s.state.entry)
        .has_credentials(s.ai_draft.has_credentials()).busy(s.ai_draft.saving)
        .welcome(welcome)
        .sample(sample).manual(manual_step(s)).import(import::step(s))
        .ai(ai).done(done).footer(footer).build();
    let window = OnboardingWindow::<Journey>::new()
        .version(env!("CARGO_PKG_VERSION"))
        .wizard(wizard)
        .build(dark);
    col().key("onboarding-root").w_full().h_full().child(window).children(layer)
}

/// The footer per step: S0's skip-only bar, S1's back/skip with the
/// Continue of the sample and import entries (React's `continueVisible`:
/// step 1 of a non-manual entry; the manual entry's own Save button is its
/// single way forward), and S2's back/skip/finish with the AI draft's busy
/// flag.
fn footer_step(s: &Journey, dark: bool) -> El {
    if s.state.step == Step::S1 && (s.sample_requested || s.manual_requested || s.import.requested) {
        WizardFooter::<Journey>::new(Step::S1)
            .show_continue(s.sample_requested || s.import.requested)
            // The deferred-write gates: the sample's publish is available,
            // the import's preview is tested.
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
            // Step 1's way forward, now to the AI step (S2). React's inline
            // forms report their success in place; this slice defers the
            // writes to the commit, so the reports ride the footer's
            // Continue: the sample's completion uses SAVE_SUCCESS's
            // unconditional advance (carrying the connection name the done
            // summary reads — the machine's other step-1 exit), the import
            // reports IMPORT_SUCCESS then advances through CONTINUE.
            .on_continue(|s| {
                if s.sample_requested {
                    s.state = wizard_reducer(&s.state, &WizardAction::SaveSuccess {
                        connection_name: SAMPLE_CONNECTION_NAME.to_owned(),
                    });
                } else if s.import.requested && s.import.tested.is_some() {
                    let source = s.import.preview.as_ref().map(|p| p.name.clone()).unwrap_or_default();
                    s.state = wizard_reducer(&s.state, &WizardAction::ImportSuccess {
                        result: ImportSummary { imported: 1, overwritten: 0, source },
                    });
                    s.state = wizard_reducer(&s.state, &WizardAction::Continue);
                }
            })
            .build(dark)
    } else if s.state.step == Step::S2 {
        WizardFooter::<Journey>::new(Step::S2)
            .show_finish(true)
            .busy(s.ai_draft.saving)
            .on_back(|s| s.state = wizard_reducer(&s.state, &WizardAction::Back))
            .on_skip(|s| s.state = wizard_reducer(&s.state, &WizardAction::Skip))
            .on_finish(finish_ai)
            .build(dark)
    } else {
        WizardFooter::<Journey>::new(Step::S0)
            .on_skip(|s| s.state = wizard_reducer(&s.state, &WizardAction::Skip))
            .build(dark)
    }
}

/// The S3 review: the ported DoneStep (T177) over the journey's real
/// choices. The AI row reads the machine's `aiLabel`/`aiConfigured` — the
/// profile name when step 2 saved one, the optional label otherwise.
fn done_step(s: &Journey, dark: bool) -> El {
    let mut step = DoneStep::<Journey>::new()
        .entry(s.state.entry)
        .ai_label(s.state.ai_label.clone()
            .unwrap_or_else(|| t("onboarding.s3.aiNotConfigured").to_owned()))
        .ai_configured(s.state.ai_configured)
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
                // React's SAVE_SUCCESS: the connection form's own Save is
                // the manual entry's single way forward — to the AI step.
                s.state = wizard_reducer(&s.state, &WizardAction::SaveSuccess {
                    connection_name: s.manual.name.text.trim().to_owned(),
                });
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

// ---- The S2 AI step's host wiring (T148 over T107/T479) --------------------

/// The shared model-profile form's slots over the journey — the same
/// machine Settings → AI edits, so the two editors cannot drift. The
/// provider list stays empty in this slice (the mounted settings
/// consumer's baseline — the presets come from the built-in provider
/// table), and the local-catalog validate/fetch actions stay off (no
/// store in the first-run window; manual model input covers them).
fn ai_slots() -> ModelProfileFormSlots<Journey> {
    ModelProfileFormSlots {
        draft: |s| &s.ai_draft,
        draft_mut: |s| &mut s.ai_draft,
        open: |s| s.ai_open,
        set_open: |s, value| s.ai_open = value,
        validating: |_| false,
        config_error: |s| s.ai_error.then(|| t("settings.ai.nativeModelSaveFailed").to_owned()),
        fetching_remote_models: |_| false,
        remote_models: |_| &[],
        providers: |_| &[],
        validate_ok: |_| false,
        on_set_tab: |s, tab| s.ai_draft.tab = tab,
        on_provider_change: |s, provider| s.ai_draft.handle_provider_change(provider, &[]),
        on_protocol_change: |s, protocol| s.ai_draft.handle_protocol_change(&protocol),
        on_fetch_models: None,
        on_toggle_manual_model: |s| s.ai_draft.manual_model_input = !s.ai_draft.manual_model_input,
        on_model_change: |s, value| s.ai_draft.model = TextEdit::new(value),
        on_validate: None,
        on_apply_preset: |s, preset| s.ai_draft.apply_preset(preset),
        on_egress_change: |s, value| s.ai_draft.set_gate_data_egress(value),
        on_gate_max_sample_rows: |s, value| s.ai_draft.set_gate_max_sample_rows(value),
        on_gate_max_tool_rounds: |s, value| s.ai_draft.set_gate_max_tool_rounds(value),
        on_gate_api_retries: |s, value| s.ai_draft.set_gate_api_retries(value),
        on_gate_max_tool_tokens: |s, value| s.ai_draft.set_gate_max_tool_tokens(value),
        on_gate_max_tool_result_bytes: |s, value| s.ai_draft.set_gate_max_tool_result_bytes(value),
        on_gate_max_tool_duration_secs: |s, value| s.ai_draft.set_gate_max_tool_duration_secs(value),
        on_db_policy_change: |s, value| s.ai_draft.set_gate_db_tool_policy(value),
        on_mcp_policy_change: |s, value| s.ai_draft.set_gate_mcp_tool_policy(value),
        on_toggle_default: |s| s.ai_draft.is_default = !s.ai_draft.is_default,
        on_toggle_sql_confirm: |s| {
            s.ai_draft.set_gate_require_sql_confirm(!s.ai_draft.safety_gate.require_sql_confirm)
        },
        // The inline variant renders no action row of its own; the journey
        // footer's Finish is the primary action (the four stay wired to the
        // same handlers for the form's own confirm dialog).
        on_cancel: |_| {},
        on_save: finish_ai,
        on_cancel_high_risk: |s| s.ai_draft.show_high_risk_modal = false,
        on_confirm_high_risk: confirm_high_risk_ai,
        name_edit: |s| &mut s.ai_draft.name,
        api_key_edit: |s| &mut s.ai_draft.api_key,
        endpoint_edit: |s| &mut s.ai_draft.endpoint,
        model_edit: |s| &mut s.ai_draft.model,
        max_tokens_edit: |s| &mut s.ai_draft.max_tokens,
        cli_path_edit: |s| &mut s.ai_draft.local_cli_path,
        cli_workspace_edit: |s| &mut s.ai_draft.local_cli_workspace,
    }
}

/// React `handleFinish`: nothing typed → the journey finishes with AI
/// unconfigured (it never forces a key); credentials typed → the draft's
/// save path, whose high-risk egress confirmation renders from the form.
fn finish_ai(s: &mut Journey) {
    if !s.ai_draft.has_credentials() {
        s.state = wizard_reducer(&s.state, &WizardAction::Finish { ai_label: None });
        return;
    }
    match s.ai_draft.request_save(&[]) {
        SaveRequest::ConfirmHighRisk => {}
        SaveRequest::Save(payload) => save_ai_profile(s, payload),
    }
}

/// The high-risk confirmation's confirm (`confirmHighRisk`): close it and
/// save.
fn confirm_high_risk_ai(s: &mut Journey) {
    if let SaveRequest::Save(payload) = s.ai_draft.confirm_high_risk(&[]) {
        save_ai_profile(s, payload);
    }
}

/// `performSave` over the window's own port: React's wizard config marks
/// the saved profile the default, persists it through the hook's `onSave`,
/// and dispatches `FINISH { aiLabel: profile.name }` from `onSaved`. A
/// failed save keeps step 2 and surfaces the error line.
fn save_ai_profile(s: &mut Journey, mut payload: AiModelProfile) {
    payload.is_default = Some(true);
    let name = payload.name.clone();
    s.ai_draft.begin_save();
    let saved = s.ai_save.as_ref().map(|save| save(payload)).unwrap_or(Err(()));
    s.ai_draft.end_save();
    match saved {
        Ok(()) => {
            s.ai_error = false;
            s.state = wizard_reducer(&s.state, &WizardAction::Finish { ai_label: Some(name) });
        }
        Err(()) => s.ai_error = true,
    }
}

pub fn first_run(
    sample_available: bool,
    import: ImportPorts,
    probe: impl Fn(&str, &str) -> Result<Proof, ()> + Send + Sync + 'static,
    /// The S2 save port (React's hook `onSave`): persists the configured
    /// profile through the encrypted store Settings → AI reads.
    ai_save: impl Fn(AiModelProfile) -> Result<(), ()> + 'static,
    /// T306's probe seam: does this client (`source_id`) have a supported
    /// config on this machine? Failures answer false (nothing detected).
    detect: impl Fn(&str) -> bool + Send + Sync + 'static,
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
    let detect_child = child_handle.clone();
    let detect = std::sync::Arc::new(detect);
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter()
        .filter_map(|key| std::env::var(key).ok()).find(|value| !value.is_empty());
    let locale = if locale.is_some_and(|value| value.starts_with("zh")) {
        BuiltinLanguage::SimplifiedChinese
    } else { BuiltinLanguage::English };
    let child = child.init(move || {
        let mut journey = Journey {
            save: Some(Box::new(save)),
            probe: Some(std::sync::Arc::new(probe)),
            ai_save: Some(Box::new(ai_save)),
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
        };
        // The wizard's hook mount: `useModelProfileDraft({ profile: null })`
        // — the fresh add-mode draft (the store assigns the identity).
        journey.ai_draft.reseed(None, "", &[]);
        // T306's pre-check: one probe round over the known clients (React
        // fires the five invokes on mount); the report lands through the
        // child handle (the probe-thread precedent). A failed spawn
        // degrades to "nothing detected" — the round's loading must still
        // end so the welcome card keeps its generic copy.
        let round = journey.detected.resync_detection(true);
        let spawned = std::thread::Builder::new().name("onboarding-import-detect".into())
            .spawn(move || {
                let results: Vec<ImportProbe> = IMPORT_APP_ORDER.iter()
                    .map(|app| ImportProbe::Fulfilled { found: detect(app.source_id()) })
                    .collect();
                detect_child.update(move |s, _| s.detected.report_probes(round, &results));
            });
        if spawned.is_err() {
            journey.detected.report_probes(round, &[]);
        }
        journey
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A journey at step 2 with a recording save port.
    fn step_two(saved: Rc<RefCell<Vec<AiModelProfile>>>, ok: bool) -> Journey {
        let port = move |profile: AiModelProfile| {
            saved.borrow_mut().push(profile);
            if ok { Ok(()) } else { Err(()) }
        };
        Journey {
            state: WizardState { step: Step::S2, ..WizardState::initial() },
            ai_save: Some(Box::new(port)),
            ..Default::default()
        }
    }

    #[test]
    fn finish_without_credentials_finishes_unconfigured() {
        let saved = Rc::new(RefCell::new(Vec::new()));
        let mut s = step_two(saved.clone(), true);
        // OpenAi (the default draft) needs a key; the draft is empty.
        assert!(!s.ai_draft.has_credentials());
        finish_ai(&mut s);
        assert_eq!(s.state.step, Step::S3);
        assert!(!s.state.ai_configured);
        assert_eq!(s.state.ai_label, None);
        assert!(saved.borrow().is_empty(), "nothing may persist without credentials");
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
        // React's wizard hook: the saved profile becomes the default.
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
        assert_eq!(s.state.step, Step::S2, "a failed save keeps the journey on step 2");
        assert!(!s.state.ai_configured);
        assert!(s.ai_error);
        assert_eq!(saved.borrow().len(), 1, "the port ran once");
        assert!(!s.ai_draft.saving);
    }
}
