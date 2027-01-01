//! Shared Settings nav and the General, Behavior and Logging bodies.
//! Other sections are rendered by their live components in `settings_page`.
//! The shell owns navigation and content-pane layout, not another settings
//! implementation. Its typed host callbacks persist the controls it renders.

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

/// `text-[13px]` — the nav item label.
const NAV_ITEM_TEXT: TextStyle = TextStyle::new(13.0, 400.0).lh(19.5);
/// `text-[13px] font-medium` — the active nav item label.
const NAV_ITEM_ACTIVE: TextStyle = TextStyle::new(13.0, 500.0).lh(19.5);
/// `text-[11px] font-semibold` — the nav group label.
const NAV_GROUP_TEXT: TextStyle = TextStyle::new(11.0, 600.0).lh(16.5).tracking(0.55);
/// `text-xs` — the version line.
const TEXT_XS: TextStyle = TextStyle::new(12.0, 400.0);
/// `text-xs` semibold — the keymap card's header.
const TEXT_XS_SEMIBOLD: TextStyle = crate::ui::typography::SMALL_SEMIBOLD.tracking(0.6);

// Shared chrome for the live customization card.
pub(super) fn shortcut_card(k: &Kit, heading: El, rows: El) -> El {
    crate::ui::layout::stack("settings-keymap-customize", 12.0)
        .padding(15.0) // CSS p-3.5 inside a 1px border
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

/// The nav rail's width (`w-[180px]`).
const NAV_WIDTH: f32 = 180.0;
/// `max-w-2xl` — the section body's column.
const BODY_MAX_WIDTH: f32 = 672.0;

pub(super) struct Behavior {
    pub confirm_on_delete: bool,
    pub auto_commit: bool,
    pub safe_mode: bool,
    pub confirm_dangerous_execution: bool,
}

/// `SettingsContent({ initialSection, onBack })` — the shell over the
/// state, the capabilities, the view-model inputs and the host's
/// action slots.
pub struct SettingsContent<'a, S: 'static> {
    state: &'a SettingsContentState,
    dark: bool,
    capabilities: Option<&'a PlatformCapabilities>,
    /// The language select's options (built-ins + installed packs +
    /// extension locales, deduped — the state module's helper builds
    /// them; the host owns the pack and extension lists).
    language_options: Vec<(String, String)>,
    // Every other section supplies its live body.
    host_body: Option<El>,
    builtin_language: Option<datazen_ui_api::BuiltinLanguage>,
    #[cfg(any(
        test,
        all(target_os = "linux", feature = "native-settings-locale-render-witness")
    ))]
    locale_witness: Option<super::view_locale::ViewLocale<'a>>,
    general_footer: Option<El>,
    // the child section slots
    language_packs_card: Option<El>,
    update_section: Option<El>,
    section: Option<El>,
    pub(super) behavior: Behavior,
    // the host action slots
    on_back: Option<Rc<dyn Fn(&mut S)>>,
    nav_space_target: Option<fn(&mut S) -> &mut Option<&'static str>>,
    /// Native console logging exposes just the capability it implements.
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
        /// The nav item press (`setActiveSection(sec.id)`).
        on_select_section(&mut S, &'static str);
        /// `updateField(key, value)` — the store write half (the host
        /// also applies the optimistic mirror via
        /// [`SettingsContentState::apply_field`]).
        on_update_field(&mut S, SettingsField);
        on_select_toggle(&mut S, SettingsSelect);
        on_select_close(&mut S);
        /// `settingsCommands.openLogDir()` — the View Logs button.
        on_open_log_dir(&mut S);
        /// `pickPath` — the log path input's browse button.
        on_browse_log_path(&mut S);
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
            builtin_language: None,
            #[cfg(any(
                test,
                all(target_os = "linux", feature = "native-settings-locale-render-witness")
            ))]
            locale_witness: None,
            general_footer: None,
            language_packs_card: None,
            update_section: None,
            section: None,
            behavior: Behavior {
                confirm_on_delete: state.mirror.confirm_on_delete,
                auto_commit: state.mirror.auto_commit,
                safe_mode: state.mirror.safe_mode,
                confirm_dangerous_execution: state.mirror.confirm_dangerous_execution,
            },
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

    // ---- view-model inputs ----

    crate::ui::setters! {
        pub capabilities: &'a PlatformCapabilities => Some;
    }

    /// The language select's options: the built-ins plus the
    /// installed packs and the extension locales (deduped by value —
    /// the state module's `languageOptions` memo).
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

    // ---- the child section slots ----

    pub fn data_cleanup_section(mut self, child: Option<El>) -> Self {
        if self.state.active_section == "behavior" {
            self.section = child;
        }
        self
    }

    // ---- the host action slots ----

    crate::ui::callbacks! {
        on_back(&mut S);
    }

    crate::ui::setters! {
        /// Arms keyboard Space through the persistent page state. The mounted
        /// host supplies this lens so the press survives frame rebuilds.
        pub(crate) nav_space_target: fn(&mut S) -> &mut Option<&'static str> => Some;
    }

    pub(crate) fn on_browse_log_path_tx(
        mut self,
        f: impl Fn(&mut S, &mut rune::Tx) + 'static,
    ) -> Self {
        self.on_browse_log_path_tx = Some(Rc::new(f));
        self
    }

    // ---- the text input lenses ----

    crate::ui::setters! {
        /// Mount the section’s live body with the shared nav and content pane.
        pub host_body: El => Some;
        /// Use the live host's settings as the current language, not the standalone mirror.
        pub builtin_language: datazen_ui_api::BuiltinLanguage => Some;
        pub general_footer: El => Some;
    }

    // ---- build ----

    /// The page: the nav rail and the content pane in one row.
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

    /// The nav rail (`data-testid="settings-nav"`).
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
            // Rune paints border_sides without reserving inline space.
            .pr(9.0)
            .pb(12.0)
            .gap(2.0)
            .scroll(rune::ScrollSpec::default())
            .fill(k.c.surface_weak) // bg-surface-alt
            .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_base);

        // The back button renders only when the host supplies the
        // `onBack` prop.
        if let Some(on_back) = &self.on_back {
            let f = Rc::clone(on_back);
            let mut back = crate::ui::button::small(t("common.back"), ButtonVariant::Ghost)
                .icon(&ICON_ARROW_LEFT)
                .help(t("common.back"));
            back = back.on_press(move |s: &mut S| f(s));
            nav = nav
                .child(back.build(k).key("settings-back"))
                .child(col().key("settings-back-spacer").h(4.0)); // mb-1
        }

        for (index, (group_id, group_label)) in SETTINGS_NAV_GROUPS.iter().enumerate() {
            let mut group = crate::ui::layout::stack(format!("settings-nav-group-{group_id}"), 2.0)
                // `first:pt-0` — only the later groups pad.
                .pt(if index == 0 { 0.0 } else { 10.0 });
            group = group.child(
                crate::ui::layout::full_row(format!("settings-nav-group-label-{group_id}"))
                    .h(18.5)
                    .px(12.0)
                    .pb(2.0)
                    .child(
                        k.faint_text(t(group_label).to_uppercase(), NAV_GROUP_TEXT), // text-fg-muted
                    ),
            );
            for section in sections.iter().filter(|section| section.group == *group_id) {
                let is_active = section.id == active;
                let fill = if is_active {
                    // bg-accent/15 over the settings rail (bg-surface-alt).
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
                // In React the button owns the foreground. Its label and Lucide
                // SVG both inherit hover:text-fg, even over the row padding.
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
                // Keep Rune's normal Tab traversal and do not make the inline
                // buttons a roving list. Unlike a plain Rune button, HTML
                // activates the focused button on Enter.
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
                        // Repeats of a held Space must not re-arm it after
                        // a focus move cancelled the original press.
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
            // FocusLost also fires when another element takes focus; losing
            // and regaining focus before Space comes up must not click.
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
