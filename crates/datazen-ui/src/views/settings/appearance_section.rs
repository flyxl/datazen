
use crate::views::settings::settings_ui::plain_row;
use std::rc::Rc;

use crate::ui::prelude::*;
use rune::tok;

use crate::ui::select::{open_on_enter, Select};
use crate::views::settings::settings_ui::{field_kit, plain_title, setting_row};

const FIELD_HEIGHT: f32 = 36.0;
const FIELD_RADIUS: f32 = 9.0;
const FIELD_TEXT: TextStyle = crate::ui::typography::BODY;

const MORE_TITLE_TEXT: TextStyle = crate::ui::typography::BODY_MEDIUM;
const MORE_HELP_TEXT: TextStyle = TextStyle::new(11.0, 500.0).lh(16.0);

fn appearance_select(select: Select, kit: &rune_kit::Kit, layer: &mut Vec<El>) -> El {
    select
        .build(kit, layer)
        .h(FIELD_HEIGHT)
        .radius(FIELD_RADIUS)
        .border(1.0, kit.c.border_base)
        .pl(11.0)
        .pr(8.0)
}

const SCHEME_SELECT: &str = "appearance-color-scheme-select";
const SCHEME_TRIGGER: &str = "appearance-color-scheme-select-trigger";

fn appearance_scheme_select(select: Select, kit: &rune_kit::Kit, layer: &mut Vec<El>) -> El {
    let previous_layer_len = layer.len();
    let trigger = appearance_select(select, kit, layer);
    if layer.len() > previous_layer_len {
        if let Some(surface) = layer.pop() {
            let surface = surface
                .anchored_fit(SCHEME_TRIGGER, rune::Side::Bottom, rune::Align::Start, 4.0)
                .radius(10.0)
                .border(1.0, kit.c.border_base);
            let width = rune::memo::layout_with(SCHEME_TRIGGER, |rect| rect[2]);
            layer.push(if let Some(width) = width.filter(|width| *width > 0.0) {
                surface.w(width).min_w(width).max_w(width)
            } else {
                surface
            });
        }
    }
    trigger
}

pub const BUILTIN_PACK_VALUE: &str = "__builtin__";

pub use datazen_ui_api::{encode_wapp_theme_pack_id, parse_wapp_theme_pack_id, WAPP_THEME_PACK_PREFIX};

use crate::ui::theme::mode_key;
pub use crate::ui::theme::{ThemeMode, ThemePreference};

pub use datazen_ui_api::types::wapp::WappThemeSummary as AppearanceWappTheme;

use datazen_ui_api::types::wapp::WappSummary;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeOption {
    pub pack_id: String,
    pub label: String,
}

pub fn collect_theme_options(wapps: &[WappSummary]) -> Vec<ThemeOption> {
    wapps
        .iter()
        .filter(|wapp| wapp.enabled)
        .flat_map(|wapp| {
            wapp.themes.iter().map(|theme| ThemeOption {
                pack_id: encode_wapp_theme_pack_id(&wapp.id, &theme.id),
                label: theme.name.clone(),
            })
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackChoice {
    Builtin,
    Pack(String),
}

pub fn resolve_pack_choice(value: &str, active: &ThemePreference) -> Option<PackChoice> {
    let pack_id: Option<&str> = if value == BUILTIN_PACK_VALUE {
        None
    } else {
        Some(value)
    };
    if pack_id == active.pack_id.as_deref() {
        return None;
    }
    match pack_id {
        None => Some(PackChoice::Builtin),
        Some(id) => Some(PackChoice::Pack(id.to_owned())),
    }
}

pub struct AppearanceSection<'a, S: 'static> {
    key: &'a str,
    theme: &'a ThemePreference,
    wapps: &'a [WappSummary],
    error: Option<&'a str>,
    modes: &'a [ThemeMode],
    show_theme_packs: bool,
    on_mode_change: Option<Rc<dyn Fn(&mut S, ThemeMode)>>,
    on_pack_change: Option<Rc<dyn Fn(&mut S, PackChoice)>>,
    open_select: Option<Rc<dyn Fn(&S) -> Option<usize>>>,
    set_open: Option<Rc<dyn Fn(&mut S, Option<usize>)>>,
}

impl<'a, S: 'static> AppearanceSection<'a, S> {
    pub fn new(theme: &'a ThemePreference, wapps: &'a [WappSummary]) -> Self {
        Self {
            key: "appearance-section",
            theme,
            wapps,
            error: None,
            modes: &ThemeMode::MODES,
            show_theme_packs: true,
            on_mode_change: None,
            on_pack_change: None,
            open_select: None,
            set_open: None,
        }
    }

    pub fn supported_modes(mut self, modes: &'a [ThemeMode]) -> Self {
        self.modes = modes;
        self
    }

    crate::ui::setters! {
        pub show_theme_packs: bool;
        pub error: Option<&'a str>;
    }

    crate::ui::callbacks! {
        on_mode_change(&mut S, ThemeMode);
        on_pack_change(&mut S, PackChoice);
    }

    pub fn listbox(
        mut self,
        open: impl Fn(&S) -> Option<usize> + 'static,
        set_open: impl Fn(&mut S, Option<usize>) + 'static,
    ) -> Self {
        self.open_select = Some(Rc::new(open));
        self.set_open = Some(Rc::new(set_open));
        self
    }

    pub fn build(self, s: &S, dark: bool, layer: &mut Vec<El>) -> El {
        let k = kit(dark);
        let key = self.key;

        let theme_options = collect_theme_options(self.wapps);
        let active_pack_id = self.theme.pack_id.as_deref();
        let active_plugin_theme_missing = parse_wapp_theme_pack_id(active_pack_id).is_some()
            && !theme_options
                .iter()
                .any(|option| Some(option.pack_id.as_str()) == active_pack_id);

        let heading_label = t("settings.appearance");
        let heading_help = if self.show_theme_packs {
            t("settings.appearance.subtitle")
        } else {
            t("settings.nativeAppearance.scope")
        };
        let heading = plain_title(k, format!("{key}-title"), heading_label).child(
            row()
                .key(format!("{key}-title-hint-tooltip-trigger"))
                .child(
                    row()
                        .key(format!("{key}-title-hint-mark"))
                        .size(16.0, 16.0)
                        .center()
                        .outlined(k, 8.0)
                        .label(heading_label)
                        .description(heading_help)
                        .help(heading_help)
                        .help_above()
                        .child(k.faint_text("?", tok::type_::LABEL)),
                ),
        );
        let mut section = crate::ui::layout::stack(key.to_owned(), 16.0).child(heading);

        let mode_label = t(mode_key(self.theme.mode));
        let mut scheme_select = Select::from_pairs(
            SCHEME_SELECT,
            self.modes
                .iter()
                .map(|mode| (mode.as_str(), t(mode_key(*mode)))),
        )
        .current(Some(mode_label))
        .label(t("settings.colorScheme"));
        if let (Some(set_open), Some(open_slot), Some(on_mode)) = (
            self.set_open.clone(),
            self.open_select.clone(),
            self.on_mode_change.clone(),
        ) {
            let modes = self.modes.to_vec();
            scheme_select = scheme_select.exclusive(
                s,
                0,
                move |state: &S| open_slot(state),
                move |state: &mut S, open: Option<usize>| set_open(state, open),
                move |state: &mut S, value: &str| {
                    if let Some(mode) = modes.iter().find(|mode| mode.as_str() == value) {
                        on_mode(state, *mode);
                    }
                },
            );
        }
        let mut scheme_kit = field_kit(k);
        scheme_kit.c.layer_01 = k.c.layer_02;
        let mut scheme_control = appearance_scheme_select(scheme_select, &scheme_kit, layer);
        if let Some(set_open) = self.set_open.clone() {
            let open_slot = self.open_select.clone();
            scheme_control = open_on_enter(
                scheme_control,
                SCHEME_TRIGGER,
                |_| true,
                move |state: &S| open_slot.as_ref().is_some_and(|open| open(state).is_some()),
                move |state: &mut S| set_open(state, Some(0)),
            );
        }
        section = section.child(plain_row(
            &k,
            format!("{key}-scheme-row"),
            t("settings.colorScheme"),
            scheme_control,
        ));

        if self.show_theme_packs {
            let pack_hint = theme_options
                .is_empty()
                .then(|| t("settings.appearance.emptyHint"));
            let mut pack_select = Select::with_default_choice(
                "appearance-theme-select",
                (BUILTIN_PACK_VALUE, t("settings.theme.packDefault")),
                theme_options
                    .iter()
                    .map(|option| (&option.pack_id, &option.label)),
                active_pack_id,
            )
            .label(t("settings.theme.pack"));
            if let (Some(set_open), Some(open_slot), Some(on_pack)) = (
                self.set_open.clone(),
                self.open_select.clone(),
                self.on_pack_change.clone(),
            ) {
                let active = self.theme.clone();
                pack_select = pack_select.exclusive(
                    s,
                    1,
                    move |state: &S| open_slot(state),
                    move |state: &mut S, open: Option<usize>| set_open(state, open),
                    move |state: &mut S, value: &str| {
                        if let Some(choice) = resolve_pack_choice(value, &active) {
                            on_pack(state, choice);
                        }
                    },
                );
            }
            let pack_control = appearance_select(pack_select, &field_kit(k), layer);
            section = section.child(setting_row(
                &k,
                layer,
                format!("{key}-pack-row"),
                t("settings.theme.pack"),
                pack_hint,
                pack_control,
            ));

            if active_plugin_theme_missing {
                section = section.child(
                    k.warning_text(
                        t("settings.appearance.missingHint").to_owned(),
                        tok::type_::LABEL,
                    )
                    .key("appearance-orphan-hint"),
                );
            }
        } else if active_pack_id.is_none() {
            let value = crate::ui::layout::full_row("appearance-builtin-theme-status")
                .h(FIELD_HEIGHT)
                .px(11.0)
                .center_y()
                .framed(k, FIELD_RADIUS, k.c.bg_base)
                .child(k.base_text(t("settings.theme.packDefault"), FIELD_TEXT));
            section = section.child(plain_row(
                &k,
                format!("{key}-pack-row"),
                t("settings.theme.pack"),
                value,
            ));
        }

        if let Some(error) = self.error {
            section = section.child(
                col()
                    .key("settings-error")
                    .role("alert")
                    .w_full()
                    .mt(-4.0)
                    .child(
                        k.error_text(
                            t("settings.appearance.applyError").replace("{error}", error),
                            crate::ui::typography::SMALL,
                        )
                        .key("appearance-error")
                        .w_full()
                        .wrap()
                        .selectable(true),
                    ),
            );
        }

        let more_label = t("settings.appearance.more");
        let more_hint = t("settings.appearance.morePlaceholder");
        let more = row()
            .key(format!("{key}-more-content"))
            .label(more_label)
            .description(more_hint)
            .gap(4.0)
            .center_y()
            .child(
                k.muted_text(more_label, MORE_TITLE_TEXT)
                    .key(format!("{key}-more-label"))
                    .a11y_hidden(),
            )
            .child(
                row()
                    .key(format!("{key}-more-mark"))
                    .size(16.0, 16.0)
                    .center()
                    .outlined(k, 8.0)
                    .help(more_hint)
                    .help_above()
                    .child(k.faint_text("?", MORE_HELP_TEXT))
                    .a11y_hidden(),
            );
        section.child(
            col().pt(16.0).child(
                crate::ui::layout::full_column(format!("{key}-more"))
                    .pt(17.0)
                    .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_base)
                    .child(more),
            ),
        )
    }
}

#[cfg(test)]
mod appearance_field_tests {
    use super::*;

    #[test]
    fn appearance_field_disables_the_neutral_button_shadow_fallback_only_locally() {
        for dark in [false, true] {
            let shared = kit(dark);
            let field = field_kit(shared);

            assert!(field.elevation.input().is_empty());
            assert!(!shared.elevation.input().is_empty());
            assert!(!shared.elevation.button_neutral.is_empty());
            assert_eq!(
                field.elevation.floating.len(),
                shared.elevation.floating.len()
            );
            assert_eq!(field.c.border_focus, shared.c.border_focus);
            assert_eq!(field.c.border_base, shared.c.border_base);
        }
    }
}
