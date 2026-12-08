//! Port of `packages/frontend/src/windows/onboarding/onboardingLayout.ts`
//! (T287).
//!
//! The React file is the wizard shell's shared chrome metrics: four exported
//! Tailwind class constants consumed by `BrandSidebar.tsx` (aside padding,
//! footer height, chrome text) and `WizardFooter.tsx` (footer padding,
//! footer height, chrome text). Its one layout rule, stated in its own doc
//! comment: the brand sidebar's version row and the wizard's step-indicator
//! footer each render one line of small mono text, both rows must end on
//! the same bottom line, so they share one height and centre their content
//! inside it — never hard-code these values inside a single component.
//!
//! ## What maps where
//!
//! - Match the CSS pixel values in Rune logical units at 100% scale.
//! - `WIZARD_CHROME_TEXT_CLASS` (`text-[11.5px] font-mono text-fg-muted`)
//!   splits in two: the typographic half is [`chrome_text`] (11.5px mono,
//!   weight 400), the colour half (`text-fg-muted`) is applied by the
//!   callers through `kit(dark).c.text_faint`.
//! - This module absorbs the seam T021 left behind in `brand_sidebar.rs`:
//!   the sidebar's `ASIDE_PAD_X` / `FOOTER_HEIGHT` consts and its private
//!   `chrome_text` were the placeholder home for these values ("the seam
//!   T287 absorbs"); they now live here once, and `brand_sidebar.rs`
//!   re-exports them under their T021 names so the T021 audit's import
//!   path is untouched.
//! - Consumers: `brand_sidebar.rs` (T021) and the window shell
//!   (`onboarding_window.rs`, T072); `WizardFooter` (T247) and the wizard
//!   (T114) pick the constants up when they land.
//!
//! ## Keys
//!
//! None — the React file exports layout constants only and renders
//! nothing; its consumers document their own keys in their own modules.

use rune::{Color, TextStyle};
use rune_kit::Kit;

/// React `WIZARD_FOOTER_HEIGHT_CLASS` (`h-[56px]`, at 100%): the one
/// height the brand sidebar's version row and the wizard's step-indicator
/// footer share, so both lines of chrome text end on the same bottom line.
pub const WIZARD_FOOTER_HEIGHT: f32 = 56.0;

/// React `WIZARD_FOOTER_PX_CLASS` (`px-[48px]`, at 100%): the
/// right-hand footer's horizontal rhythm.
pub const WIZARD_FOOTER_PX: f32 = 48.0;

/// React `WIZARD_ASIDE_PX_CLASS` (`px-[34px]`, at 100%): the brand
/// sidebar's horizontal rhythm.
pub const WIZARD_ASIDE_PX: f32 = 34.0;

/// React `WIZARD_CHROME_TEXT_CLASS`'s typographic half
/// (`text-[11.5px] font-mono`, at 100%): the version label and
/// the step indicator's shared small mono text. The class's `text-fg-muted`
/// colour half is the caller's (`kit(dark).c.text_muted`).
pub fn chrome_text() -> TextStyle {
    TextStyle::new(11.5, 400.0).lh(17.25).mono()
}

/// Keep the full React column at the standard size; preserve room for the
/// form at the existing smaller native window sizes.
pub(crate) fn aside_width_for(viewport_width: f32) -> f32 {
    (viewport_width - 552.0).clamp(140.0, super::brand_sidebar::ASIDE_WIDTH)
}

/// Scope React's flat accent primary action to the onboarding wizard.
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

    /// At 1× Rune units match desktop logical pixels.
    #[test]
    fn matches_react_at_one_x() {
        assert_eq!(WIZARD_FOOTER_HEIGHT, 56.0); // h-[56px]
        assert_eq!(WIZARD_FOOTER_PX, 48.0); // px-[48px]
        assert_eq!(WIZARD_ASIDE_PX, 34.0); // px-[34px]
    }

    /// The file's one rule: both chrome rows share the height and centre
    /// their content inside it (`items-center`), so the mono chrome text —
    /// its default 1.25 line height included — must fit the shared height.
    #[test]
    fn the_chrome_text_fits_the_shared_footer_height() {
        let style = chrome_text();
        assert_eq!(style.size, 11.5); // text-[11.5px]
        assert_eq!(style.weight, 400.0); // font-normal
        assert_eq!(style.family, Family::Mono); // font-mono
        assert!(
            style.line_px() <= WIZARD_FOOTER_HEIGHT,
            "the chrome text ({}pt line) must fit the {}pt shared footer height",
            style.line_px(),
            WIZARD_FOOTER_HEIGHT
        );
    }

    /// The two horizontal rhythms stay distinct values, as in React: the
    /// sidebar's 34px column is the narrower band, the footer's 48px the
    /// wider one — pinning that the constants were not transposed.
    #[test]
    fn the_aside_rhythm_is_narrower_than_the_footer_band() {
        assert!(WIZARD_ASIDE_PX < WIZARD_FOOTER_PX);
        assert!(WIZARD_ASIDE_PX > 0.0 && WIZARD_FOOTER_PX > 0.0);
    }
}
