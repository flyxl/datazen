//! Shared manual-update card from React's `ManualUpdateSection` face.

use crate::ui::button::{self, KeyedButton};
use crate::ui::typography::KitText;
use std::rc::Rc;

use rune::{El, TextStyle, Tx};
use rune_kit::{ButtonVariant, Kit};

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
        let mut section = crate::ui::layout::stack("update-section", 20.0);
        section = section.child(section_title(
            k,
            layer,
            "update-section-title".to_owned(),
            t("settings.updater.title"),
            Some(t("settings.updater.manualDescription")),
        ));
        section = section.child(
            k.muted_text(variant_line(&self.variant), TEXT_XS)
                .key("update-variant"),
        );
        let mut open_releases =
            button::extra_large(t("settings.updater.openReleases"), ButtonVariant::Outline);
        if let Some(on_open_releases) = self.on_open_releases {
            open_releases =
                open_releases.on_press_tx(move |state: &mut S, tx| on_open_releases(state, tx));
        }
        section.child(
            crate::ui::layout::aligned_row("update-manual-actions", 12.0)
                .child(open_releases.build_keyed(k, "update-open-releases")),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manual_card_names_the_variant() {
        let card = ManualUpdateSection::<()>::new("akulaku");
        assert_eq!(
            variant_line(&card.variant),
            t("settings.updater.manualVariant").replace("{variant}", "akulaku")
        );
    }
}
