
use std::rc::Rc;

use rune::{col, El};

use super::brand_sidebar::BrandSidebar;
use crate::ui::kit::kit;

type ActionFn<S> = Rc<dyn Fn(&mut S) + 'static>;

#[allow(dead_code)]
pub struct OnboardingWindow<S: 'static> {
    version: Option<String>,
    viewport_width: Option<f32>,
    wizard: Option<El>,
    on_complete: Option<ActionFn<S>>,
}

impl<S: 'static> Default for OnboardingWindow<S> {
    fn default() -> Self {
        Self::new()
    }
}

#[allow(dead_code)]
impl<S: 'static> OnboardingWindow<S> {
    #[allow(dead_code)]
    pub fn new() -> Self {
        Self {
            version: None,
            viewport_width: None,
            wizard: None,
            on_complete: None,
        }
    }

    crate::ui::setters! {
        #[allow(dead_code)]
        pub version: impl Into<String> => Into::into => Some;
        #[allow(dead_code)]
        pub wizard: El => Some;
    }

    #[allow(dead_code)]
    pub fn on_complete(mut self, f: impl Fn(&mut S) + 'static) -> Self {
        self.on_complete = Some(Rc::new(f));
        self
    }

    #[allow(dead_code)]
    pub fn completion_action(&self) -> Option<ActionFn<S>> {
        self.on_complete.clone()
    }

    crate::ui::setters! {
        pub(crate) viewport_width: f32 => Some;
    }

    #[allow(dead_code)]
    pub fn build(self, dark: bool) -> El {
        let k = kit(dark);

        let mut sidebar = BrandSidebar::new();
        if let Some(width) = self.viewport_width {
            sidebar = sidebar.width(super::onboarding_layout::aside_width_for(width));
        }
        if let Some(version) = &self.version {
            sidebar = sidebar.version(version.clone());
        }

        let mut main = col()
            .key("onboarding-window-main")
            .grow(1.0)
            .min_h(0.0)
            .min_w(0.0);
        if let Some(wizard) = self.wizard {
            main = main.child(wizard);
        }

        crate::ui::layout::full_row("onboarding-wizard")
            .h_full()
            .fill(k.c.surface_base)
            .child(sidebar.build(dark))
            .child(main)
    }
}
