use datazen_ui_api::{DesktopAdapter, Setting};
use rune::{App, AppHandle, MenuItem, Tx};

use crate::{i18n::with_language, AppState};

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
    let settings = desktop
        .read_ui_settings()
        .ok()
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    let locale = settings
        .iter()
        .find_map(|setting| match setting {
            Setting::BuiltinLanguage { locale } => Some(*locale),
            _ => None,
        })
        .unwrap_or_default();
    rune::set_labels(move |label| {
        let rune::Label::Menu(name) = label else {
            return None;
        };
        let key = match name {
            "File" => "menu.file",
            "Edit" => "menu.edit",
            "View" => "menu.view",
            "Tools" => "menu.tools",
            "Window" => "menu.window",
            "Help" => "menu.help",
            _ => return None,
        };
        Some(with_language(locale, || crate::i18n::t(key).to_owned()))
    });
    let theme = selected_theme(&settings);
    let transfer = desktop.supports_native_transfer();
    let import = desktop.supports_native_connection_import();
    let export = desktop.supports_native_connection_export();
    let menus = with_language(locale, || {
        supported_menus(
            theme,
            transfer,
            transfer && desktop.supports_native_backup(),
            desktop.supports_native_restore(),
            desktop.supports_native_log_directory(),
            export,
            import,
            false,
            desktop.supports_native_app_archive(),
        )
    });
    let mut items = Vec::new();
    for menu in menus {
        // Rune orders the system menus by their stable English identifiers.
        // Localizing the identifiers would move File after Edit and Help before Window.
        let name = match menu.id.as_str() {
            "file" => "File",
            "view" => "View",
            "tools" => "Tools",
            "help" => "Help",
            _ => continue,
        };
        items.extend(native_menu_items(menu.items, Some(name)));
    }
    items
}

fn selected_theme(settings: &[Setting]) -> MenuBarTheme {
    if let Some(theme) = settings.iter().find_map(|setting| match setting {
        Setting::ThemeMode { mode } => MenuBarTheme::from_wire(mode),
        _ => None,
    }) {
        return theme;
    }
    match settings.iter().find_map(|setting| match setting {
        Setting::Theme { dark } => Some(*dark),
        _ => None,
    }) {
        Some(true) => MenuBarTheme::Dark,
        Some(false) => MenuBarTheme::Light,
        None => MenuBarTheme::System,
    }
}

fn native_menu_items(
    menu_items: Vec<super::MenuBarItem>,
    menu: Option<&str>,
) -> Vec<MenuItem<AppState>> {
    let mut items = Vec::new();
    let mut pending_separator = false;
    for item in menu_items {
        if item.separator {
            pending_separator |= !items.is_empty();
            continue;
        }
        let shortcut = match item.id.as_str() {
            "open-settings" => Some("super+comma"),
            "new-connection" => Some("super+n"),
            _ => None,
        };
        let mut native_item = if item.id == "import-connections" {
            let children = native_menu_items(item.children, None);
            (!children.is_empty()).then(|| MenuItem::submenu(item.label, children).id(item.id))
        } else {
            native_action(&item.id).map(|action| MenuItem::new(item.label, action).id(item.id))
        };
        let Some(mut native_item_value) = native_item.take() else {
            continue;
        };
        if let Some(shortcut) = shortcut.and_then(|value| value.parse().ok()) {
            // A focused editor keeps its configured query shortcut before
            // AppKit falls back to the File menu action.
            native_item_value = native_item_value.key_equivalent(shortcut).keys_first();
        }
        if pending_separator && !items.is_empty() {
            let separator = MenuItem::separator();
            items.push(match menu {
                Some(menu) => separator.menu(menu),
                None => separator,
            });
        }
        pending_separator = false;
        if let Some(checked) = item.checked {
            native_item_value = native_item_value.checked(checked);
        }
        if let Some(menu) = menu {
            native_item_value = native_item_value.menu(menu);
        }
        items.push(native_item_value);
    }
    items
}

fn connection_import_action(id: &str) -> Option<fn(&mut AppState, &mut Tx)> {
    Some(match id {
        "import-connections-file" => |state, tx| dispatch(state, "import-connections-file", tx),
        "import-connections-dbx" => |state, tx| dispatch(state, "import-connections-dbx", tx),
        "import-connections-navicat" => {
            |state, tx| dispatch(state, "import-connections-navicat", tx)
        }
        "import-connections-datagrip" => {
            |state, tx| dispatch(state, "import-connections-datagrip", tx)
        }
        "import-connections-dbeaver" => {
            |state, tx| dispatch(state, "import-connections-dbeaver", tx)
        }
        "import-connections-tableplus" => {
            |state, tx| dispatch(state, "import-connections-tableplus", tx)
        }
        _ => return None,
    })
}

fn native_action(id: &str) -> Option<fn(&mut AppState, &mut Tx)> {
    if let Some(action) = connection_import_action(id) {
        return Some(action);
    }
    Some(match id {
        "new-connection" => |state, tx| dispatch(state, "new-connection", tx),
        "export-config" => |state, tx| dispatch(state, "export-config", tx),
        "import-config" => |state, tx| dispatch(state, "import-config", tx),
        "export-connections" => |state, tx| dispatch(state, "export-connections", tx),
        "open-settings" => |state, tx| dispatch(state, "open-settings", tx),
        "theme-light" => |state, tx| dispatch(state, "theme-light", tx),
        "theme-dark" => |state, tx| dispatch(state, "theme-dark", tx),
        "theme-system" => |state, tx| dispatch(state, "theme-system", tx),
        "schema-diff" => |state, tx| dispatch(state, "schema-diff", tx),
        "data-sync" => |state, tx| dispatch(state, "data-sync", tx),
        "data-transfer" => |state, tx| dispatch(state, "data-transfer", tx),
        "workflow" => |state, tx| dispatch(state, "workflow", tx),
        "dashboard" => |state, tx| dispatch(state, "dashboard", tx),
        "fullscreen" => |state, tx| dispatch(state, "fullscreen", tx),
        "help-docs" => |state, tx| dispatch(state, "help-docs", tx),
        "help-report" => |state, tx| dispatch(state, "help-report", tx),
        "restore" => |state, tx| dispatch(state, "restore", tx),
        "view-logs" => |state, tx| dispatch(state, "view-logs", tx),
        "backup" => |state, tx| dispatch(state, "backup", tx),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{native_action, selected_theme};
    use crate::components::menu_bar::MenuBarTheme;
    use datazen_ui_api::Setting;

    #[test]
    fn native_menus_bind_the_shared_file_view_and_help_actions() {
        for id in [
            "new-connection",
            "open-settings",
            "theme-light",
            "theme-dark",
            "theme-system",
            "export-connections",
            "import-connections-file",
            "import-connections-dbx",
            "import-connections-navicat",
            "import-connections-datagrip",
            "import-connections-dbeaver",
            "import-connections-tableplus",
            "fullscreen",
            "help-docs",
            "help-report",
            "view-logs",
        ] {
            assert!(
                native_action(id).is_some(),
                "missing native action for {id}"
            );
        }
    }

    #[test]
    fn native_theme_checks_follow_the_persisted_mode() {
        assert_eq!(selected_theme(&[]), MenuBarTheme::System);
        assert_eq!(
            selected_theme(&[Setting::ThemeMode {
                mode: "dark".to_owned()
            }]),
            MenuBarTheme::Dark
        );
        assert_eq!(
            selected_theme(&[Setting::Theme { dark: false }]),
            MenuBarTheme::Light
        );
        assert_eq!(
            selected_theme(&[
                Setting::Theme { dark: true },
                Setting::ThemeMode {
                    mode: "system".to_owned()
                },
            ]),
            MenuBarTheme::System
        );
    }
}
