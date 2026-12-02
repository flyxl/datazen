use datazen_ui_api::{DesktopAdapter, Setting};
use rune::{App, MenuItem, Tx};

use crate::{i18n::with_language, AppState};

use super::{dispatch, supported_menus, MenuBarTheme};

pub(crate) fn install_tools(mut app: App<AppState>, desktop: &dyn DesktopAdapter) -> App<AppState> {
    let locale = desktop
        .read_ui_settings()
        .ok()
        .into_iter()
        .flatten()
        .find_map(|setting| match setting {
            Setting::BuiltinLanguage { locale } => Some(locale),
            _ => None,
        })
        .unwrap_or_default();
    let transfer = desktop.supports_native_transfer();
    let menus = with_language(locale, || {
        supported_menus(
            MenuBarTheme::System,
            transfer,
            transfer && desktop.supports_native_backup(),
            false,
            desktop.supports_native_app_archive(),
        )
    });
    for menu in menus {
        for item in menu.items {
            if menu.id == "tools" && item.separator {
                app = app.menu_item(MenuItem::separator().menu(&menu.label));
            } else if let Some(action) = native_action(&item.id) {
                app = app.menu_item(
                    MenuItem::new(item.label, action)
                        .id(item.id)
                        .menu(&menu.label),
                );
            }
        }
    }
    app
}

fn native_action(id: &str) -> Option<fn(&mut AppState, &mut Tx)> {
    Some(match id {
        "export-config" => |state, tx| dispatch(state, "export-config", tx),
        "import-config" => |state, tx| dispatch(state, "import-config", tx),
        "schema-diff" => |state, tx| dispatch(state, "schema-diff", tx),
        "data-sync" => |state, tx| dispatch(state, "data-sync", tx),
        "data-transfer" => |state, tx| dispatch(state, "data-transfer", tx),
        "workflow" => |state, tx| dispatch(state, "workflow", tx),
        "dashboard" => |state, tx| dispatch(state, "dashboard", tx),
        "backup" => |state, tx| dispatch(state, "backup", tx),
        _ => return None,
    })
}
