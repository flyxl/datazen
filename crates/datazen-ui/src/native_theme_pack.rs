use crate::state_def::AppState;
use crate::types::Section;
use crate::ui::theme::{
    native_theme_palettes_from_css, set_native_theme_palettes, NativeThemePalettes,
};
use crate::views::settings::appearance_section::{parse_wapp_theme_pack_id, PackChoice};
use datazen_ui_api::Setting;

const NO_UI_SETTINGS_YET: &str = "no ui settings yet";

impl AppState {
    pub(crate) fn theme_pack_id(&self) -> Option<String> {
        self.read_theme_pack_id().ok().flatten()
    }

    fn read_theme_pack_id(&self) -> Result<Option<String>, String> {
        let settings = match self.desktop.read_ui_settings() {
            Ok(settings) => settings,
            // A fresh profile has no theme-pack preference yet. Treat that as
            // the built-in palette so the Appearance route can render and the
            // first Wapp theme selection can create the preference.
            Err(error) if error == NO_UI_SETTINGS_YET => return Ok(None),
            Err(error) => return Err(error),
        };
        Ok(settings.into_iter().find_map(|setting| match setting {
            Setting::ThemePack { pack_id } => pack_id,
            _ => None,
        }))
    }

    /// Re-read the active pack after startup or a Wapp registry change. A
    /// missing, disabled or malformed contribution falls back to the built-in
    /// Rune palette and keeps the stored preference visible as an orphan.
    pub(crate) fn sync_native_theme_pack(&mut self) {
        let pack_id = match self.read_theme_pack_id() {
            Ok(pack_id) => pack_id,
            Err(error) => {
                if self.active == Section::Settings && self.settings_section() == "appearance" {
                    self.appearance_error = Some(error);
                }
                return;
            }
        };
        let Some(pack_id) = pack_id else {
            set_native_theme_palettes(None);
            if self.active == Section::Settings && self.settings_section() == "appearance" {
                self.appearance_error = None;
            }
            return;
        };
        let applied = self
            .desktop
            .read_native_theme_pack(&pack_id)
            .and_then(|pack| {
                if pack.pack_id != pack_id {
                    return Err("The selected theme pack changed while it was loading.".into());
                }
                native_theme_palettes_from_css(&pack.tokens_css, &pack.modes)
            });
        match applied {
            Ok(palettes) => {
                set_native_theme_palettes(Some(palettes));
                if self.active == Section::Settings && self.settings_section() == "appearance" {
                    self.appearance_error = None;
                }
            }
            Err(error) => {
                set_native_theme_palettes(None);
                if self.active == Section::Settings && self.settings_section() == "appearance" {
                    self.appearance_error = Some(error);
                }
            }
        }
    }

    pub(crate) fn save_theme_pack(&mut self, choice: PackChoice) {
        if self.active != Section::Settings
            || self.settings_section() != "appearance"
            || !self.desktop.supports_native_theme_packs()
        {
            return;
        }
        let next = match choice {
            PackChoice::Builtin => None,
            PackChoice::Pack(pack_id) => Some(pack_id),
        };
        match self.read_theme_pack_id() {
            Ok(current) if current == next => return,
            Ok(_) => {}
            Err(error) => {
                self.appearance_error = Some(error);
                return;
            }
        }

        let palettes = match next.as_deref() {
            None => Ok(None),
            Some(pack_id) => {
                if parse_wapp_theme_pack_id(Some(pack_id)).is_none() {
                    self.appearance_error = Some("unsupported theme pack id".into());
                    return;
                }
                self.desktop
                    .read_native_theme_pack(pack_id)
                    .and_then(|pack| {
                        if pack.pack_id != pack_id {
                            return Err(
                                "The selected theme pack changed while it was loading.".into()
                            );
                        }
                        native_theme_palettes_from_css(&pack.tokens_css, &pack.modes)
                    })
                    .map(Some)
            }
        };
        let palettes: Option<NativeThemePalettes> = match palettes {
            Ok(palettes) => palettes,
            Err(error) => {
                self.appearance_error = Some(error);
                return;
            }
        };

        match self.write_ui_setting(Setting::ThemePack { pack_id: next }) {
            Ok(()) => {
                set_native_theme_palettes(palettes);
                self.appearance_error = None;
            }
            Err(error) => self.appearance_error = Some(error),
        }
    }
}
