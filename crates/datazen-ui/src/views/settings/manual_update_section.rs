//! Shared manual-update card from React's `ManualUpdateSection` face.

use std::rc::Rc;

use rune::{col, row, text, El, TextStyle, Tx};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::i18n::t;
use crate::views::settings::settings_ui::section_title;

const TEXT_XS: TextStyle = TextStyle::new(12.0, 400.0);

pub(super) fn variant_line(variant: &str) -> String {
    t("settings.updater.manualVariant").replace("{variant}", variant)
}

/// The manual-channel face, reusable by hosts that have no updater state.
pub struct ManualUpdateSection<S: 'static> {
    variant: String,
    on_open_releases: Option<Rc<dyn Fn(&mut S, &mut Tx)>>,
}

impl<S: 'static> ManualUpdateSection<S> {
    pub fn new(variant: impl Into<String>) -> Self {
        Self {
            variant: variant.into(),
            on_open_releases: None,
        }
    }

    pub fn on_open_releases(mut self, f: impl Fn(&mut S, &mut Tx) + 'static) -> Self {
        self.on_open_releases = Some(Rc::new(f));
        self
    }

    pub fn build(self, k: &Kit, layer: &mut Vec<El>) -> El {
        let mut section = col().key("update-section").w_full().gap(20.0);
        section = section.child(section_title(
            k,
            layer,
            "update-section-title".to_owned(),
            t("settings.updater.title"),
            Some(t("settings.updater.manualDescription")),
        ));
        section = section.child(
            text(variant_line(&self.variant))
                .key("update-variant")
                .font(TEXT_XS)
                .color(k.c.text_muted),
        );
        let mut open_releases = Button::new(t("settings.updater.openReleases"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::ExtraLarge);
        if let Some(on_open_releases) = self.on_open_releases {
            open_releases =
                open_releases.on_press_tx(move |state: &mut S, tx| on_open_releases(state, tx));
        }
        section.child(
            row()
                .key("update-manual-actions")
                .w_full()
                .gap(12.0)
                .center_y()
                .child(open_releases.build(k).key("update-open-releases")),
        )
    }
}
