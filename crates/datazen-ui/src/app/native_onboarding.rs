//! Linux first-run window. The real Main spec is registered but hidden until
//! completion. Its live adapter is constructed only after the durable commit.
use crate::{AppState, constants::{APP_FONTS, APP_FONT_FAMILIES}, i18n::t, views::onboarding::{
    SAMPLE_PRESET_SQL, OnboardingWizard, Step, WizardFooter, completed_onboarding_state,
    wizard_state::{WizardAction, WizardState, wizard_reducer},
}};
use datazen_ui_api::{BuiltinLanguage, DesktopAdapter};
use rune_kit::{Button, ButtonVariant, ControlSize};
use crate::ui::field::TextField;
use rune::TextEdit;
use crate::ui::kit::kit;
use rune::{App, AppHandle, AppSpec, Cx, El, WindowSpec, col, row, text};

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
    let width = cx.layout_size("onboarding-wizard").map(|size| size[0]).unwrap_or(960.);
    crate::i18n::with_language(s.locale.unwrap_or(BuiltinLanguage::English), || content(s, width))
}

fn content(s: &Journey, width: f32) -> El {
    let dark = false;
    let k = kit(dark);
    // AI and external client discovery are not wired in this slice.
    // Bare Rune text takes the window's default ink, not the local Light kit.
    // Set semantic ink on the raw text in both steps; buttons already paint
    // their labels from the Light kit supplied to build().
    let welcome = col().gap(12.)
        .child(text(t("onboarding.sidebar.heading"))
            .key("onboarding-welcome-title").font(rune::TextStyle::new(24., 700.)).color(k.c.text_base))
        .child(text(t("onboarding.native.skipHint"))
            .key("onboarding-welcome-intro").wrap().color(k.c.text_muted));
    let welcome = if s.sample_available {
        welcome.child(Button::new(t("onboarding.native.importDbx"))
            .on_press(|s: &mut Journey| {
                s.import.reset();
                s.import.requested = true;
                s.state = wizard_reducer(&s.state, &WizardAction::EnterImport);
            }).build(k).key("onboarding-entry-import"))
            .child(Button::new(t("onboarding.native.manualSQLite"))
            .on_press(|s: &mut Journey| {
                s.manual_requested = true;
                s.manual = ManualDraft::default();
                s.state = wizard_reducer(&s.state, &WizardAction::EnterManual);
            }).build(k).key("onboarding-entry-manual"))
            .child(Button::new(t("onboarding.s0.sampleCard").to_owned())
            .on_press(|s: &mut Journey| {
                s.sample_requested = true;
                s.state = wizard_reducer(&s.state, &WizardAction::EnterSample);
            }).build(&k).key("onboarding-entry-sample"))
    } else {
        welcome.child(text(t("onboarding.native.sampleUnavailable")).wrap()
            .key("onboarding-sample-unavailable").color(k.c.text_muted))
    };
    let footer = WizardFooter::<Journey>::new(Step::S0)
        .on_skip(|s| s.state = wizard_reducer(&s.state, &WizardAction::Skip)).build(dark);
    let done = review_setup(s, dark, width);
    let sample = col().gap(12.).key("onboarding-sample-confirm")
        .child(text(t("onboarding.s1.sampleTitle")).key("onboarding-sample-title")
            .font(rune::TextStyle::new(20., 700.)).color(k.c.text_base))
        .child(text(t("onboarding.s1.sampleSubtitle")).key("onboarding-sample-intro")
            .wrap().color(k.c.text_muted))
        .child(text(t("onboarding.native.sampleDeferred")).key("onboarding-sample-save-timing")
            .color(k.c.text_muted))
        .child(Button::new(t("onboarding.common.continue").to_owned())
            .on_press(|s: &mut Journey| s.state = wizard_reducer(&s.state, &WizardAction::Finish { ai_label: None }))
            .build(&k).key("onboarding-sample-continue"));
    let footer = if (s.sample_requested || s.manual_requested || s.import.requested) && s.state.step == Step::S1 {
        WizardFooter::<Journey>::new(Step::S1)
            .on_back(|s| { s.sample_requested = false; reset_manual(s); s.import.reset(); s.state = WizardState::initial(); })
            .on_skip(|s| { s.sample_requested = false; reset_manual(s); s.import.reset(); s.state = wizard_reducer(&WizardState::initial(), &WizardAction::Skip); })
            .build(dark)
    } else { footer };
    let wizard = OnboardingWizard::<Journey>::new().step(s.state.step).entry(s.state.entry).welcome(welcome)
        .sample(sample).manual(manual_step(s)).import(import::step(s)).done(done).footer(footer).build();
    let rail_width = light_rail_width(width);
    row().key("onboarding-wizard").w_full().h_full().fill(k.c.surface_base)
        .child(light_brand_rail(rail_width))
        .child(col().key("onboarding-window-main").grow(1.).min_w(0.).min_h(0.).child(wizard))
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

fn light_rail_width(width: f32) -> f32 {
    (width * (352. / 960.)).clamp(215., 352.)
}

fn light_brand_rail(width: f32) -> El {
    use crate::icons::{ICON_CONNECTIONS, ICON_DASHBOARDS, ICON_DOWNLOAD, ICON_SPARKLES};
    let k = kit(false);
    let narrow = width < 285.;
    let mut rail = col().key("onboarding-sidebar").w(width).shrink().h_full()
        .px(if narrow { 20. } else { 34. }).pt(if narrow { 22. } else { 40. })
        .fill(k.c.surface_base)
        .radial_gradient([0., 0.], [width * 0.9, 360.], &[(0., k.c.bg_accent.alpha(0.12)), (1., rune::Color::TRANSPARENT)])
        .border_sides([0., 1., 0., 0.], k.c.border_base)
        .child(row().key("onboarding-sidebar-brand").gap(10.).center_y().mb(if narrow { 18. } else { 38. })
            .child(rune::icon(&ICON_CONNECTIONS, 20.).color(k.c.text_accent))
            .child(text("DataZen").font(rune::TextStyle::new(16., 700.)).color(k.c.text_base)))
        .child(text(t("onboarding.sidebar.heading")).key("onboarding-sidebar-heading").wrap()
            .font(rune::TextStyle::new(if narrow { 20. } else { 26. }, 700.)).color(k.c.text_base).mb(12.))
        .child(text(t("onboarding.sidebar.desc")).key("onboarding-sidebar-desc").wrap()
            .font(rune::TextStyle::new(13.5, 400.).lh(22.)).color(k.c.text_muted).mb(if narrow { 12. } else { 26. }));
    for (icon, title, subtitle) in [
        (&ICON_DOWNLOAD, "onboarding.sidebar.importTitle", "onboarding.sidebar.importDesc"),
        (&ICON_SPARKLES, "onboarding.sidebar.aiTitle", "onboarding.sidebar.aiDesc"),
        (&ICON_DASHBOARDS, "onboarding.sidebar.dashboardTitle", "onboarding.sidebar.dashboardDesc"),
    ] {
        rail = rail.child(row().gap(12.).py(if narrow { 5. } else { 12. }).w_full()
            .child(col().size(30.,30.).shrink().center().radius(8.).fill(k.c.bg_accent.alpha(0.12))
                .child(rune::icon(icon, 16.).color(k.c.text_accent)))
            .child(col().min_w(0.).grow(1.).gap(4.)
                .child(text(t(title)).wrap().font(rune::TextStyle::new(13., 700.)).color(k.c.text_base))
                .child(text(t(subtitle)).wrap().font(rune::TextStyle::new(12., 400.)).color(k.c.text_muted))));
    }
    rail.child(rune::el().grow(1.)).child(text(crate::views::onboarding::version_label(env!("CARGO_PKG_VERSION")))
        .key("onboarding-version-label").font(rune::TextStyle::new(11., 400.)).color(k.c.text_muted).py(16.))
}

/// This is a review of the current draft, not a receipt for saved settings.
fn review_setup(s: &Journey, dark: bool, width: f32) -> El {
    let k = kit(dark);
    let (description, connection, storage) = if s.sample_requested {
        (
            t("onboarding.native.sampleDescription"),
            t("onboarding.native.samplePending"),
            t("onboarding.native.sampleStorage"),
        )
    } else if s.import.requested {
        let name = s.import.preview.as_ref().map_or("", |item| item.name.as_str());
        (t("onboarding.native.manualOpen"), name, t("onboarding.native.manualReadOnly"))
    } else if s.manual_requested {
        (t("onboarding.native.manualOpen"), s.manual.name.text.trim(), t("onboarding.native.manualReadOnly"))
    } else {
        (
            t("onboarding.native.skipDescription"),
            t("onboarding.s3.notConfigured"),
            t("onboarding.native.skipStorage"),
        )
    };
    let mut summary = col().key("onboarding-step-s3-summary").w_full().max_w(412.)
        .radius(k.radius.lg).border(0.75, k.c.border_base).fill(k.c.surface_base);
    for (key, label, value) in [
        ("onboarding-summary-connection", "onboarding.s3.connLabel", connection),
        ("onboarding-summary-ai", "onboarding.s3.aiLabel", t("onboarding.s3.aiNotConfigured")),
        ("onboarding-summary-storage", "onboarding.s3.storageLabel", storage),
    ] {
        summary = summary.child(row().key(key).w_full().px(16.).py(13.).gap(10.)
            .child(text(t(label).to_owned()).color(k.c.text_muted).wrap().min_w(0.).grow(1.0))
            .child(text(value.to_owned()).color(k.c.text_base).wrap().min_w(0.).shrink()));
    }
    // The review is centered inside its column, not across the entire pane.
    // The wizard seat already supplies 36pt side padding; add the remaining
    // 12pt of the React left gutter only when the wide review fits.
    let large = width >= 780.;
    let inset = if large { 12. } else { 0. };
    let review_width = (width - light_rail_width(width) - 72. - inset).clamp(0., 412.);
    let mut review = col().key("onboarding-step-s3").w(review_width).ml(inset).items_center()
        .gap(22.).pt(if large { 132. } else { 26. }).pb(24.)
        .child(text(t("onboarding.s3.title").to_owned()).key("onboarding-step-s3-title")
            .font(rune::TextStyle::new(25., 700.)).color(k.c.text_base))
        .child(text(description).key("onboarding-step-s3-subtitle").max_w(412.).wrap().color(k.c.text_muted))
        .child(summary);
    if s.error {
        review = review.child(text(t("onboarding.native.saveFailure"))
            .key("onboarding-save-error").color(k.c.text_base));
    }
    // Submit draws from bg_icon_button_contrast, which stock Light maps to
    // foreground navy. Rebind this single action to the existing brand accent.
    // Keep dark Light foreground ink on cyan for legibility.
    let mut action_kit = (*k).clone();
    action_kit.c.bg_icon_button_contrast = k.c.bg_accent;
    action_kit.c.submit_fg = k.c.text_base;
    action_kit.c.submit_icon = k.c.text_base;
    let mut actions = col().items_center().gap(8.);
    actions = actions.child(Button::new(t("onboarding.s3.openBtn").to_owned())
        .variant(ButtonVariant::Submit).control_size(ControlSize::ExtraLarge)
        .on_press(open).build(&action_kit).key("onboard-open-datazen"));
    if s.sample_requested || s.manual_requested || s.import.requested {
        actions = actions.child(Button::new(t("onboarding.common.back").to_owned())
            .variant(ButtonVariant::Outline).control_size(ControlSize::ExtraLarge)
            .on_press(|s: &mut Journey| {
                s.sample_requested = false;
                reset_manual(s);
                s.import.reset();
                s.error = false;
                s.state = WizardState::initial();
            }).build(k).key("onboarding-sample-back"));
    }
    review.child(actions)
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
