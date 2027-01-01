#[cfg(test)]
use crate::types::Section;
use crate::AppState;
use rune::El;

use super::appearance_section::{
    AppearanceSection, AppearanceWappVm, PackChoice, ThemeMode, ThemePreference,
};

const NATIVE_SCHEME_LISTBOX: usize = 0;

fn active(state: &AppState) -> bool {
    state.in_settings_section("appearance")
}

fn set_listbox(state: &mut AppState, open: Option<usize>) {
    if active(state) && open.is_none_or(|slot| slot <= 1) {
        state.appearance_select = open;
    }
}

fn choose_mode(state: &mut AppState, mode: ThemeMode) {
    if active(state) && state.appearance_select == Some(NATIVE_SCHEME_LISTBOX) {
        state.appearance_select = None;
        state.save_theme_mode(mode);
    }
}

fn choose_pack(state: &mut AppState, choice: PackChoice) {
    if active(state) && state.appearance_select == Some(1) {
        state.appearance_select = None;
        state.save_theme_pack(choice);
    }
}

pub(crate) fn view(state: &AppState, dark: bool) -> El {
    let preference = ThemePreference {
        mode: state.theme_mode(),
        pack_id: state.theme_pack_id(),
    };
    let wapps = state
        .wapps
        .iter()
        .map(|wapp| AppearanceWappVm {
            id: wapp.id.clone(),
            enabled: wapp.enabled,
            themes: wapp.themes.clone(),
        })
        .collect::<Vec<_>>();
    let mut overlays = Vec::new();
    let section = AppearanceSection::new(&preference, &wapps)
        .supported_modes(&ThemeMode::MODES)
        .show_theme_packs(state.desktop.supports_native_theme_packs())
        .error(state.appearance_error.as_deref())
        .on_mode_change(choose_mode)
        .on_pack_change(choose_pack)
        .listbox(|state| state.appearance_select, set_listbox)
        .build(state, dark, &mut overlays);

    crate::ui::layout::full_column("settings-section-appearance")
        .child(section)
        .children(overlays)
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        AdapterJob, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, NativeThemePack,
        Setting, TablePage,
    };
    use rune::{Env, Runtime};
    use std::{cell::Cell, cell::RefCell, rc::Rc};

    struct Fixture {
        mode: Rc<RefCell<String>>,
        pack_id: Rc<RefCell<Option<String>>>,
        fail_read_settings: Rc<Cell<bool>>,
        missing_ui_settings: Rc<Cell<bool>>,
        malformed_theme_pack: Rc<Cell<bool>>,
        fail_write: bool,
        supports_theme_packs: bool,
    }

    datazen_ui_api::default_desktop_ports!(Fixture, except ExtensionPort, PreferencesPort);

    impl datazen_ui_api::ports::ConnectionPort for Fixture {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::ExtensionPort for Fixture {
        fn supports_native_theme_packs(&self) -> bool {
            self.supports_theme_packs
        }

        fn read_native_theme_pack(&self, pack_id: &str) -> Result<NativeThemePack, String> {
            if !self.supports_theme_packs || pack_id != "wapp:acme.theme-test:night" {
                return Err("isolated theme pack unavailable".to_owned());
            }
            Ok(NativeThemePack {
                pack_id: pack_id.to_owned(),
                modes: vec!["dark".to_owned(), "light".to_owned()],
                tokens_css: if self.malformed_theme_pack.get() {
                    ":root { --c-surface: url(https://example.invalid/theme.png); }".to_owned()
                } else {
                    ":root { --c-surface: #f8fafc; } .dark { --c-surface: #12101f; }".to_owned()
                },
            })
        }
    }

    impl datazen_ui_api::ports::PreferencesPort for Fixture {
        fn read_ui_settings(&self) -> Result<Vec<Setting>, String> {
            if self.missing_ui_settings.get() {
                return Err("no ui settings yet".to_owned());
            }
            if self.fail_read_settings.get() {
                return Err("isolated theme settings read failed".to_owned());
            }
            Ok(vec![
                Setting::ThemeMode {
                    mode: self.mode.borrow().clone(),
                },
                Setting::ThemePack {
                    pack_id: self.pack_id.borrow().clone(),
                },
            ])
        }

        fn write_ui_setting(&mut self, setting: Setting) -> Result<(), String> {
            if self.fail_write {
                return Err("isolated theme write failed".to_owned());
            }
            match setting {
                Setting::ThemeMode { mode } => *self.mode.borrow_mut() = mode,
                Setting::ThemePack { pack_id } => {
                    *self.pack_id.borrow_mut() = pack_id;
                    self.missing_ui_settings.set(false);
                }
                _ => return Err("unexpected isolated setting".to_owned()),
            }
            Ok(())
        }
    }

    impl datazen_ui_api::ports::TablePort for Fixture {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            Err("not used".to_owned())
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err("not used".to_owned())
        }
    }

    impl DesktopAdapter for Fixture {
        fn begin_job(&mut self, _: AdapterJob) -> bool {
            false
        }
    }

    fn runtime(mode: Rc<RefCell<String>>, fail_write: bool) -> Runtime<AppState> {
        let mut state = AppState::default();
        state.desktop = Box::new(Fixture {
            mode,
            pack_id: Rc::new(RefCell::new(None)),
            fail_read_settings: Rc::new(Cell::new(false)),
            missing_ui_settings: Rc::new(Cell::new(false)),
            malformed_theme_pack: Rc::new(Cell::new(false)),
            fail_write,
            supports_theme_packs: false,
        });
        state.active = Section::Settings;
        state.set_settings_section("appearance");
        Runtime::new(
            state,
            crate::app::view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        )
    }

    fn click(rt: &mut Runtime<AppState>, key: &str) {
        rt.settle_all();
        rt.frame(0.0);
        let (x, y) = rt
            .find(key)
            .unwrap_or_else(|| panic!("missing Appearance control {key}"));
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        for _ in 0..4 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn choose(rt: &mut Runtime<AppState>, option: &str) {
        click(rt, "appearance-color-scheme-select-trigger");
        assert!(rt.find(option).is_some(), "missing scheme option {option}");
        click(rt, option);
    }

    fn choose_theme_pack(rt: &mut Runtime<AppState>, option: &str) {
        click(rt, "appearance-theme-select-trigger");
        assert!(
            rt.find(option).is_some(),
            "missing theme pack option {option}"
        );
        click(rt, option);
    }

    #[test]
    fn fresh_profile_uses_builtin_theme_until_first_wapp_pack_is_selected() {
        crate::ui::theme::set_native_theme_palettes(None);
        let expected = crate::ui::theme::native_theme_palettes_from_css(
            ":root { --c-surface: #f8fafc; } .dark { --c-surface: #12101f; }",
            &["light".into(), "dark".into()],
        )
        .expect("isolated Wapp palette is supported");
        let mode = Rc::new(RefCell::new("system".to_owned()));
        let pack_id = Rc::new(RefCell::new(None));
        let missing_ui_settings = Rc::new(Cell::new(true));
        let mut state = AppState::default();
        state.desktop = Box::new(Fixture {
            mode,
            pack_id: pack_id.clone(),
            fail_read_settings: Rc::new(Cell::new(false)),
            missing_ui_settings: missing_ui_settings.clone(),
            malformed_theme_pack: Rc::new(Cell::new(false)),
            fail_write: false,
            supports_theme_packs: true,
        });
        state.active = Section::Settings;
        state.set_settings_section("appearance");
        state.wapps_loaded(vec![datazen_ui_api::types::wapp::WappSummary {
            id: "acme.theme-test".into(),
            name: "Theme Test".into(),
            version: "1.0.0".into(),
            api_version: 2,
            author: None,
            description: None,
            icon: None,
            enabled: true,
            permissions: Vec::new(),
            pages: Vec::new(),
            themes: vec![crate::views::WappThemeSummaryVm {
                id: "night".into(),
                name: "Night".into(),
                modes: vec!["light".into(), "dark".into()],
            }],
            ai_tools: None,
        }]);
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );

        rt.state.sync_native_theme_pack();
        assert_eq!(rt.state.appearance_error, None);
        assert_eq!(rt.state.theme_pack_id(), None);
        rt.frame(0.0);
        assert!(rt.find("appearance-error").is_none());
        assert!(rt.find("appearance-theme-select-trigger").is_some());

        choose_theme_pack(&mut rt, "option1");
        assert_eq!(
            pack_id.borrow().as_deref(),
            Some("wapp:acme.theme-test:night")
        );
        assert!(!missing_ui_settings.get());
        assert_eq!(
            crate::ui::theme::colors(false).surface.r,
            expected.light.surface.r
        );
        assert_eq!(rt.state.appearance_error, None);
        crate::ui::theme::set_native_theme_palettes(None);
    }

    #[test]
    fn production_appearance_route_persists_light_and_reports_write_failure() {
        let mode = Rc::new(RefCell::new("system".to_owned()));
        let mut rt = runtime(mode.clone(), false);
        rt.frame(0.0);
        for key in [
            "settings-page",
            "settings-section-appearance",
            "appearance-section",
            "appearance-color-scheme-select-trigger",
            "appearance-builtin-theme-status",
        ] {
            assert!(
                rt.find(key).is_some(),
                "missing Appearance route element {key}"
            );
        }
        assert_eq!(rt.state.dark_theme(), false);

        choose(&mut rt, "option0");
        assert_eq!(mode.borrow().as_str(), "light");
        assert_eq!(rt.state.theme_mode(), ThemeMode::Light);
        assert!(!rt.state.dark_theme());

        let failed_mode = Rc::new(RefCell::new("system".to_owned()));
        let mut failed = runtime(failed_mode.clone(), true);
        failed.frame(0.0);
        choose(&mut failed, "option0");
        assert_eq!(failed_mode.borrow().as_str(), "system");
        assert_eq!(
            failed.state.appearance_error.as_deref(),
            Some("isolated theme write failed")
        );
        failed.frame(1.0 / 60.0);
        assert!(failed.find("appearance-error").is_some());
    }

    #[test]
    fn production_appearance_route_applies_persists_and_clears_a_wapp_theme_pack() {
        crate::ui::theme::set_native_theme_palettes(None);
        let builtin_light = crate::ui::theme::colors(false).surface.r;
        let expected = crate::ui::theme::native_theme_palettes_from_css(
            ":root { --c-surface: #f8fafc; } .dark { --c-surface: #12101f; }",
            &["light".into(), "dark".into()],
        )
        .expect("isolated Wapp palette is supported");
        let mode = Rc::new(RefCell::new("light".to_owned()));
        let pack_id = Rc::new(RefCell::new(None));
        let fail_read_settings = Rc::new(Cell::new(false));
        let missing_ui_settings = Rc::new(Cell::new(false));
        let malformed_theme_pack = Rc::new(Cell::new(false));
        let mut state = AppState::default();
        state.desktop = Box::new(Fixture {
            mode,
            pack_id: pack_id.clone(),
            fail_read_settings: fail_read_settings.clone(),
            missing_ui_settings,
            malformed_theme_pack: malformed_theme_pack.clone(),
            fail_write: false,
            supports_theme_packs: true,
        });
        state.active = Section::Settings;
        state.set_settings_section("appearance");
        state.wapps_loaded(vec![datazen_ui_api::types::wapp::WappSummary {
            id: "acme.theme-test".into(),
            name: "Theme Test".into(),
            version: "1.0.0".into(),
            api_version: 2,
            author: None,
            description: None,
            icon: None,
            enabled: true,
            permissions: Vec::new(),
            pages: Vec::new(),
            themes: vec![crate::views::WappThemeSummaryVm {
                id: "night".into(),
                name: "Night".into(),
                modes: vec!["light".into(), "dark".into()],
            }],
            ai_tools: None,
        }]);
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            (960.0, 640.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        assert!(rt.find("appearance-theme-select-trigger").is_some());

        malformed_theme_pack.set(true);
        choose_theme_pack(&mut rt, "option1");
        assert_eq!(pack_id.borrow().as_deref(), None);
        assert_eq!(
            rt.state.appearance_error.as_deref(),
            Some("unsupported theme color token --c-surface")
        );
        assert_eq!(crate::ui::theme::colors(false).surface.r, builtin_light);
        rt.frame(1.0 / 60.0);
        assert!(rt.find("appearance-error").is_some());

        malformed_theme_pack.set(false);
        choose_theme_pack(&mut rt, "option1");
        assert_eq!(
            pack_id.borrow().as_deref(),
            Some("wapp:acme.theme-test:night")
        );
        assert_eq!(
            crate::ui::theme::colors(false).surface.r,
            expected.light.surface.r
        );
        assert_eq!(rt.state.appearance_error, None);

        rt.state.sync_native_theme_pack();
        assert_eq!(
            crate::ui::theme::colors(true).surface.r,
            expected.dark.surface.r
        );

        fail_read_settings.set(true);
        rt.state.sync_native_theme_pack();
        assert_eq!(
            rt.state.appearance_error.as_deref(),
            Some("isolated theme settings read failed")
        );
        assert_eq!(
            crate::ui::theme::colors(true).surface.r,
            expected.dark.surface.r
        );
        fail_read_settings.set(false);
        rt.state.sync_native_theme_pack();
        assert_eq!(rt.state.appearance_error, None);

        choose_theme_pack(&mut rt, "option0");
        assert_eq!(pack_id.borrow().as_deref(), None);
        assert_eq!(crate::ui::theme::colors(false).surface.r, builtin_light);
        crate::ui::theme::set_native_theme_palettes(None);
    }
}
