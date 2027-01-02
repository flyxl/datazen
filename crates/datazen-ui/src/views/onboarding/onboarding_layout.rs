
use rune::{Color, TextStyle};
use rune_kit::Kit;

pub const WIZARD_FOOTER_HEIGHT: f32 = 56.0;

pub const WIZARD_FOOTER_PX: f32 = 48.0;

pub const WIZARD_ASIDE_PX: f32 = 34.0;

pub fn chrome_text() -> TextStyle {
    TextStyle::new(11.5, 400.0).lh(17.25).mono()
}

pub(crate) fn aside_width_for(viewport_width: f32) -> f32 {
    (viewport_width - 552.0).clamp(140.0, super::brand_sidebar::ASIDE_WIDTH)
}

pub(crate) fn primary_kit(kit: &Kit) -> Kit {
    let mut buttons = kit.clone();
    buttons.c.bg_icon_button_contrast = kit.c.bg_accent;
    buttons.c.submit_highlight = Color::TRANSPARENT;
    buttons.elevation.button_contrast.clear();
    buttons
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::Family;

    #[test]
    fn matches_react_at_one_x() {
        assert_eq!(WIZARD_FOOTER_HEIGHT, 56.0);
        assert_eq!(WIZARD_FOOTER_PX, 48.0);
        assert_eq!(WIZARD_ASIDE_PX, 34.0);
    }

    #[test]
    fn the_chrome_text_fits_the_shared_footer_height() {
        let style = chrome_text();
        assert_eq!(style.size, 11.5);
        assert_eq!(style.weight, 400.0);
        assert_eq!(style.family, Family::Mono);
        assert!(
            style.line_px() <= WIZARD_FOOTER_HEIGHT,
            "the chrome text ({}pt line) must fit the {}pt shared footer height",
            style.line_px(),
            WIZARD_FOOTER_HEIGHT
        );
    }

    #[test]
    fn the_aside_rhythm_is_narrower_than_the_footer_band() {
        assert!(WIZARD_ASIDE_PX < WIZARD_FOOTER_PX);
        assert!(WIZARD_ASIDE_PX > 0.0 && WIZARD_FOOTER_PX > 0.0);
    }
}
