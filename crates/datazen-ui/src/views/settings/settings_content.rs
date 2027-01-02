
use std::rc::Rc;

use crate::ui::prelude::*;
use rune::{Key, Mods, PhysicalInput, TextEdit};

mod content_pane;
mod controls;
mod logging;
#[cfg(test)]
#[path = "settings_content/logging_audit.rs"]
mod logging_audit;
mod preferences;
mod scrollbar;
use content_pane::settings_content_pane;
pub(super) use scrollbar::with_preview_scrollbar;

use super::settings_content_state::{
    available_sections, language_options as merge_language_options, updater_enabled,
    SettingsContentState, SettingsField, SettingsSelect, BUILTIN_LOCALE_OPTIONS, LOG_LEVEL_OPTIONS,
};
use super::settings_ui::{
    section_title, toggle_row, ToggleRow as ToggleRowSpec,
};
use crate::icons::{settings_section_icon, ICON_ARROW_LEFT};
use crate::platform::capabilities::PlatformCapabilities;
use crate::settings_catalog::SETTINGS_NAV_GROUPS;
use crate::ui::path_input::PathInput;
use crate::ui::select::Select;

const NAV_ITEM_TEXT: TextStyle = TextStyle::new(13.0, 400.0).lh(19.5);
const NAV_ITEM_ACTIVE: TextStyle = TextStyle::new(13.0, 500.0).lh(19.5);
const NAV_GROUP_TEXT: TextStyle = TextStyle::new(11.0, 600.0).lh(16.5).tracking(0.55);
const TEXT_XS: TextStyle = TextStyle::new(12.0, 400.0);
const TEXT_XS_SEMIBOLD: TextStyle = crate::ui::typography::SMALL_SEMIBOLD.tracking(0.6);

pub(super) fn shortcut_card(k: &Kit, heading: El, rows: El) -> El {
    crate::ui::layout::stack("settings-keymap-customize", 12.0)
        .padding(15.0)
        .radius(if k.dark { 12.0 } else { 11.0 })
        .fill(k.c.surface_weak)
        .border(1.0, k.c.border_base)
        .child(heading)
        .child(rows)
}

pub(super) fn shortcut_card_heading(k: &Kit) -> El {
    crate::ui::layout::full_row("settings-keymap-customize-header")
        .justify_between()
        .center_y()
        .child(k.faint_text(
            t("settings.keymap.customize").to_uppercase(),
            TEXT_XS_SEMIBOLD,
        ))
}

pub(super) fn shortcut_card_rows() -> El {
    crate::ui::layout::stack("settings-keymap-customize-rows", 8.0)
}

const NAV_WIDTH: f32 = 180.0;
const BODY_MAX_WIDTH: f32 = 672.0;

pub(super) struct Behavior {
    pub confirm_on_delete: bool,
    pub auto_commit: bool,
    pub safe_mode: bool,
    pub confirm_dangerous_execution: bool,
}

pub struct SettingsContent<'a, S: 'static> {
    state: &'a SettingsContentState,
    dark: bool,
    capabilities: Option<&'a PlatformCapabilities>,
    language_options: Vec<(String, String)>,
    host_body: Option<El>,
    builtin_language: datazen_ui_api::BuiltinLanguage,
    async_language: Option<datazen_ui_api::ports::LanguagePreferenceStatus>,
    #[cfg(any(
        test,
        all(target_os = "linux", feature = "native-settings-locale-render-witness")
    ))]
    locale_witness: Option<super::view_locale::ViewLocale<'a>>,
    general_footer: Option<El>,
    language_packs_card: Option<El>,
    update_section: Option<El>,
    section: Option<El>,
    pub(super) behavior: Option<Behavior>,
    on_back: Option<Rc<dyn Fn(&mut S)>>,
    nav_space_target: Option<fn(&mut S) -> &mut Option<&'static str>>,
    native_log_level: Option<(datazen_ui_api::types::LogLevel, Option<El>)>,
    native_log_path: bool,
    native_log_path_error: Option<El>,
    native_log_directory_error: Option<El>,
    native_logging_unavailable: bool,
    native_startup_diagnostics: Option<El>,
    on_browse_log_path_tx: Option<Rc<dyn Fn(&mut S, &mut rune::Tx)>>,
    callbacks: Callbacks<S>,
}

crate::ui::callback_group! {
    Callbacks<S> for SettingsContent<'_, S> {
        on_select_section(&mut S, &'static str);
        on_update_field(&mut S, SettingsField);
        on_select_toggle(&mut S, SettingsSelect);
        on_select_close(&mut S);
        on_open_log_dir(&mut S);
        log_path_edit<'b>(&'b mut S) -> &'b mut TextEdit;
    }
}

impl<'a, S: 'static> SettingsContent<'a, S> {
    pub fn new(state: &'a SettingsContentState, dark: bool) -> Self {
        Self {
            state,
            dark,
            capabilities: None,
            language_options: merge_language_options(&BUILTIN_LOCALE_OPTIONS, &[], &[]),
            host_body: None,
            builtin_language: datazen_ui_api::BuiltinLanguage::English,
            async_language: None,
            #[cfg(any(
                test,
                all(target_os = "linux", feature = "native-settings-locale-render-witness")
            ))]
            locale_witness: None,
            general_footer: None,
            language_packs_card: None,
            update_section: None,
            section: None,
            behavior: None,
            on_back: None,
            nav_space_target: None,
            callbacks: Default::default(),
            native_log_level: None,
            native_log_path: false,
            native_log_path_error: None,
            native_log_directory_error: None,
            native_logging_unavailable: false,
            native_startup_diagnostics: None,
            on_browse_log_path_tx: None,
        }
    }

    #[cfg(any(
        test,
        all(target_os = "linux", feature = "native-settings-locale-render-witness")
    ))]
    pub(super) fn with_locale_witness(
        mut self,
        locale: super::view_locale::ViewLocale<'a>,
    ) -> Self {
        self.locale_witness = Some(locale);
        self
    }


    crate::ui::setters! {
        pub capabilities: &'a PlatformCapabilities => Some;
    }

    pub fn language_options(
        mut self,
        installed_packs: &[(String, String)],
        extension_locales: &[(String, String)],
    ) -> Self {
        self.language_options =
            merge_language_options(&BUILTIN_LOCALE_OPTIONS, installed_packs, extension_locales);
        self
    }

    crate::ui::setters! {
        pub language_packs_card: Option<El>;
        pub update_section: Option<El>;
    }


    pub fn data_cleanup_section(mut self, child: Option<El>) -> Self {
        if self.state.active_section == "behavior" {
            self.section = child;
        }
        self
    }


    crate::ui::callbacks! {
        on_back(&mut S);
    }

    crate::ui::setters! {
        pub(crate) nav_space_target: fn(&mut S) -> &mut Option<&'static str> => Some;
    }

    pub(crate) fn on_browse_log_path_tx(
        mut self,
        f: impl Fn(&mut S, &mut rune::Tx) + 'static,
    ) -> Self {
        self.on_browse_log_path_tx = Some(Rc::new(f));
        self
    }


    crate::ui::setters! {
        pub host_body: El => Some;
        pub builtin_language: datazen_ui_api::BuiltinLanguage;
        pub general_footer: El => Some;
    }

    pub(crate) fn async_language(
        mut self,
        status: Option<datazen_ui_api::ports::LanguagePreferenceStatus>,
    ) -> Self {
        self.async_language = status;
        self
    }


    pub fn build(mut self) -> El {
        let k = kit(self.dark);
        let active = self.state.active_section;
        let sections = available_sections(self.capabilities);
        let mut page = crate::ui::layout::full_row("settings-page")
            .flex_height()
            .min_w(0.0)
            .gap(0.0);
        page = page.child(self.build_nav(&k, &sections, active));
        let body = if let Some(body) = self.host_body.take() {
            settings_content_pane(k, active, body, Vec::new())
        } else {
            self.build_content(k, &sections, active)
        };
        page = page.child(body);
        page
    }

    fn build_nav(
        &self,
        k: &Kit,
        sections: &[&crate::settings_state::SettingsSectionDef],
        active: &str,
    ) -> El {
        let mut nav = col()
            .key("settings-nav")
            .w(NAV_WIDTH)
            .h_full()
            .shrink()
            .pl(8.0)
            .pr(9.0)
            .pb(12.0)
            .gap(2.0)
            .scroll(rune::ScrollSpec::default())
            .fill(k.c.surface_weak)
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base);

        if let Some(on_back) = &self.on_back {
            let f = Rc::clone(on_back);
            let mut back = crate::ui::button::small(t("common.back"), ButtonVariant::Ghost)
                .icon(&ICON_ARROW_LEFT)
                .help(t("common.back"));
            back = back.on_press(move |s: &mut S| f(s));
            nav = nav
                .child(back.build(k).key("settings-back"))
                .child(col().key("settings-back-spacer").h(4.0));
        }

        for (index, (group_id, group_label)) in SETTINGS_NAV_GROUPS.iter().enumerate() {
            let mut group = crate::ui::layout::stack(format!("settings-nav-group-{group_id}"), 2.0)
                .pt(if index == 0 { 0.0 } else { 10.0 });
            group = group.child(
                crate::ui::layout::full_row(format!("settings-nav-group-label-{group_id}"))
                    .h(18.5)
                    .px(12.0)
                    .pb(2.0)
                    .child(
                        k.faint_text(t(group_label).to_uppercase(), NAV_GROUP_TEXT),
                    ),
            );
            for section in sections.iter().filter(|section| section.group == *group_id) {
                let is_active = section.id == active;
                let fill = if is_active {
                    crate::ui::theme::settings_selected_fill(self.dark)
                } else {
                    k.c.surface_weak
                };
                let (label_style, label_color) = if is_active {
                    (NAV_ITEM_ACTIVE, k.c.text_accent)
                } else {
                    (NAV_ITEM_TEXT, k.c.text_muted)
                };
                let mut item = crate::ui::layout::full_row(format!("settings-nav-{}", section.id))
                    .min_h(35.5)
                    .px(12.0)
                    .py(8.0)
                    .gap(10.0)
                    .center_y()
                    .radius(if self.dark { 10.0 } else { 9.0 })
                    .role("button")
                    .label(t(section.label_key))
                    .fill(fill);
                let nav_ink = |el: El| {
                    let el = el.color(label_color);
                    if is_active {
                        el
                    } else {
                        el.group_color(k.c.text_base)
                    }
                };
                if let Some(icon_el) = settings_section_icon(section.id) {
                    item = item.child(nav_ink(icon(icon_el, 16.0)));
                }
                item = item.child(
                    nav_ink(text(t(section.label_key).to_owned()))
                        .font(label_style)
                        .flex_width()
                        .wrap(),
                );
                if !is_active {
                    item = item.hover_group().hover(k.c.surface_hover);
                }
                if let Some(select) = &self.callbacks.on_select_section {
                    item = self.bind_nav_button(item, section.id, select);
                }
                group = group.child(item);
            }
            nav = nav.child(group);
        }
        nav
    }

    fn bind_nav_button(
        &self,
        item: El,
        id: &'static str,
        select: &Rc<dyn Fn(&mut S, &'static str)>,
    ) -> El {
        let pointer = Rc::clone(select);
        let enter = Rc::clone(select);
        let pending = self.nav_space_target;
        let item = item
            .focusable(true)
            .on_press(move |s: &mut S| {
                if let Some(pending) = pending {
                    *pending(s) = None;
                }
                pointer(s, id);
            })
            .on_key(move |s: &mut S, key, tx| {
                match &key.key {
                    Key::Enter if key.mods == Mods::default() => {
                        if let Some(pending) = pending {
                            *pending(s) = None;
                        }
                        enter(s, id);
                        true
                    }
                    Key::Text(t) if t == " " && key.mods == Mods::default() => {
                        let Some(pending) = pending else { return false };
                        if !tx.key_repeat() {
                            *pending(s) = Some(id);
                        }
                        true
                    }
                    _ => false,
                }
            });
        let Some(pending) = pending else { return item };
        let release = Rc::clone(select);
        let key = format!("settings-nav-{id}");
        item
            .on_physical_input(move |s: &mut S, event, _| {
                if matches!(event, PhysicalInput::FocusLost) && *pending(s) == Some(id) {
                    *pending(s) = None;
                }
                false
            })
            .on_key_up(move |s: &mut S, ev, tx| {
                if !matches!(&ev.key, Key::Text(t) if t == " ") || *pending(s) != Some(id) {
                    return false;
                }
                *pending(s) = None;
                if tx.focused() == Some(key.as_str()) {
                    release(s, id);
                }
                true
            })
    }
}
