
use rune::Color;

use super::kit::kit;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CodePalette {
    pub keyword: Color,
    pub string: Color,
    pub comment: Color,
    pub number: Color,
}

pub fn code_palette(dark: bool) -> CodePalette {
    if dark {
        CodePalette {
            keyword: rune::oklch(0.72, 0.13, 305.0),
            string: rune::oklch(0.74, 0.12, 145.0),
            comment: rune::oklch(0.62, 0.02, 95.0),
            number: rune::oklch(0.78, 0.12, 70.0),
        }
    } else {
        CodePalette {
            keyword: rune::oklch(0.48, 0.16, 305.0),
            string: rune::oklch(0.50, 0.14, 145.0),
            comment: rune::oklch(0.52, 0.03, 95.0),
            number: rune::oklch(0.52, 0.14, 70.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct YamlPalette {
    pub comment: Color,
    pub keyword: Color,
    pub string: Color,
    pub number: Color,
    pub atom: Color,
    pub punctuation: Color,
    pub foreground: Color,
}

pub fn yaml_palette(dark: bool, foreground: Color) -> YamlPalette {
    let code = code_palette(dark);
    let (atom, punctuation) = if dark {
        (
            rune::oklch(0.74, 0.11, 70.0),
            rune::oklch(0.66, 0.02, 250.0),
        )
    } else {
        (
            rune::oklch(0.50, 0.13, 70.0),
            rune::oklch(0.45, 0.03, 250.0),
        )
    };
    YamlPalette {
        comment: code.comment,
        keyword: code.keyword,
        string: code.string,
        number: code.number,
        atom,
        punctuation,
        foreground,
    }
}

pub fn table_header_type_ink(sql_type: &str, dark: bool) -> Color {
    crate::support::data_type_colors::data_type_color(Some(sql_type), None, dark)
}

pub(crate) fn file_table_number_ink(dark: bool) -> Color {
    use crate::support::data_type_colors::{family_color, DataTypeFamily};
    family_color(DataTypeFamily::Number, dark)
}

pub(crate) fn file_header_sort_ink(dark: bool, active: bool) -> Color {
    let hex = if active {
        "#4fc3f7"
    } else if dark {
        "#5f6879"
    } else {
        "#8498af"
    };
    rune::color::hex(hex).expect("literal header sort color")
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridPalette {
    pub header_bg: Color,
    pub header_gutter_bg: Color,
    pub gutter_bg: Color,
    pub frozen_bg: Color,
    pub find_current: Color,
    pub find_hit: Color,
    pub active: Color,
    pub selected: Color,
    pub frozen_cell: Color,
    pub zebra_even: Color,
    pub zebra_odd_dark: Color,
    pub zebra_odd_light: Color,
}

pub fn grid_palette(dark: bool) -> GridPalette {
    let colors = &super::kit::kit(dark).c;
    let surface = colors.surface_base;
    let stripe = surface.mix(colors.surface_raised, 0.5);
    let selection = surface.mix(colors.bg_accent, if dark { 0.20 } else { 0.15 });
    let (find_current, find_hit) = if dark {
        (rune::oklch(0.55, 0.14, 85.0), rune::oklch(0.42, 0.10, 85.0))
    } else {
        (rune::oklch(0.86, 0.14, 85.0), rune::oklch(0.92, 0.10, 85.0))
    };
    GridPalette {
        header_bg: colors.layer_02,
        header_gutter_bg: colors.layer_02,
        gutter_bg: surface,
        frozen_bg: colors.layer_02,
        find_current,
        find_hit,
        active: selection.mix(colors.bg_accent, 0.15),
        selected: selection,
        frozen_cell: surface,
        zebra_even: surface,
        zebra_odd_dark: stripe,
        zebra_odd_light: stripe,
    }
}

pub(crate) fn sql_editor_gutter(dark: bool) -> (Color, Color, Color) {
    let [background, text, edge] = if dark {
        ["#111827", "#9ca3af", "#374151"]
    } else {
        ["#f1f5f9", "#64748b", "#cbd5e1"]
    };
    let color = |value| rune::color::hex(value).expect("literal SQL gutter color");
    (color(background), color(text), color(edge))
}

pub fn editor_bg(dark: bool) -> Color {
    if dark {
        rune::oklch(0.22, 0.03, 250.0)
    } else {
        rune::oklch(0.97, 0.01, 250.0)
    }
}

pub fn editor_selection_bg(dark: bool) -> Color {
    if dark {
        rune::oklch(0.34, 0.08, 250.0)
    } else {
        rune::oklch(0.86, 0.06, 250.0)
    }
}

pub fn editor_composition_underline(dark: bool) -> Color {
    if dark {
        rune::oklch(0.8, 0.1, 95.0)
    } else {
        rune::oklch(0.55, 0.12, 95.0)
    }
}

pub fn editor_caret_fill(main: bool, dark: bool) -> Color {
    if dark {
        if main {
            rune::oklch(0.9, 0.12, 250.0)
        } else {
            rune::oklch(0.8, 0.08, 250.0)
        }
    } else if main {
        rune::oklch(0.35, 0.10, 250.0)
    } else {
        rune::oklch(0.45, 0.08, 250.0)
    }
}

pub fn splitter_drag_fill(_dark: bool) -> Color {
    rune::oklch(0.5, 0.0, 0.0).alpha(0.2)
}

pub fn status_ok(_dark: bool) -> Color {
    rune::oklch(0.75, 0.12, 145.0)
}

pub fn status_fail(_dark: bool) -> Color {
    rune::oklch(0.7, 0.14, 25.0)
}

pub fn chart_bar_accent(_dark: bool) -> Color {
    rune::oklch(0.72, 0.13, 250.0)
}

pub fn warning_banner_fill(_dark: bool) -> Color {
    rune::oklcha(0.66, 0.15, 58.0, 0.14)
}

pub fn accent_tint_fill(dark: bool) -> Color {
    if dark {
        rune::oklcha(0.62, 0.17, 256.0, 0.14)
    } else {
        rune::oklcha(0.6, 0.17, 256.0, 0.14)
    }
}

pub fn status_pill_connected_bg(dark: bool) -> Color {
    if dark {
        rune::oklcha(0.7, 0.16, 152.0, 0.16)
    } else {
        rune::oklcha(0.55, 0.16, 152.0, 0.16)
    }
}

pub fn status_pill_connecting_bg(dark: bool) -> Color {
    if dark {
        rune::oklcha(0.66, 0.17, 256.0, 0.16)
    } else {
        rune::oklcha(0.6, 0.17, 256.0, 0.16)
    }
}

pub fn engine_badge_fill(dark: bool, hue: f32) -> Color {
    rune::oklch(if dark { 0.5 } else { 0.58 }, 0.12, hue)
}

pub fn badge_ink(_dark: bool) -> Color {
    rune::oklch(0.99, 0.005, 256.0)
}

pub fn on_accent(_dark: bool) -> Color {
    rune::oklch(0.985, 0.005, 256.0)
}

pub fn danger_text(dark: bool) -> Color {
    let c = kit(dark).c;
    c.danger.fg
}

pub fn alert_amber(_dark: bool) -> Color {
    rune::oklch(0.769, 0.164, 70.08)
}

pub fn timeout_amber(_dark: bool) -> Color {
    rune::oklch(0.828, 0.189, 84.429)
}

pub fn run_ok_emerald(_dark: bool) -> Color {
    rune::oklch(0.696, 0.17, 162.48)
}

pub fn ai_shield_local_trust(_dark: bool) -> Color {
    rune::color::hex("#34d399").unwrap_or(Color::WHITE)
}

pub fn ai_shield_enterprise_balanced(_dark: bool) -> Color {
    rune::color::hex("#fbbf24").unwrap_or(Color::WHITE)
}

pub fn ai_shield_cloud_strict(_dark: bool) -> Color {
    rune::color::hex("#60a5fa").unwrap_or(Color::WHITE)
}

pub fn ai_amber_border(_dark: bool) -> Color {
    rune::oklcha(0.769, 0.164, 70.08, 0.30)
}

pub fn ai_amber_fill(_dark: bool) -> Color {
    rune::oklcha(0.769, 0.164, 70.08, 0.10)
}

pub fn ai_amber_text(_dark: bool) -> Color {
    rune::oklch(0.924, 0.12, 95.08)
}

pub fn ai_preset_blue_border(_dark: bool) -> Color {
    rune::color::hex("#3b82f6").unwrap_or(Color::WHITE)
}

pub fn ai_preset_amber_border(_dark: bool) -> Color {
    rune::color::hex("#f59e0b").unwrap_or(Color::WHITE)
}

pub fn ai_preset_emerald_border(_dark: bool) -> Color {
    rune::color::hex("#10b981").unwrap_or(Color::WHITE)
}

pub fn ai_preset_purple_border(_dark: bool) -> Color {
    rune::color::hex("#a855f7").unwrap_or(Color::WHITE)
}

pub fn ai_shield_custom(_dark: bool) -> Color {
    rune::color::hex("#c084fc").unwrap_or(Color::WHITE)
}

pub(crate) fn er_edge() -> Color {
    rune::oklch(0.77, 0.115, 232.0)
}

pub(crate) fn er_highlight() -> Color {
    rune::oklch(0.73, 0.16, 85.0)
}

pub fn er_box_fill(dark: bool) -> Color {
    if dark {
        rune::oklch(0.24, 0.03, 250.0)
    } else {
        rune::oklch(0.96, 0.01, 250.0)
    }
}

pub fn brand_sidebar_gradient() -> (Color, Color) {
    (
        rune::oklch(0.186, 0.020, 262.0),
        rune::oklch(0.163, 0.016, 262.0),
    )
}

pub fn brand_sidebar_radial_tint() -> Color {
    rune::oklcha(0.773, 0.127, 231.0, 0.13)
}

pub fn edge_solid(dark: bool) -> Color {
    if dark {
        rune::color::hex("#1e2534").unwrap_or(Color::WHITE)
    } else {
        rune::color::hex("#e1e8f1").unwrap_or(Color::WHITE)
    }
}

pub fn welcome_card_gradient() -> (Color, Color) {
    (
        rune::color::hex("#121824").unwrap_or(Color::BLACK),
        rune::color::hex("#0f131c").unwrap_or(Color::BLACK),
    )
}

pub fn welcome_card_hover(dark: bool) -> Color {
    if dark {
        rune::color::hex("#141a26").unwrap_or(Color::BLACK)
    } else {
        rune::color::hex("#4fc3f7")
            .unwrap_or(Color::WHITE)
            .alpha(0.12)
    }
}
