
#![allow(dead_code)]

use std::rc::Rc;

use crate::ui::layout;
use rune::{col, El, ScrollSpec};

use super::onboarding_layout::WIZARD_FOOTER_HEIGHT;
pub use super::wizard_state::{Entry, Step};
pub use super::use_detected_import_source::ImportApp;

type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ImportSource {
    #[default]
    File,
    App(ImportApp),
}

pub const SAMPLE_PRESET_SQL: &str =
    "SELECT region, SUM(amount) AS total\nFROM demo_sales\nGROUP BY region\nORDER BY total DESC;";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostOnboardingSampleVm {
    pub connection_name: String,
    pub sql: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FinishPath {
    FinishUnconfigured,
    RequestSave,
}

pub struct FooterWiring<S: 'static> {
    pub step: Step,
    pub can_continue: bool,
    pub show_continue: bool,
    pub show_finish: bool,
    pub busy: bool,
    pub on_skip: Option<ActionFn<S>>,
    pub on_back: Option<ActionFn<S>>,
    pub on_continue: Option<ActionFn<S>>,
    pub on_finish: Option<ActionFn<S>>,
}

pub struct OnboardingWizard<S: 'static> {
    step: Step,
    entry: Entry,
    can_continue: bool,
    connection_name: Option<String>,
    has_credentials: bool,
    busy: bool,
    import_source: ImportSource,
    welcome: Option<El>,
    manual: Option<El>,
    import: Option<El>,
    sample: Option<El>,
    ai: Option<El>,
    done: Option<El>,
    footer: Option<El>,
    on_skip: Option<ActionFn<S>>,
    on_back: Option<ActionFn<S>>,
    on_continue: Option<ActionFn<S>>,
    on_finish: Option<ActionFn<S>>,
    on_open: Option<ActionFn<S>>,
}

impl<S: 'static> Default for OnboardingWizard<S> {
    fn default() -> Self {
        Self::new()
    }
}

impl<S: 'static> OnboardingWizard<S> {
    pub fn new() -> Self {
        Self {
            step: Step::S0,
            entry: Entry::Manual,
            can_continue: false,
            connection_name: None,
            has_credentials: false,
            busy: false,
            import_source: ImportSource::File,
            welcome: None,
            manual: None,
            import: None,
            sample: None,
            ai: None,
            done: None,
            footer: None,
            on_skip: None,
            on_back: None,
            on_continue: None,
            on_finish: None,
            on_open: None,
        }
    }


    crate::ui::setters! {
        pub step: Step;
        pub entry: Entry;
        pub can_continue: bool;
        pub has_credentials: bool;
        pub busy: bool;
        pub connection_name: impl Into<String> => Into::into => Some;
    }


    crate::ui::setters! {
        pub welcome: El => Some;
        pub manual: El => Some;
        pub import: El => Some;
        pub sample: El => Some;
        pub ai: El => Some;
        pub done: El => Some;
        pub footer: El => Some;
    }


    crate::ui::callbacks! {
        on_skip(&mut S);
        on_back(&mut S);
        on_continue(&mut S);
        on_finish(&mut S);
        on_open(&mut S);
    }


    pub fn footer_wiring(&self) -> FooterWiring<S> {
        FooterWiring {
            step: self.step,
            can_continue: self.can_continue,
            show_continue: self.step == Step::S1 && self.entry != Entry::Manual,
            show_finish: self.step == Step::S2,
            busy: self.busy,
            on_skip: self.on_skip.clone(),
            on_back: self.on_back.clone(),
            on_continue: self.on_continue.clone(),
            on_finish: self.on_finish.clone(),
        }
    }

    pub fn finish_path(&self) -> FinishPath {
        if self.has_credentials {
            FinishPath::RequestSave
        } else {
            FinishPath::FinishUnconfigured
        }
    }

    pub fn post_onboarding_sample(&self) -> Option<PostOnboardingSampleVm> {
        if self.entry != Entry::Sample {
            return None;
        }
        self.connection_name
            .as_ref()
            .map(|name| PostOnboardingSampleVm {
                connection_name: name.clone(),
                sql: SAMPLE_PRESET_SQL.to_owned(),
            })
    }

    pub fn open_action(&self) -> Option<ActionFn<S>> {
        self.on_open.clone()
    }

    pub fn import_source(&self) -> ImportSource {
        self.import_source
    }

    pub fn resync_detected(&mut self, detected: Option<ImportApp>) {
        if let Some(app) = detected {
            self.import_source = ImportSource::App(app);
        }
    }


    pub fn build(self) -> El {
        self.build_in(None)
    }

    pub(crate) fn build_for_height(self, height: f32) -> El {
        self.build_in(Some(height))
    }

    fn build_in(self, height: Option<f32>) -> El {
        let OnboardingWizard {
            step,
            entry,
            welcome,
            manual,
            import,
            sample,
            ai,
            done,
            footer,
            ..
        } = self;

        let mut step_seat = match (step, entry) {
            (Step::S0, _) => seat("onboarding-wizard-step-s0", welcome),
            (Step::S1, Entry::Manual) => seat("onboarding-wizard-step-s1-manual", manual),
            (Step::S1, Entry::Import) => seat("onboarding-wizard-step-s1-import", import),
            (Step::S1, Entry::Sample) => seat("onboarding-wizard-step-s1-sample", sample),
            (Step::S2, _) => seat("onboarding-wizard-step-s2", ai),
            (Step::S3, _) => seat("onboarding-wizard-step-s3", done),
        };

        if step == Step::S1 && matches!(entry, Entry::Manual | Entry::Import) {
            if let Some(height) = height {
                step_seat = step_seat.h((height - WIZARD_FOOTER_HEIGHT - 72.0).max(300.0));
            }
        }

        if step == Step::S2 && height.is_some_and(|h| h < 860.0) {
            step_seat = step_seat.pr(9.0);
        }

        let content = col()
            .key("onboarding-wizard-content")
            .grow(1.0)
            .min_h(0.0)
            .pt(40.0)
            .px(48.0)
            .pb(32.0)
            .scroll(ScrollSpec::default())
            .child(step_seat);

        let mut body = layout::pane("onboarding-wizard-body").child(content);

        if step != Step::S3 {
            let mut footer_seat = layout::full_column("onboarding-wizard-footer")
                .shrink()
                .h(WIZARD_FOOTER_HEIGHT);
            if let Some(footer) = footer {
                footer_seat = footer_seat.child(footer);
            }
            body = body.child(footer_seat);
        }

        body
    }
}

fn seat(key: &'static str, fed: Option<El>) -> El {
    let mut mount = layout::full_column(key);
    if let Some(el) = fed {
        mount = mount.child(el);
    }
    mount
}

pub fn visible_step_number(step: Step) -> Option<u8> {
    match super::wizard_state::step_index_for(step) {
        0 => None,
        index => Some(index),
    }
}
