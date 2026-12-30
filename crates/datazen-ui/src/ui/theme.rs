//! Application color and theme tokens.

use crate::support::color::{self, rgb};
use rune::tok;
use rune::Color;
use std::collections::HashMap;
use std::sync::RwLock;

pub use datazen_ui_api::types::{
    SettingsThemePreference as ThemePreference, ThemePreferenceMode as ThemeMode,
};

/// The theme picker labels and semantic icon IDs share the same pack keys.
pub(crate) const fn mode_key(mode: ThemeMode) -> &'static str {
    match mode {
        ThemeMode::Light => "theme.light",
        ThemeMode::Dark => "theme.dark",
        ThemeMode::System => "theme.system",
    }
}

/// Declare each semantic color once, in CSS override order. A missing
/// declaration keeps that mode's built-in value.
macro_rules! theme_tokens {
    ($($field:ident: $name:literal => ($light:expr, $dark:expr);)+) => {
        #[derive(Clone, Copy)]
        pub(crate) struct AppColors {
            $(pub $field: Color,)+
        }

        fn builtin_colors(dark: bool) -> AppColors {
            AppColors {
                $($field: if dark { $dark } else { $light },)+
            }
        }

        fn apply_css_palette(mut palette: AppColors, css: &str, dark: bool) -> Result<AppColors, String> {
            let declarations = root_color_declarations(css, dark);
            let color = |token: &str, current: Color| {
                if !declarations.contains_key(token) {
                    return Ok(current);
                }
                resolve_css_value(token, &declarations, 0)
                    .and_then(|value| parse_css_color(&value))
                    .ok_or_else(|| format!("unsupported theme color token {token}"))
            };
            $(palette.$field = color($name, palette.$field)?;)+
            Ok(palette)
        }
    };
}

theme_tokens! {
    surface: "--c-surface" => (rgb(0xf6f8fb), rgb(0x0b0e14));
    surface_alt: "--c-surface-alt" => (rgb(0xf1f5f9), rgb(0x0e121b));
    surface_raised: "--c-surface-raised" => (rgb(0xe8eef6), rgb(0x161b28));
    surface_inset: "--c-surface-inset" => (rgb(0xffffff), rgb(0x0a0d14));
    edge: "--c-edge" => (rgb(0xe1e8f1), rgb(0x1e2534));
    edge_hi: "--c-edge-hi" => (rgb(0xc6d2e1), rgb(0x2a3549));
    fg: "--c-fg" => (rgb(0x26364d), rgb(0xe6eaf2));
    fg_secondary: "--c-fg-secondary" => (rgb(0x58708d), rgb(0x8b94a7));
    fg_muted: "--c-fg-muted" => (rgb(0x8498af), rgb(0x5f6879));
    accent: "--c-accent" => (rgb(0x4fc3f7), rgb(0x4fc3f7));
    accent_hover: "--c-accent-2" => (rgb(0x6fd0fa), rgb(0x6fd0fa));
    on_accent: "--c-on-accent" => (Color::WHITE, rgb(0x04121b));
    success: "--c-success" => (rgb(0x18b77a), rgb(0x5fd08a));
    query_run: "--c-query-run" => (rgb(0x5fd08a), rgb(0x5fd08a));
    warning: "--c-warning" => (rgb(0xe39a27), rgb(0xfbbf24));
    danger: "--c-danger" => (rgb(0xe05252), rgb(0xff7b72));
    titlebar: "--c-titlebar" => (Color::WHITE, rgb(0x0a0d14));
    titlebar_fg: "--c-titlebar-fg" => (rgb(0x26364d), rgb(0xe6eaf2));
    titlebar_fg_muted: "--c-titlebar-fg-muted" => (rgb(0x7187a2), rgb(0x5f6879));
    titlebar_hover: "--c-titlebar-hover" => (rgb(0x4385f5).alpha(0.1), rgb(0x4fc3f7).alpha(0.16));
}

#[derive(Clone, Copy)]
pub(crate) struct NativeThemePalettes {
    pub light: AppColors,
    pub dark: AppColors,
}

type PaletteStore = RwLock<Option<NativeThemePalettes>>;

fn with_palettes<T>(f: impl FnOnce(&PaletteStore) -> T) -> T {
    // App windows share one palette. Unit tests run independent apps in parallel.
    #[cfg(not(test))]
    {
        static STORE: PaletteStore = RwLock::new(None);
        f(&STORE)
    }
    #[cfg(test)]
    {
        thread_local! {
            static STORE: PaletteStore = const { RwLock::new(None) };
        }
        STORE.with(f)
    }
}

pub(crate) fn colors(dark: bool) -> AppColors {
    with_palettes(|store| {
        let palettes = store.read().ok()?;
        let active = palettes.as_ref()?;
        Some(if dark { active.dark } else { active.light })
    })
    .unwrap_or_else(|| builtin_colors(dark))
}

pub(crate) fn set_native_theme_palettes(palettes: Option<NativeThemePalettes>) {
    with_palettes(|store| {
        if let Ok(mut current) = store.write() {
            *current = palettes;
        }
    });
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
    if value.starts_with('#') {
        // Theme CSS also accepts #rgba, which syntax presets do not.
        return if value.len() == 5 && value.is_ascii() {
            let alpha = u8::from_str_radix(&value[4..], 16).ok()?;
            Some(color::hex(&value[..4])?.alpha(f32::from(alpha * 17) / 255.0))
        } else {
            color::hex(value)
        };
    }
    let open = value.find('(')?;
    let function = value[..open].trim().to_ascii_lowercase();
    if function != "rgb" && function != "rgba" {
        return None;
    }
    let mut parts = value[open + 1..]
        .strip_suffix(')')?
        .split(|ch: char| matches!(ch, ',' | '/') || ch.is_ascii_whitespace())
        .filter(|token| !token.is_empty());
    let component = |v: &str, scale: f32| {
        let (number, max) = v.strip_suffix('%').map_or((v, scale), |p| (p, 100.0));
        Some(number.parse::<f32>().ok()?.clamp(0.0, max) / max)
    };
    let mut channel = || component(parts.next()?, 255.0);
    let channels = [channel()?, channel()?, channel()?];
    let alpha = parts.next().map_or(Some(1.0), |a| component(a, 1.0))?;
    parts.next().is_none().then(|| color::srgb(channels, alpha))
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
    fn concurrent_appearance_runtimes_keep_their_palettes_separate() {
        let custom =
            native_theme_palettes_from_css(":root { --c-surface: #123456; }", &["light".into()])
                .expect("valid light palette");
        set_native_theme_palettes(Some(custom));
        std::thread::scope(|scope| {
            scope.spawn(|| {
                set_native_theme_palettes(None);
                assert_eq!(colors(false).surface.r, builtin_colors(false).surface.r);
            });
        });
        let selected = colors(false);
        set_native_theme_palettes(None);
        assert_eq!(selected.surface.r, custom.light.surface.r);
    }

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
    #[test]
    fn css_short_alpha_colors_and_percent_channels_remain_linear() {
        assert_eq!(parse_css_color("#aB34"), parse_css_color("#aaBB3344"));
        assert_eq!(parse_css_color("#ab3"), Some(rgb(0xaabb33)));
        assert_eq!(parse_css_color("#é1"), None);
        assert_eq!(
            parse_css_color("rgb(256 0 -3 / 20%)"),
            Some(rgb(0xff0000).alpha(0.2))
        );
        assert_eq!(
            parse_css_color("rgba(0%, 100%, 0%, 1.5)"),
            Some(rgb(0x00ff00))
        );
        assert_eq!(parse_css_color("#１２"), None);
    }
}
