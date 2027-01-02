
use rune::{col, El};

use super::brand_sidebar::BrandSidebar;
use crate::ui::kit::kit;

pub struct OnboardingWindow {
    version: Option<String>,
    viewport_width: Option<f32>,
    wizard: Option<El>,
}

impl Default for OnboardingWindow {
    fn default() -> Self {
        Self::new()
    }
}

impl OnboardingWindow {
    pub fn new() -> Self {
        Self {
            version: None,
            viewport_width: None,
            wizard: None,
        }
    }

    crate::ui::setters! {
        pub version: impl Into<String> => Into::into => Some;
        pub wizard: El => Some;
    }

    crate::ui::setters! {
        pub(crate) viewport_width: f32 => Some;
    }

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
