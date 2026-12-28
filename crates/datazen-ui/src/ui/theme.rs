//! Application color and theme tokens.

use rune::tok;
use rune::Color;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// The default app appearance, mirroring packages/frontend/src/styles/themes.css.
#[derive(Clone, Copy)]
pub(crate) struct AppColors {
    pub surface: Color,
    pub surface_alt: Color,
    pub surface_raised: Color,
    pub surface_inset: Color,
    pub edge: Color,
    pub edge_hi: Color,
    pub fg: Color,
    pub fg_secondary: Color,
    pub fg_muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub on_accent: Color,
    pub success: Color,
    pub query_run: Color,
    pub warning: Color,
    pub danger: Color,
    pub titlebar: Color,
    pub titlebar_fg: Color,
    pub titlebar_fg_muted: Color,
    pub titlebar_hover: Color,
}

pub(crate) fn rgb(hex: u32) -> Color {
    let channel = |shift: u32| rune::color::srgb_decode(((hex >> shift) & 0xff) as f32 / 255.0);
    Color {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a: 1.0,
    }
}

#[derive(Clone, Copy)]
pub(crate) struct NativeThemePalettes {
    pub light: AppColors,
    pub dark: AppColors,
}

static NATIVE_THEME_PALETTES: OnceLock<RwLock<Option<NativeThemePalettes>>> = OnceLock::new();

pub(crate) fn colors(dark: bool) -> AppColors {
    if let Some(store) = NATIVE_THEME_PALETTES.get() {
        if let Ok(guard) = store.read() {
            if let Some(palettes) = *guard {
                return if dark { palettes.dark } else { palettes.light };
            }
        }
    }
    builtin_colors(dark)
}

pub(crate) fn set_native_theme_palettes(palettes: Option<NativeThemePalettes>) {
    let store = NATIVE_THEME_PALETTES.get_or_init(|| RwLock::new(None));
    if let Ok(mut current) = store.write() {
        *current = palettes;
    }
}

pub(crate) fn native_theme_palettes_from_css(
    css: &str,
    modes: &[String],
) -> Result<NativeThemePalettes, String> {
    if modes.is_empty()
        || modes
            .iter()
            .any(|mode| !matches!(mode.as_str(), "light" | "dark"))
    {
        return Err("theme contribution has unsupported color modes".into());
    }
    let light = if modes.iter().any(|mode| mode == "light") {
        apply_css_palette(builtin_colors(false), css, false)?
    } else {
        builtin_colors(false)
    };
    let dark = if modes.iter().any(|mode| mode == "dark") {
        apply_css_palette(builtin_colors(true), css, true)?
    } else {
        builtin_colors(true)
    };
    Ok(NativeThemePalettes { light, dark })
}

fn builtin_colors(dark: bool) -> AppColors {
    let accent = rgb(0x4fc3f7);
    let accent_hover = rgb(0x6fd0fa);
    let query_run = rgb(0x5fd08a);
    if dark {
        AppColors {
            surface: rgb(0x0b0e14),
            surface_alt: rgb(0x0e121b),
            surface_raised: rgb(0x161b28),
            surface_inset: rgb(0x0a0d14),
            edge: rgb(0x1e2534),
            edge_hi: rgb(0x2a3549),
            fg: rgb(0xe6eaf2),
            fg_secondary: rgb(0x8b94a7),
            fg_muted: rgb(0x5f6879),
            accent,
            accent_hover,
            on_accent: rgb(0x04121b),
            success: rgb(0x5fd08a),
            query_run,
            warning: rgb(0xfbbf24),
            danger: rgb(0xff7b72),
            titlebar: rgb(0x0a0d14),
            titlebar_fg: rgb(0xe6eaf2),
            titlebar_fg_muted: rgb(0x5f6879),
            titlebar_hover: accent.alpha(0.16),
        }
    } else {
        AppColors {
            surface: rgb(0xf6f8fb),
            surface_alt: rgb(0xf1f5f9),
            surface_raised: rgb(0xe8eef6),
            surface_inset: rgb(0xffffff),
            edge: rgb(0xe1e8f1),
            edge_hi: rgb(0xc6d2e1),
            fg: rgb(0x26364d),
            fg_secondary: rgb(0x58708d),
            fg_muted: rgb(0x8498af),
            accent,
            accent_hover,
            on_accent: Color::WHITE,
            success: rgb(0x18b77a),
            query_run,
            warning: rgb(0xe39a27),
            danger: rgb(0xe05252),
            titlebar: Color::WHITE,
            titlebar_fg: rgb(0x26364d),
            titlebar_fg_muted: rgb(0x7187a2),
            titlebar_hover: rgb(0x4385f5).alpha(0.1),
        }
    }
}

fn apply_css_palette(mut palette: AppColors, css: &str, dark: bool) -> Result<AppColors, String> {
    let declarations = root_color_declarations(css, dark);
    let mut color = |token: &str, current: Color| -> Result<Color, String> {
        let Some(value) = declarations.get(token) else {
            return Ok(current);
        };
        let resolved = resolve_css_value(token, &declarations, 0)
            .ok_or_else(|| format!("unsupported theme color token {token}"))?;
        parse_css_color(&resolved).ok_or_else(|| format!("unsupported theme color token {token}"))
    };
    palette.surface = color("--c-surface", palette.surface)?;
    palette.surface_alt = color("--c-surface-alt", palette.surface_alt)?;
    palette.surface_raised = color("--c-surface-raised", palette.surface_raised)?;
    palette.surface_inset = color("--c-surface-inset", palette.surface_inset)?;
    palette.edge = color("--c-edge", palette.edge)?;
    palette.edge_hi = color("--c-edge-hi", palette.edge_hi)?;
    palette.fg = color("--c-fg", palette.fg)?;
    palette.fg_secondary = color("--c-fg-secondary", palette.fg_secondary)?;
    palette.fg_muted = color("--c-fg-muted", palette.fg_muted)?;
    palette.accent = color("--c-accent", palette.accent)?;
    palette.accent_hover = color("--c-accent-2", palette.accent_hover)?;
    palette.on_accent = color("--c-on-accent", palette.on_accent)?;
    palette.success = color("--c-success", palette.success)?;
    palette.query_run = color("--c-query-run", palette.query_run)?;
    palette.warning = color("--c-warning", palette.warning)?;
    palette.danger = color("--c-danger", palette.danger)?;
    palette.titlebar = color("--c-titlebar", palette.titlebar)?;
    palette.titlebar_fg = color("--c-titlebar-fg", palette.titlebar_fg)?;
    palette.titlebar_fg_muted = color("--c-titlebar-fg-muted", palette.titlebar_fg_muted)?;
    palette.titlebar_hover = color("--c-titlebar-hover", palette.titlebar_hover)?;
    Ok(palette)
}

fn root_color_declarations(css: &str, dark: bool) -> HashMap<String, String> {
    let cleaned = strip_css_comments(css);
    let mut declarations = HashMap::new();
    let mut cursor = 0usize;
    while let Some(open_relative) = cleaned[cursor..].find('{') {
        let open = cursor + open_relative;
        let Some(close_relative) = cleaned[open + 1..].find('}') else {
            break;
        };
        let close = open + 1 + close_relative;
        let selector = cleaned[cursor..open].trim();
        if is_root_selector(selector, dark) {
            for declaration in cleaned[open + 1..close].split(';') {
                let Some((name, value)) = declaration.split_once(':') else {
                    continue;
                };
                let name = name.trim();
                if name.starts_with("--") {
                    declarations.insert(name.to_owned(), value.trim().to_owned());
                }
            }
        }
        cursor = close + 1;
    }
    declarations
}

fn is_root_selector(selector: &str, dark: bool) -> bool {
    selector.split(',').any(|part| {
        let part = part.trim();
        if dark {
            matches!(
                part,
                ".dark" | ":root.dark" | "html.dark" | "html:root.dark"
            )
        } else {
            matches!(part, ":root" | "html" | "html:root")
        }
    })
}

fn strip_css_comments(css: &str) -> String {
    let mut result = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        result.push_str(&rest[..start]);
        let after_start = &rest[start + 2..];
        let Some(end) = after_start.find("*/") else {
            break;
        };
        result.push(' ');
        rest = &after_start[end + 2..];
    }
    result.push_str(rest);
    result
}

fn resolve_css_value(
    token: &str,
    declarations: &HashMap<String, String>,
    depth: u8,
) -> Option<String> {
    if depth > 8 {
        return None;
    }
    let value = declarations.get(token)?.trim();
    let Some(inner) = value
        .strip_prefix("var(")
        .and_then(|value| value.strip_suffix(')'))
    else {
        return Some(value.to_owned());
    };
    let (reference, fallback) = inner.split_once(',').unwrap_or((inner, ""));
    let reference = reference.trim();
    if let Some(value) = declarations.get(reference) {
        if !value.trim().starts_with("var(") {
            return Some(value.trim().to_owned());
        }
        return resolve_css_value(reference, declarations, depth + 1);
    }
    if fallback.trim().is_empty() {
        None
    } else {
        let mut fallback_declarations = declarations.clone();
        fallback_declarations.insert(token.to_owned(), fallback.trim().to_owned());
        resolve_css_value(token, &fallback_declarations, depth + 1)
    }
}

fn parse_css_color(value: &str) -> Option<Color> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    let open = value.find('(')?;
    let function = value[..open].trim().to_ascii_lowercase();
    if function != "rgb" && function != "rgba" {
        return None;
    }
    let body = value[open + 1..].strip_suffix(')')?.replace('/', " ");
    let components: Vec<_> = body
        .split(|character: char| character == ',' || character.is_ascii_whitespace())
        .filter(|component| !component.is_empty())
        .collect();
    if !(components.len() == 3 || components.len() == 4) {
        return None;
    }
    let red = parse_rgb_component(components[0])?;
    let green = parse_rgb_component(components[1])?;
    let blue = parse_rgb_component(components[2])?;
    let alpha = components
        .get(3)
        .map_or(Some(1.0), |value| parse_alpha(value))?;
    Some(Color {
        r: rune::color::srgb_decode(red),
        g: rune::color::srgb_decode(green),
        b: rune::color::srgb_decode(blue),
        a: alpha,
    })
}

fn parse_rgb_component(value: &str) -> Option<f32> {
    if let Some(percent) = value.strip_suffix('%') {
        return percent
            .parse::<f32>()
            .ok()
            .map(|value| value.clamp(0.0, 100.0) / 100.0);
    }
    value
        .parse::<f32>()
        .ok()
        .map(|value| value.clamp(0.0, 255.0) / 255.0)
}

fn parse_alpha(value: &str) -> Option<f32> {
    if let Some(percent) = value.strip_suffix('%') {
        return percent
            .parse::<f32>()
            .ok()
            .map(|value| value.clamp(0.0, 100.0) / 100.0);
    }
    value.parse::<f32>().ok().map(|value| value.clamp(0.0, 1.0))
}

fn parse_hex_color(hex: &str) -> Option<Color> {
    let nibble = |index: usize| u8::from_str_radix(hex.get(index..index + 1)?, 16).ok();
    let byte = |index: usize| u8::from_str_radix(hex.get(index..index + 2)?, 16).ok();
    let (red, green, blue, alpha) = match hex.len() {
        3 => (nibble(0)? * 17, nibble(1)? * 17, nibble(2)? * 17, 255),
        4 => (
            nibble(0)? * 17,
            nibble(1)? * 17,
            nibble(2)? * 17,
            nibble(3)? * 17,
        ),
        6 => (byte(0)?, byte(2)?, byte(4)?, 255),
        8 => (byte(0)?, byte(2)?, byte(4)?, byte(6)?),
        _ => return None,
    };
    Some(Color {
        r: rune::color::srgb_decode(red as f32 / 255.0),
        g: rune::color::srgb_decode(green as f32 / 255.0),
        b: rune::color::srgb_decode(blue as f32 / 255.0),
        a: alpha as f32 / 255.0,
    })
}

pub(crate) fn app_theme(dark: bool) -> tok::Theme {
    let c = colors(dark);
    tok::Theme {
        bg: c.surface,
        card: c.surface_inset,
        card_border: c.edge,
        text: c.fg,
        text_secondary: c.fg_secondary,
        separator: c.edge,
        control_track: c.surface_alt,
        control_off: c.surface_raised,
        indicator: c.accent,
        hover: c.surface_raised,
        press: c.edge_hi,
        ..tok::theme(dark)
    }
}

pub(crate) fn accent(dark: bool) -> Color {
    colors(dark).accent
}

/// React's accent at 15% composited on the Settings rail's opaque
/// surface-alt. Blink and the native renderer quantize blend channels
/// differently; keep the sRGB result for this fixed backdrop.
pub(crate) fn settings_selected_fill(dark: bool) -> Color {
    rgb(if dark { 0x172c3b } else { 0xd9edf9 })
}

#[cfg(test)]
mod native_theme_pack_tests {
    use super::*;

    #[test]
    fn parses_light_and_dark_semantic_tokens_and_variable_references() {
        let palettes = native_theme_palettes_from_css(
            r#"
                /* Wapp palette */
                :root {
                  --brand-ink: #0f172a;
                  --c-surface: #f8fafc;
                  --c-fg: var(--brand-ink);
                  --c-titlebar-hover: rgba(1, 2, 3, 0.25);
                }
                .dark {
                  --c-surface: #12101f;
                  --c-accent: #a78bfa;
                }
            "#,
            &["light".into(), "dark".into()],
        )
        .expect("supported theme CSS parses");

        assert_eq!(palettes.light.surface.r, rgb(0xf8fafc).r);
        assert_eq!(palettes.light.fg.r, rgb(0x0f172a).r);
        assert_eq!(palettes.light.titlebar_hover.a, 0.25);
        assert_eq!(palettes.dark.surface.r, rgb(0x12101f).r);
        assert_eq!(palettes.dark.accent.r, rgb(0xa78bfa).r);
    }

    #[test]
    fn unsupported_mode_uses_the_builtin_palette_for_that_mode() {
        let palettes =
            native_theme_palettes_from_css(".dark { --c-surface: #12101f; }", &["dark".into()])
                .expect("dark-only contribution parses");
        assert_eq!(palettes.light.surface.r, builtin_colors(false).surface.r);
        assert_eq!(palettes.dark.surface.r, rgb(0x12101f).r);
    }

    #[test]
    fn malformed_declared_semantic_color_is_rejected() {
        let error = match native_theme_palettes_from_css(
            ":root { --c-surface: url(https://example.invalid/theme.png); }",
            &["light".into()],
        ) {
            Err(error) => error,
            Ok(_) => panic!("non-color values cannot become a native palette"),
        };
        assert_eq!(error, "unsupported theme color token --c-surface");
    }
}
