use datazen_ui_api::{DesktopAdapter, Setting};
use rune::{App, AppHandle, MenuItem, Tx};

use crate::{
    i18n::{t, with_language},
    AppState,
};

use super::{dispatch, supported_menus, MenuBarTheme};

pub(crate) fn install_tools(app: App<AppState>, desktop: &dyn DesktopAdapter) -> App<AppState> {
    tools_items(desktop).into_iter().fold(app, App::menu_item)
}

pub(crate) fn refresh_tools(app: &AppHandle<AppState>, desktop: &dyn DesktopAdapter) {
    if app.set_menu(tools_items(desktop)).is_err() {
        eprintln!("Could not refresh the Native menu after opening the profile.");
    }
}

fn tools_items(desktop: &dyn DesktopAdapter) -> Vec<MenuItem<AppState>> {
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
    let import = desktop.supports_native_connection_import();
    let export = desktop.supports_native_connection_export();
    let mut items = with_language(locale, || connection_share_items(import, export));
    let menus = with_language(locale, || {
        supported_menus(
            MenuBarTheme::System,
            transfer,
            transfer && desktop.supports_native_backup(),
            false,
            false,
            false,
            desktop.supports_native_app_archive(),
        )
    });
    for menu in menus {
        for item in menu.items {
            if menu.id == "tools" && item.separator {
                items.push(MenuItem::separator().menu(&menu.label));
            } else if let Some(action) = native_action(&item.id) {
                items.push(
                    MenuItem::new(item.label, action)
                        .id(item.id)
                        .menu(&menu.label),
                );
            }
        }
    }
    items
}

fn connection_share_items(import: bool, export: bool) -> Vec<MenuItem<AppState>> {
    let file = t("menu.file");
    let mut items = Vec::new();
    if export {
        let id = "export-connections";
        items.push(
            MenuItem::new(t("common.exportConnections"), |state, tx| {
                dispatch(state, "export-connections", tx);
            })
            .id(id)
            .menu(file),
        );
    }
    if import {
        for (id, label) in [
            ("import-connections-file", "common.importConnections"),
            ("import-connections-dbx", "menu.importFromDbx"),
            ("import-connections-navicat", "menu.importFromNavicat"),
            ("import-connections-datagrip", "menu.importFromDataGrip"),
            ("import-connections-dbeaver", "menu.importFromDBeaver"),
            ("import-connections-tableplus", "menu.importFromTablePlus"),
        ] {
            if let Some(action) = connection_import_action(id) {
                items.push(MenuItem::new(t(label), action).id(id).menu(file));
            }
        }
    }
    items
}

fn connection_import_action(id: &str) -> Option<fn(&mut AppState, &mut Tx)> {
    Some(match id {
        "import-connections-file" => |state, tx| dispatch(state, "import-connections-file", tx),
        "import-connections-dbx" => |state, tx| dispatch(state, "import-connections-dbx", tx),
        "import-connections-navicat" => |state, tx| dispatch(state, "import-connections-navicat", tx),
        "import-connections-datagrip" => |state, tx| dispatch(state, "import-connections-datagrip", tx),
        "import-connections-dbeaver" => |state, tx| dispatch(state, "import-connections-dbeaver", tx),
        "import-connections-tableplus" => |state, tx| dispatch(state, "import-connections-tableplus", tx),
        _ => return None,
    })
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
