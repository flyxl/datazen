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
    let tools = with_language(locale, || {
        supported_menus(
            MenuBarTheme::System,
            transfer,
            transfer && desktop.supports_native_backup(),
            false,
            false,
        )
        .into_iter()
        .find(|menu| menu.id == "tools")
    });
    if let Some(tools) = tools {
        for item in tools.items {
            if item.separator {
                app = app.menu_item(MenuItem::separator().menu(&tools.label));
            } else if let Some(action) = tool_action(&item.id) {
                app = app.menu_item(
                    MenuItem::new(item.label, action)
                        .id(item.id)
                        .menu(&tools.label),
                );
            }
        }
    }
    app
}

fn tool_action(id: &str) -> Option<fn(&mut AppState, &mut Tx)> {
    Some(match id {
        "schema-diff" => |state, tx| dispatch(state, "schema-diff", tx),
        "data-sync" => |state, tx| dispatch(state, "data-sync", tx),
        "data-transfer" => |state, tx| dispatch(state, "data-transfer", tx),
        "workflow" => |state, tx| dispatch(state, "workflow", tx),
        "dashboard" => |state, tx| dispatch(state, "dashboard", tx),
        "backup" => |state, tx| dispatch(state, "backup", tx),
        _ => return None,
    })
}
