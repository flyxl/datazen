use crate::ui::prelude::*;
use crate::views::settings::settings_ui::plain_row;
use datazen_ui_api::{
    ports::EditorPreferences, EditorFontFamily, NativeEditorCompletionQuotePolicy as Policy,
    SqlSyntaxTheme, SQL_SYNTAX_PRESETS,
};
use rune::{Color, Span};

use super::{
    settings_content_state::SettingsSelect,
    settings_ui::{self, setting_row, ToggleRow},
};
use crate::components::sql_syntax_preview::{preset_for, sample_token_spans};
use crate::icons::{ICON_SYNTAX_CHEVRON_DOWN, ICON_SYNTAX_CHEVRON_UP};
use crate::sql_editor::SyntaxPalette;
use crate::state_def::AppState;
use crate::ui::select::{open_on_enter, Select};

fn font_label(family: EditorFontFamily) -> &'static str {
    match family {
        EditorFontFamily::Bundled => t("settings.nativeEditorFont.bundled"),
        EditorFontFamily::System => t("settings.nativeEditorFont.system"),
    }
}

pub(super) fn editor_select(state: &AppState, which: SettingsSelect, field: Select) -> Select {
    field
        .disabled(!state.editor_preferences_editable())
        .open(state.editor_preferences_editable() && state.settings.settings_content.open_select == Some(which))
        .on_toggle(move |state: &mut AppState| {
            if state.in_settings_section("editor") && state.editor_preferences_editable() {
                state.settings.settings_content.toggle_select(which);
            }
        })
        .on_close(move |state: &mut AppState| {
            if state.settings.settings_content.open_select == Some(which) {
                state.settings.settings_content.close_select();
            }
        })
}

fn saved_choice_label<'a>(
    state: &AppState,
    known: impl FnOnce(datazen_ui_api::ports::EditorPreferenceStatus) -> bool,
    label: &'a str,
) -> &'a str {
    match state.remote_editor_status() {
        Some(status) if status.observed.is_none() => t("settings.webEditorUnconfirmed"),
        Some(status) if !known(status) => t("settings.webEditorUnknown"),
        _ => label,
    }
}

pub(super) fn font_family_row(
    state: &AppState,
    family: EditorFontFamily,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let label = t("settings.fontFamily");
    let choices = EditorFontFamily::MODES.map(|family| (family.css_family(), font_label(family)));
    let field = Select::from_pairs("settings-editor-font-family", choices)
        .current(Some(saved_choice_label(state, |status| status.font_family_known, font_label(family))))
        .label(label);
    let select = editor_select(state, SettingsSelect::EditorFontFamily, field).on_choose(
        |state: &mut AppState, value, _tx| {
            if let Some(family) = EditorFontFamily::from_css_family(value) {
                state.save_editor_font_family(family);
            }
        },
    );
    let field = settings_ui::select_trigger(select, &settings_ui::field_kit(kit), overlays);
    plain_row(kit, "settings-editor-font-family-row", label, field)
}

pub(super) fn completion_quote_policy_row(
    state: &AppState,
    policy: Policy,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let label = t("settings.editorCompletionQuotePolicy");
    let mut field = settings_ui::quote_policy_select("settings-completion-quote-policy", policy).label(label);
    if let Some(status) = state.remote_editor_status() {
        if status.observed.is_none() || !status.quote_policy_known {
            field = field.current(Some(saved_choice_label(state, |status| status.quote_policy_known, "")));
        }
    }
    let select = editor_select(state, SettingsSelect::QuotePolicy, field).on_choose(
        |state: &mut AppState, value, _tx| {
            if let Some(policy) = Policy::from_wire(value) {
                state.save_editor_completion_quote_policy(policy);
            }
        },
    );
    let mut field = settings_ui::select_trigger(select, &settings_ui::field_kit(kit), overlays);
    field = open_on_enter(
        field,
        "settings-completion-quote-policy-trigger",
        |state: &AppState| state.in_settings_section("editor") && state.editor_preferences_editable(),
        |state: &AppState| state.settings.settings_content.open_select.is_some(),
        |state: &mut AppState| {
            state.settings.settings_content.toggle_select(SettingsSelect::QuotePolicy)
        },
    );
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
    enabled: bool,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let mut spec = ToggleRow::table_prefix(enabled);
    spec.disabled = !state.editor_preferences_editable();
    settings_ui::toggle_row(
        kit,
        overlays,
        spec,
        std::rc::Rc::new(AppState::save_editor_completion_include_table_prefix),
    )
}

pub(super) fn paste_in_row(state: &AppState, kit: &Kit, overlays: &mut Vec<El>) -> Option<El> {
    use datazen_ui_api::NativeEditorFeaturePreference as Preference;
    let labels = state.paste_in_labels()?;
    let content = match state.query.query_editor_tabs.paste_in.setting {
        Some(preference @ (Preference::Missing | Preference::Value(_))) => {
            return Some(settings_ui::toggle_row(
                kit,
                overlays,
                ToggleRow::new("settings-editor-paste-as-in", labels.setting, preference.enabled()?)
                    .hint(labels.setting_hint),
                std::rc::Rc::new(AppState::save_paste_in_setting),
            ));
        }
        Some(Preference::Conflict) => {
            let controls = [(labels.enable, true, "settings-editor-paste-enable"), (labels.disable, false, "settings-editor-paste-disable")]
                .into_iter().map(|(label, enabled, key)| {
                    crate::ui::dialog::on_activate(
                        Button::new(label).build_keyed(kit, key).focusable(true),
                        key.to_owned(),
                        move |s: &mut AppState, _| s.save_paste_in_setting(enabled),
                    )
                }).collect::<Vec<_>>();
            col().gap(5.0).child(kit.muted_text(labels.conflict, crate::ui::typography::BODY))
                .child(rune::row().gap(6.0).children(controls))
        }
        None => kit.muted_text(labels.unavailable, crate::ui::typography::BODY),
    };
    Some(setting_row(
        kit, overlays, "settings-editor-paste-as-in-row".to_owned(), labels.setting,
        Some(labels.setting_hint), content,
    ))
}

const THEME_SELECT: &str = "settings-sql-syntax-theme";
const THEME_TRIGGER: &str = "settings-sql-syntax-theme-trigger";

pub(super) fn row(
    state: &AppState,
    preferences: EditorPreferences,
    dark: bool,
    kit: &Kit,
    overlays: &mut Vec<El>,
) -> El {
    let theme = preferences.syntax_theme;
    let current = preset_for(theme.id());
    let label = t("settings.sqlSyntaxTheme");
    let open = state.settings.settings_content.open_select == Some(SettingsSelect::SyntaxTheme);
    let choices = SQL_SYNTAX_PRESETS.map(|preset| (preset.id, preset.label));
    let field = Select::from_pairs(THEME_SELECT, choices)
        .current(Some(saved_choice_label(state, |status| status.syntax_theme_known, current.label)))
        .label(label);
    let select = editor_select(state, SettingsSelect::SyntaxTheme, field).on_choose(
        |state: &mut AppState, value, _tx| {
            if let Some(theme) = SqlSyntaxTheme::from_id(value) {
                state.save_sql_syntax_theme(theme);
            }
        },
    );
    let select = theme_select_trigger(select, kit, overlays, open);
    setting_row(
        kit,
        overlays,
        "settings-live-syntax-theme".to_owned(),
        label,
        Some(t("settings.sqlSyntaxThemeHint")),
        col().w_full().gap(8.0).child(select).child(preview(
            SyntaxPalette::preview(theme, dark),
            *current.palette(dark),
            preferences.font_family,
            dark,
            kit,
        )),
    )
}

fn theme_select_trigger(select: Select, kit: &Kit, overlays: &mut Vec<El>, open: bool) -> El {
    let mut menu = Vec::new();
    let mut trigger = stock_select_trigger(select, kit, &mut menu);
    if open && !kit.dark {
        if let Some(surface) = menu.pop() {
            let surface =
                surface.anchored_fit(THEME_TRIGGER, rune::Side::Bottom, rune::Align::Start, 4.0);
            let width = rune::memo::layout_with(THEME_TRIGGER, |rect| rect[2]);
            menu.push(match width {
                Some(width) if width > 0.0 => surface.w(width).min_w(width).max_w(width),
                _ => surface,
            });
        }
    }
    if !open {
        trigger = open_on_enter(
            trigger,
            THEME_TRIGGER,
            |state: &AppState| state.in_settings_section("editor") && state.editor_preferences_editable(),
            |state: &AppState| state.settings.settings_content.open_select.is_some(),
            |state: &mut AppState| {
                state.settings.settings_content.toggle_select(SettingsSelect::SyntaxTheme)
            },
        );
    }
    overlays.extend(menu);
    trigger
}

pub(super) fn stock_select_trigger(select: Select, kit: &Kit, overlays: &mut Vec<El>) -> El {
    settings_ui::select_trigger(select, &syntax_field_kit(kit), overlays)
}

fn syntax_field_kit(kit: &Kit) -> Kit {
    let mut field = settings_ui::field_kit(kit);
    field.glyph.chevron_down = &ICON_SYNTAX_CHEVRON_DOWN;
    field.glyph.chevron_up = &ICON_SYNTAX_CHEVRON_UP;
    field
}

fn preview_radius(dark: bool) -> f32 {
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
    let (source, spans) = sample_token_spans(&palette, foreground);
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
            styled_text(line, font, foreground)
                .key(format!("settings-sql-syntax-preview-line-{index}"))
                .spans(row_spans),
        );
        start = end + 1;
    }
    let radius = preview_radius(dark);
    layout::full_column("settings-sql-syntax-preview")
        .radius(radius)
        .clip_rounded(radius)
        .border(1.0, kit.c.border_base)
        .padding(1.0)
        .fill(colors.background.unwrap_or(kit.c.bg_base))
        .child(
            layout::full_column("settings-sql-syntax-preview-scroll")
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
                let (source, spans) = sample_token_spans(&palette, Color::BLACK);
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
            let font_family = settings_ui::field_kit(shared);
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
