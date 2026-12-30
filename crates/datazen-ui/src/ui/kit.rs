//! DataZen's branded entry point into `rune-kit`.

use std::sync::OnceLock;

use rune::Shadow;
use rune_kit::{ButtonMetrics, BySize, IconButtonMetrics, Kit};

use super::theme::colors;

static DARK: OnceLock<Kit> = OnceLock::new();
static LIGHT: OnceLock<Kit> = OnceLock::new();

// Keep the kit's per-size geometry and leave the shared radii for other controls intact.
fn with_button_radius<T>(mut sizes: BySize<T>, radius: impl Fn(&mut T) -> &mut f32) -> BySize<T> {
    for size in [
        &mut sizes.mini,
        &mut sizes.small,
        &mut sizes.regular,
        &mut sizes.large,
        &mut sizes.extra_large,
    ] {
        *radius(size) = super::BUTTON_RADIUS;
    }
    sizes
}

pub(crate) fn primary_kit(dark: bool) -> Kit {
    let mut primary = kit(dark).clone();
    let app = colors(dark);
    primary.c.bg_button_neutral = app.accent;
    primary.c.text_base = app.on_accent;
    primary.c.hover = app.accent_hover;
    primary
}

pub fn kit(dark: bool) -> &'static Kit {
    let slot = if dark { &DARK } else { &LIGHT };
    slot.get_or_init(|| {
        let mut kit = Kit::neutral(dark);
        kit.metrics.button = Some(with_button_radius(ButtonMetrics::kit(&kit), |m| {
            &mut m.radius
        }));
        kit.metrics.icon_button = Some(with_button_radius(IconButtonMetrics::kit(&kit), |m| {
            &mut m.radius
        }));
        let app = colors(dark);
        let c = &mut kit.c;
        c.page = app.surface;
        c.bg_base = app.surface_inset;
        c.bg_deep = app.surface;
        c.layer_01 = app.surface;
        c.layer_02 = app.surface_alt;
        c.layer_03 = app.surface_raised;
        c.layer_04 = app.edge_hi;
        c.bg_inverse = app.fg;
        c.bg_contrast = app.fg;
        c.bg_button_neutral = app.surface;
        // Rune Kit uses this slot for both button and icon Submit skins.
        c.bg_icon_button_contrast = app.accent;
        c.submit_highlight = rune::Color::TRANSPARENT;
        c.bg_accent = app.accent;
        c.submit_fg = app.on_accent;
        c.submit_icon = app.on_accent;
        c.submit_hover = app.accent_hover;
        c.text_base = app.fg;
        c.text_muted = app.fg_secondary;
        c.text_faint = app.fg_muted;
        c.text_inverse = app.surface_inset;
        c.text_contrast = app.surface_inset;
        c.text_accent = app.accent;
        c.icon_base = app.fg;
        c.icon_muted = app.fg_secondary;
        c.icon_faint = app.fg_muted;
        c.icon_inverse = app.surface_inset;
        c.icon_contrast = app.surface_inset;
        c.icon_accent = app.accent;
        c.border_muted = app.edge;
        c.border_base = app.edge;
        c.border_strong = app.edge_hi;
        c.border_focus = app.accent;
        c.hover = app.surface_raised;
        c.pressed = app.edge_hi;
        for (status, color) in [
            (&mut c.success, app.success),
            (&mut c.warning, app.warning),
            (&mut c.danger, app.danger),
            (&mut c.info, app.accent),
        ] {
            status.fg = color;
            status.icon = color;
        }
        c.surface_base = app.surface;
        c.surface_weak = app.surface_alt;
        c.surface_hover = app.surface_raised;
        c.surface_raised = app.surface_raised;
        c.surface_raised_base = app.surface_inset;
        c.surface_raised_hover = app.surface_raised;
        c.surface_float = app.surface_inset;
        c.surface_disabled = app.surface_alt;
        c.border_weak = app.edge;
        c.border_hover = app.edge_hi;
        c.border_active = app.accent;
        c.border_disabled = app.edge;
        c.text_strong = app.fg;
        c.text_weak = app.fg_secondary;
        c.text_invert_strong = app.surface_inset;
        c.icon_weaker = app.fg_muted;
        c.std_border = app.edge;
        c.std_icon = app.fg_secondary;
        c.std_icon_invert = app.surface_inset;
        c.std_icon_strong = app.fg;
        c.std_text = app.fg;
        kit.ring = Some(|palette| palette.border_base);
        kit.elevation = kit.elevation.with_input(vec![Shadow {
            spread: 0.5,
            color: app.edge,
            ..Shadow::default()
        }]);
        kit
    })
}

/// Dialog fields use the weaker surface against the main panel.
pub(crate) fn dialog_kit(dark: bool) -> Kit {
    let mut dialog = kit(dark).clone();
    dialog.c.bg_base = dialog.c.surface_weak;
    dialog
}

pub(crate) fn solid_danger(kit: &Kit) -> Kit {
    let mut danger = kit.clone();
    danger.c.bg_button_neutral = kit.c.danger.fg;
    danger.c.danger.fg = kit.c.submit_fg;
    danger.c.hover = kit.c.hover.alpha(0.12);
    danger.c.pressed = kit.c.pressed.alpha(0.20);
    danger
}

/// Use the theme's one-point outline without overriding a control's own
/// background unless the caller explicitly supplies a fill.
pub(crate) trait KitBorder: Sized {
    fn outlined(self, kit: &Kit, radius: f32) -> Self;
    fn framed(self, kit: &Kit, radius: f32, fill: rune::Color) -> Self;
}

impl KitBorder for rune::El {
    fn outlined(self, kit: &Kit, radius: f32) -> Self {
        self.radius(radius).border(1.0, kit.c.border_base)
    }

    fn framed(self, kit: &Kit, radius: f32, fill: rune::Color) -> Self {
        self.outlined(kit, radius).fill(fill)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn submit_actions_use_the_theme_accent_and_its_own_foreground_in_both_modes() {
        for dark in [false, true] {
            let app = colors(dark);
            for c in [&kit(dark).c, &dialog_kit(dark).c] {
                assert_eq!(c.bg_icon_button_contrast, app.accent);
                assert_eq!(c.submit_fg, app.on_accent);
                assert_eq!(c.submit_icon, app.on_accent);
                assert_eq!(c.submit_hover, app.accent_hover);
                assert_eq!(c.submit_highlight, rune::Color::TRANSPARENT);
                assert_eq!(c.bg_contrast, app.fg);
            }
        }
    }
}
