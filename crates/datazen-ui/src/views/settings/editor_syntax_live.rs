//! Built-in syntax themes for the actual native SQL workspace.
use datazen_ui_api::{EditorFontFamily, SqlSyntaxTheme, SQL_SYNTAX_PRESETS};
use rune::{col, text, Color, El, Span, TextStyle};
use rune_kit::Kit;

use super::{
    settings_content_state::SettingsSelect,
    settings_ui::{self, setting_row, ToggleRow},
};
use crate::components::sql_syntax_preview::live_sample_spans;
use crate::i18n::t;
use crate::icons::{ICON_SYNTAX_CHEVRON_DOWN, ICON_SYNTAX_CHEVRON_UP};
use crate::sql_editor::SyntaxPalette;
use crate::state_def::AppState;
use crate::ui::select::Select;

fn font_label(family: EditorFontFamily) -> &'static str {
    match family {
        EditorFontFamily::Bundled => t("settings.nativeEditorFont.bundled"),
        EditorFontFamily::System => t("settings.nativeEditorFont.system"),
    }
}

pub(super) fn font_family_row(state: &AppState, kit: &Kit, overlays: &mut Vec<El>) -> El {
    let label = t("settings.fontFamily");
    let which = SettingsSelect::EditorFontFamily;
    let select = Select::new(
        "settings-editor-font-family",
        &EditorFontFamily::MODES.map(font_label),
    )
    .values(&EditorFontFamily::MODES.map(EditorFontFamily::css_family))
    .current(Some(font_label(state.editor_font_family())))
    .label(label)
    .open(state.settings_content.open_select == Some(which))
    .on_toggle(move |state: &mut AppState| {
        if state.active == crate::types::Section::Settings && state.settings_section() == "editor" {
            state.settings_content.toggle_select(which);
        }
    })
    .on_close(move |state: &mut AppState| {
        if state.settings_content.open_select == Some(which) {
            state.settings_content.close_select();
        }
    })
    .on_choose(|state: &mut AppState, value, _tx| {
        if let Some(family) = EditorFontFamily::from_css_family(value) {
            state.save_editor_font_family(family);
        }
    });
    let field = editor_preference_trigger(select, &editor_field_kit(kit), overlays);
    setting_row(
        kit,
        overlays,
        "settings-editor-font-family-row".to_owned(),
        label,
        None,
        field,
    )
}

pub(super) fn completion_quote_policy_row(
    state: &AppState,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    use datazen_ui_api::NativeEditorCompletionQuotePolicy as Policy;

    let label = t("settings.editorCompletionQuotePolicy");
    let labels = [
        t("settings.quotePolicy.unquoted"),
        t("settings.quotePolicy.both"),
        t("settings.quotePolicy.always"),
    ];
    let policies = [Policy::Unquoted, Policy::Both, Policy::Always];
    let current = match state.editor_completion_quote_policy() {
        Policy::Unquoted => labels[0],
        Policy::Both => labels[1],
        Policy::Always => labels[2],
    };
    let which = SettingsSelect::QuotePolicy;
    let select = Select::new("settings-completion-quote-policy", &labels)
        .values(&policies.map(Policy::as_wire))
        .current(Some(current))
        .label(label)
        .open(state.settings_content.open_select == Some(which))
        .on_toggle(move |state: &mut AppState| {
            if state.active == crate::types::Section::Settings
                && state.settings_section() == "editor"
            {
                state.settings_content.toggle_select(which);
            }
        })
        .on_close(move |state: &mut AppState| {
            if state.settings_content.open_select == Some(which) {
                state.settings_content.close_select();
            }
        })
        .on_choose(|state: &mut AppState, value, _tx| {
            if let Some(policy) = Policy::from_wire(value) {
                state.save_editor_completion_quote_policy(policy);
            }
        });
    let mut field = editor_preference_trigger(select, &editor_field_kit(kit), overlays);
    if state.settings_content.open_select.is_none() {
        field = field.on_key(|state: &mut AppState, event, tx| {
            if event.key != rune::Key::Enter
                || event.mods != rune::Mods::default()
                || tx.focused() != Some("settings-completion-quote-policy-trigger")
                || state.active != crate::types::Section::Settings
                || state.settings_section() != "editor"
                || state.settings_content.open_select.is_some()
            {
                return false;
            }
            if !tx.key_repeat() {
                state
                    .settings_content
                    .toggle_select(SettingsSelect::QuotePolicy);
            }
            true
        });
    }
    setting_row(
        kit,
        overlays,
        "settings-completion-quote-policy-row".to_owned(),
        label,
        Some(t("settings.editorCompletionQuotePolicyHint")),
        field,
    )
}

pub(super) fn completion_include_table_prefix_row(
    state: &AppState,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let label = t("settings.editorCompletionIncludeTablePrefix");
    settings_ui::toggle_row(
        kit,
        overlays,
        ToggleRow {
            key: "settings-completion-table-prefix".to_owned(),
            label,
            hint: None,
            checked: state.editor_completion_include_table_prefix(),
            disabled: false,
        },
        std::rc::Rc::new(AppState::save_editor_completion_include_table_prefix),
    )
}

const THEME_SELECT: &str = "settings-sql-syntax-theme";
const THEME_TRIGGER: &str = "settings-sql-syntax-theme-trigger";

pub(super) fn row(state: &AppState, dark: bool, kit: &Kit, overlays: &mut Vec<El>) -> El {
    let theme = state.sql_syntax_theme();
    let current = SQL_SYNTAX_PRESETS
        .iter()
        .find(|preset| preset.id == theme.id())
        .expect("validated preset ID");
    let labels = SQL_SYNTAX_PRESETS.map(|preset| preset.label);
    let values = SQL_SYNTAX_PRESETS.map(|preset| preset.id);
    let label = t("settings.sqlSyntaxTheme");
    let open = state.settings_content.open_select == Some(SettingsSelect::SyntaxTheme);
    let select = Select::new(THEME_SELECT, &labels)
        .values(&values)
        .current(Some(current.label))
        .label(label)
        .open(open)
        .on_toggle(|state: &mut AppState| {
            if state.active == crate::types::Section::Settings
                && state.settings_section() == "editor"
            {
                state
                    .settings_content
                    .toggle_select(SettingsSelect::SyntaxTheme);
            }
        })
        .on_close(|state: &mut AppState| {
            if state.settings_content.open_select == Some(SettingsSelect::SyntaxTheme) {
                state.settings_content.close_select();
            }
        })
        .on_choose(|state: &mut AppState, value, _tx| {
            if let Some(theme) = SqlSyntaxTheme::from_id(value) {
                state.save_sql_syntax_theme(theme);
            }
        });
    let select = theme_select_trigger(select, kit, overlays, open);
    setting_row(
        kit,
        overlays,
        "settings-live-syntax-theme".to_owned(),
        label,
        Some(t("settings.sqlSyntaxThemeHint")),
        col().w_full().gap(8.0).child(select).child(preview(
            SyntaxPalette::preview(theme, dark),
            if dark { current.dark } else { current.light },
            state.editor_font_family(),
            dark,
            kit,
        )),
    )
}

/// Light Settings uses the reference menu's leading edge, 4px offset and
/// at least trigger-width option surface. Keep Rune's underlying selection,
/// scroll, focus restoration, and dismiss scrim rather than reimplement them.
fn theme_select_trigger(select: Select, kit: &Kit, overlays: &mut Vec<El>, open: bool) -> El {
    let mut menu = Vec::new();
    let mut trigger = stock_select_trigger(select, kit, &mut menu);
    if open && !kit.dark {
        // The pinned kit appends its anchored list after the optional scrim.
        if let Some(surface) = menu.pop() {
            let surface =
                surface.anchored_fit(THEME_TRIGGER, rune::Side::Bottom, rune::Align::Start, 4.0);
            let width = rune::memo::layout_with(THEME_TRIGGER, |rect| rect[2]);
            menu.push(match width {
                // All authored labels fit the full-width Settings field.
                Some(width) if width > 0.0 => surface.w(width).min_w(width).max_w(width),
                _ => surface,
            });
        }
    }
    if !open {
        // The reference button handles Return in either theme. Rune's
        // closed combobox already handles Space and Up/Down.
        trigger = trigger.on_key(|state: &mut AppState, event, tx| {
            if event.key != rune::Key::Enter
                || event.mods != rune::Mods::default()
                || tx.focused() != Some(THEME_TRIGGER)
                || state.active != crate::types::Section::Settings
                || state.settings_section() != "editor"
                || state.settings_content.open_select.is_some()
            {
                return false;
            }
            if !tx.key_repeat() {
                state
                    .settings_content
                    .toggle_select(SettingsSelect::SyntaxTheme);
            }
            true
        });
    }
    overlays.extend(menu);
    trigger
}

/// The original setting uses a 1pt inside edge on a 36pt field, not
/// the generic Kit control's softer outside elevation.
fn editor_preference_trigger(select: Select, kit: &Kit, overlays: &mut Vec<El>) -> El {
    select
        .build(kit, overlays)
        .h(36.0)
        .radius(9.0)
        .border(1.0, kit.c.border_base)
        // Match the original px-2.5 plus its border; the inner Kit
        // value slot already contributes most of the leading inset.
        .pl(3.0)
        .pr(8.0)
}

fn editor_field_kit(kit: &Kit) -> Kit {
    let mut field = (*kit).clone();
    field.elevation = field.elevation.with_input(Vec::<rune::Shadow>::new());
    // The kit uses button-neutral as a fallback for an empty input list.
    field.elevation.button_neutral.clear();
    field.ty.ui_compact = TextStyle::new(14.0, 400.0).lh(20.0);
    field.c.icon_muted = kit.c.text_faint;
    field
}

pub(super) fn stock_select_trigger(select: Select, kit: &Kit, overlays: &mut Vec<El>) -> El {
    editor_preference_trigger(select, &syntax_field_kit(kit), overlays)
}

fn syntax_field_kit(kit: &Kit) -> Kit {
    let mut field = editor_field_kit(kit);
    field.glyph.chevron_down = &ICON_SYNTAX_CHEVRON_DOWN;
    field.glyph.chevron_up = &ICON_SYNTAX_CHEVRON_UP;
    field
}

fn preview_radius(dark: bool) -> f32 {
    // The original rounded-lg follows each stock appearance token.
    if dark {
        12.0
    } else {
        11.0
    }
}

fn preview(
    colors: SyntaxPalette,
    palette: datazen_ui_api::Palette,
    family: EditorFontFamily,
    dark: bool,
    kit: &Kit,
) -> El {
    let foreground = colors.foreground.unwrap_or(Color::BLACK);
    let (source, spans) = live_sample_spans(palette, foreground);
    // A horizontal viewport lays its direct children out side by side.
    // Give it one naturally sized, vertical code block, so the longest
    // line can scroll without turning the five lines into a filmstrip.
    let mut lines = col()
        .key("settings-sql-syntax-preview-content")
        .items_start()
        .px(16.0)
        .py(12.0);
    let mut start = 0usize;
    let font = TextStyle::new(12.0, 400.0)
        .lh(20.4)
        .family(crate::sql_editor::query_font_family(family));
    for (index, line) in source.split('\n').enumerate() {
        let end = start + line.len();
        let row_spans: Vec<_> = spans
            .iter()
            .filter_map(|span| {
                let lo = (span.start as usize).max(start);
                let hi = (span.end as usize).min(end);
                (lo < hi).then(|| {
                    let mut relative = Span::new(lo - start, hi - start);
                    relative.color = span.color;
                    relative.weight = span.weight;
                    relative.italic = span.italic;
                    relative
                })
            })
            .collect();
        lines = lines.child(
            text(line)
                .key(format!("settings-sql-syntax-preview-line-{index}"))
                .font(font)
                .color(foreground)
                .spans(row_spans),
        );
        start = end + 1;
    }
    let radius = preview_radius(dark);
    col()
        .key("settings-sql-syntax-preview")
        .w_full()
        .radius(radius)
        .clip_rounded(radius)
        .border(1.0, kit.c.border_base)
        // CSS puts the five-line pre inside a 1px border box. Rune
        // paints the edge but does not add it to the child's quadrant.
        .padding(1.0)
        .fill(colors.background.unwrap_or(kit.c.bg_base))
        .child(
            col()
                .key("settings-sql-syntax-preview-scroll")
                .w_full()
                .scroll_x()
                .child(lines),
        )
}

#[cfg(test)]
mod visual_tests {
    use super::*;

    #[test]
    fn picker_sample_preserves_chromium_token_roles_for_all_live_palettes() {
        for preset in SQL_SYNTAX_PRESETS {
            for palette in [preset.light, preset.dark] {
                let (source, spans) = live_sample_spans(palette, Color::BLACK);
                for (word, role) in [
                    ("COUNT", "name"),
                    ("name", "propertyName"),
                    ("status", "propertyName"),
                    ("age", "propertyName"),
                    ("id", "propertyName"),
                    ("DESC", "keyword"),
                    ("ORDER BY", "keyword"),
                    ("'active'", "string"),
                ] {
                    let offset = source.find(word).unwrap();
                    let span = spans.iter().find(|s| s.start as usize == offset).unwrap();
                    let (_, hex) = palette
                        .entries
                        .iter()
                        .find(|(name, _)| *name == role)
                        .unwrap();
                    assert_eq!(span.end as usize, offset + word.len());
                    assert_eq!(span.color, rune::color::hex(hex), "{} {word}", preset.id);
                    assert!(!span.italic);
                }
                assert!(spans[0].italic && spans[1].italic);
            }
        }
    }

    #[test]
    fn only_the_syntax_theme_field_uses_the_original_select_chevrons() {
        for dark in [false, true] {
            let shared = crate::ui::kit::kit(dark);
            let font_family = editor_field_kit(shared);
            let syntax = syntax_field_kit(shared);
            assert!(std::ptr::eq(
                font_family.glyph.chevron_down,
                shared.glyph.chevron_down
            ));
            assert!(std::ptr::eq(
                font_family.glyph.chevron_up,
                shared.glyph.chevron_up
            ));
            assert!(std::ptr::eq(
                syntax.glyph.chevron_down,
                &ICON_SYNTAX_CHEVRON_DOWN
            ));
            assert!(std::ptr::eq(
                syntax.glyph.chevron_up,
                &ICON_SYNTAX_CHEVRON_UP
            ));
            assert_eq!(syntax.c.icon_muted, font_family.c.icon_muted);
            assert_eq!(syntax.radius.md, font_family.radius.md);
        }
    }

    #[test]
    fn editor_skin_preserves_original_local_select_and_five_live_preview_lines() {
        for dark in [false, true] {
            let shared = crate::ui::kit::kit(dark);
            let trigger = syntax_field_kit(shared);
            assert!(trigger.elevation.input().is_empty());
            assert!(!shared.elevation.input().is_empty());
            assert_eq!(
                trigger.elevation.floating.len(),
                shared.elevation.floating.len()
            );
            assert_eq!(trigger.c.border_focus, shared.c.border_focus);
            assert_eq!(trigger.c.icon_muted, shared.c.text_faint);

            fn view(dark: &bool, _: &mut rune::Cx<bool>) -> El {
                let preset = &SQL_SYNTAX_PRESETS[0];
                preview(
                    SyntaxPalette::preview(SqlSyntaxTheme::DEFAULT, *dark),
                    if *dark { preset.dark } else { preset.light },
                    EditorFontFamily::Bundled,
                    *dark,
                    crate::ui::kit::kit(*dark),
                )
            }
            let mut rt = rune::Runtime::new(dark, view, (496.0, 240.0), rune::Env::new(dark, 1.0));
            rt.frame(0.0);
            let outer = rt.presented("settings-sql-syntax-preview").unwrap().0;
            let inner = rt
                .presented("settings-sql-syntax-preview-scroll")
                .unwrap()
                .0;
            assert_eq!(inner[0] - outer[0], 1.0);
            assert_eq!(inner[1] - outer[1], 1.0);
            assert_eq!(outer[2] - inner[2], 2.0);
            for line in 0..5 {
                assert!(rt
                    .presented(&format!("settings-sql-syntax-preview-line-{line}"))
                    .is_some());
            }
        }
    }
}
