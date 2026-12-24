//! Live Windows/Linux titlebar menus and the macOS system Tools menu.

use rune::{row, text, ChromeInsets, Color, El, Key, KeyEvent, TextStyle, Tx};

use crate::components::connection::connection_share_dialog::ImportSource;
use crate::components::menu_bar::{
    build_menus, next_menu_id, route_menu_action, MenuBar, MenuBarAction, MenuBarItem, MenuBarMenu,
    MenuBarTheme,
};
use crate::native_transfer_state::NativeTool;
use crate::state_def::AppState;
use crate::types::Section;
use crate::views::appearance_section::ThemeMode;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{install_tools, refresh_tools};

const REPORT_ISSUE: &str = "https://github.com/flyxl/datazen/issues/new";

/// Match the original chrome's padding while respecting the real platform
/// buttons. In Linux, captions are in the OS frame rather than our client
/// area; do not reserve the React web-caption width or draw duplicate buttons.
pub(super) fn titlebar_padding(insets: ChromeInsets) -> (f32, f32) {
    let right = if insets.trailing > 0.0 {
        insets.trailing + 2.0
    } else if cfg!(target_os = "macos") {
        14.0
    } else {
        12.0
    };
    (insets.leading + 12.0, right)
}

/// Use the wider of the two real control footprints on *both* sides of the
/// title. The outer alignment of the controls stays unchanged. The middle
/// can shrink to zero and ellipsize without spilling over either side.
pub(super) fn titlebar_frame(
    chrome: ChromeInsets,
    height: f32,
    fill: Color,
    controls: (El, f32),
    title: El,
    theme: El,
    keep_reference_reserve: bool,
) -> El {
    let (left_pad, right_pad) = titlebar_padding(chrome);
    let title_right_pad = if keep_reference_reserve && in_window_menu() {
        right_pad.max(140.0)
    } else {
        right_pad
    };
    let (left, left_width) = controls;
    let side = (left_pad + left_width).max(title_right_pad + THEME_SLOT_WIDTH) + 4.0;
    row()
        .key("datazen-titlebar")
        .window_drag()
        .w_full()
        .h(height)
        .center_y()
        .fill(fill)
        .child(
            row()
                .w(side)
                .min_w(side)
                .center_y()
                .pl(left_pad)
                .child(left),
        )
        .child(title)
        .child(
            row()
                .w(side)
                .min_w(side)
                .center_y()
                .justify_end()
                .pr(right_pad)
                .child(theme),
        )
}

pub(super) const THEME_SLOT_WIDTH: f32 = 32.0;

/// Preserve the shell tooling keys and let the title shrink independently.
pub(super) fn titlebar_label(label: impl Into<String>, ink: Color) -> El {
    row()
        .key("datazen-titlebar-title")
        .grow(1.0)
        .min_w(0.0)
        .center()
        .child(
            text(label.into())
                .key("datazen-titlebar-label")
                .font(TextStyle::new(12.0, 500.0).lh(18.0))
                .min_w(0.0)
                .shrink()
                .truncate()
                .color(ink),
        )
}

pub(super) fn in_window_menu() -> bool {
    cfg!(any(target_os = "linux", target_os = "windows"))
}

fn theme(state: &AppState) -> MenuBarTheme {
    match state.theme_mode() {
        ThemeMode::Light => MenuBarTheme::Light,
        ThemeMode::Dark => MenuBarTheme::Dark,
        ThemeMode::System => MenuBarTheme::System,
    }
}

fn menus(state: &AppState) -> Vec<MenuBarMenu> {
    supported_menus(
        theme(state),
        state.desktop.supports_native_transfer() || state.desktop.supports_rune_web_tool_tabs(),
        state.supports_tools_backup(),
        state.desktop.supports_native_restore(),
        state.desktop.supports_native_log_directory(),
        state.desktop.supports_native_connection_export(),
        state.desktop.supports_native_connection_import(),
        state.has_query_shortcut_context(),
        state.desktop.supports_native_app_archive(),
    )
}

fn supported_menus(
    theme: MenuBarTheme,
    native_tools: bool,
    backup: bool,
    restore: bool,
    log_directory: bool,
    connection_export: bool,
    app_import: bool,
    query_shortcuts: bool,
    profile_archive: bool,
) -> Vec<MenuBarMenu> {
    let keep = |id: &str| match id {
        "new-connection" | "open-settings" | "theme-light" | "theme-dark" | "theme-system"
        | "workflow" | "dashboard" | "fullscreen" | "help-docs" | "help-report" => true,
        "schema-diff" | "data-sync" | "data-transfer" => native_tools,
        "import-connections" => true,
        "export-connections" => connection_export,
        "export-config" | "import-config" => profile_archive,
        "backup" => backup,
        "restore" => restore,
        "view-logs" => log_directory,
        _ => false,
    };
    let mut menus = build_menus(theme);
    for menu in &mut menus {
        // Keep the original group boundaries without orphaned or doubled
        // separators when the intervening unsupported actions are hidden.
        let mut items = Vec::new();
        let mut separator: Option<MenuBarItem> = None;
        for mut item in std::mem::take(&mut menu.items) {
            if item.separator && !items.is_empty() {
                separator = Some(item);
            } else if keep(&item.id) {
                if item.id == "import-connections" && !app_import {
                    item.children
                        .retain(|child| child.id == "import-connections-file");
                }
                items.extend(separator.take());
                if item.id == "new-connection" && query_shortcuts {
                    // File still offers the explicit action, but Ctrl+N now
                    // belongs to the connected SQL workspace.
                    item.shortcut = None;
                }
                items.push(item);
            }
        }
        menu.items = items;
    }
    menus
}

fn open(state: &mut AppState, id: &str) {
    state.theme_toggle_open = false;
    if state.titlebar_menu.open_menu.as_deref() != Some(id) {
        state.titlebar_menu.open_submenu = None;
    }
    state.titlebar_menu.open_menu = Some(id.to_owned());
}

pub(super) fn titlebar_menu(state: &AppState, dark: bool, layer: &mut Vec<El>) -> (El, f32) {
    let host = row().key("menu-bar-host").h(28.0).center_y().min_w(0.0);
    if !in_window_menu() && !state.desktop.supports_rune_web_tool_tabs() {
        return (host, 0.0);
    }
    let entries = menus(state);
    let width = MenuBar::<AppState>::trigger_strip_width(&entries, dark);
    let host = host.child(
        MenuBar::new(&entries, state.titlebar_menu.open_menu.as_deref())
            .modal_scope("menu-dismiss-scope")
            .controlled_submenu(
                state.titlebar_menu.open_submenu.as_deref(),
                |state: &mut AppState, id, open| {
                    if open {
                        state.titlebar_menu.open_submenu = Some(id.to_owned());
                    } else if state.titlebar_menu.open_submenu.as_deref() == Some(id) {
                        state.titlebar_menu.open_submenu = None;
                    }
                },
            )
            .on_open(open)
            .on_hover(open)
            .on_close(|state: &mut AppState| {
                state.titlebar_menu.open_menu = None;
                state.titlebar_menu.open_submenu = None;
            })
            .on_select_action(dispatch)
            .on_navigate(|state: &mut AppState, id, forward| {
                if let Some(next) = next_menu_id(&menus(state), id, forward) {
                    open(state, &next);
                }
            })
            .build(state, dark, layer),
    );
    (host, width)
}

// File pointer actions and their shortcuts must respect the same
// foreground connection draft before opening another dialog.
fn can_open_file_dialog(state: &AppState) -> bool {
    !crate::native_app_archive::active(state)
        && state.connection_rename.is_none()
        && !state.connection_dialog_open
        && !super::navigator::connection_export_live::active(state)
        && !state.native_object_search_is_current()
}

fn can_open_connection_export(state: &AppState) -> bool {
    can_open_file_dialog(state)
        && !state.install_wapp_open
        && state.wapp_remove_request.is_none()
        && state.workflow_confirm_request.is_none()
        && state.sql_close_request.is_none()
        && !super::navigation::saved_delete::blocks_keys(state)
}

fn share_menu_opener(tx: &Tx, fallback: &str) -> String {
    if in_window_menu() {
        // The clicked submenu item unmounts before the dialog appears.
        return "menu-bar-file-trigger".to_owned();
    }
    tx.focused().unwrap_or(fallback).to_owned()
}

fn dispatch(state: &mut AppState, id: &str, tx: &mut Tx) {
    match route_menu_action(id) {
        MenuBarAction::SetTheme(mode) => {
            state.save_theme_mode(match mode {
                MenuBarTheme::Light => ThemeMode::Light,
                MenuBarTheme::Dark => ThemeMode::Dark,
                MenuBarTheme::System => ThemeMode::System,
            });
        }
        MenuBarAction::OpenSchemaDiff => {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            if crate::app::native_sync_window::open_schema_or_focus(state, tx) {
                return;
            }
            open_embedded_schema_diff(state);
        }
        MenuBarAction::OpenDataSync => {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            if crate::app::native_sync_window::open_or_focus(state, tx) {
                return;
            }
            open_embedded_data_sync(state);
        }
        MenuBarAction::OpenDataTransfer => {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            if crate::app::native_sync_window::open_transfer_or_focus(state, tx) {
                return;
            }
            open_embedded_data_transfer(state);
        }
        MenuBarAction::OpenBackup { restore: false } => {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            if crate::app::native_backup_window::open_backup_or_focus(state, tx) {
                return;
            }
            state.open_native_backup_tool();
        }
        MenuBarAction::OpenBackup { restore: true } => {
            #[cfg(any(target_os = "linux", target_os = "windows", target_os = "macos"))]
            crate::app::native_backup_window::open_restore_or_focus(state, tx);
        }
        MenuBarAction::OpenLogDir => {
            if state.desktop.open_native_log_directory().is_err() {
                eprintln!("Could not open the Native log directory.");
            }
        }
        MenuBarAction::ToggleFullscreen => tx.toggle_full_screen(),
        MenuBarAction::OpenDocs => {
            let url = datazen_ui_api::build_docs_url(state.builtin_language().code(), None);
            let _ = tx.open_url(&url);
        }
        MenuBarAction::OpenReportIssue => {
            // Fixed public destination, handled by Rune's URL policy.
            let _ = tx.open_url(REPORT_ISSUE);
        }
        MenuBarAction::EmitMenuAction(id) => match id.as_str() {
            "new-connection" if can_open_file_dialog(state) => state.open_connection_dialog(),
            id if id.starts_with("import-connections-") && can_open_connection_export(state) => {
                let source = match id {
                    "import-connections-file" => ImportSource::File,
                    "import-connections-dbx" => ImportSource::Dbx,
                    "import-connections-navicat" => ImportSource::Navicat,
                    "import-connections-datagrip" => ImportSource::DataGrip,
                    "import-connections-dbeaver" => ImportSource::Dbeaver,
                    "import-connections-tableplus" => ImportSource::TablePlus,
                    _ => return,
                };
                if source == ImportSource::File || state.desktop.supports_native_connection_import()
                {
                    let opener = share_menu_opener(tx, "navigator-import");
                    super::navigator::connection_export_live::open_import(state, source, opener);
                }
            }
            "export-connections" if can_open_connection_export(state) => {
                let opener = share_menu_opener(tx, "navigator-export");
                super::navigator::connection_export_live::open_export_from(state, opener);
            }
            "export-config" if can_open_file_dialog(state) => {
                crate::native_app_archive::choose(
                    state,
                    crate::native_app_archive::Intent::Export,
                    tx,
                );
            }
            "import-config" if can_open_file_dialog(state) => {
                crate::native_app_archive::choose(
                    state,
                    crate::native_app_archive::Intent::Import,
                    tx,
                );
            }
            "open-settings" => state.open_settings(None),
            "workflow" => state.select(Section::Workflows),
            "dashboard" => state.select(Section::Dashboards),
            _ => {}
        },
        _ => {}
    }
}

pub(crate) fn open_embedded_schema_diff(state: &mut AppState) {
    native_tool(state, NativeTool::SchemaDiff);
}

pub(crate) fn open_embedded_data_sync(state: &mut AppState) {
    native_tool(state, NativeTool::SyncPreview);
}

pub(crate) fn open_embedded_data_transfer(state: &mut AppState) {
    native_tool(state, NativeTool::Transfer);
}

fn native_tool(state: &mut AppState, tool: NativeTool) {
    let operation = match tool {
        NativeTool::SyncPreview => datazen_ui_api::native_transfer::MigrationOperation::DataSync,
        NativeTool::SchemaDiff => datazen_ui_api::native_transfer::MigrationOperation::SchemaDiff,
        NativeTool::Transfer => datazen_ui_api::native_transfer::MigrationOperation::DataTransfer,
    };
    if state.desktop.supports_rune_web_tool_tabs() {
        let message = crate::i18n::t("common.runeWebPopupBlocked");
        if state.desktop.open_rune_web_tool_tab(operation) {
            if state.desktop_error.as_deref() == Some(message) {
                state.desktop_error = None;
            }
        } else {
            state.desktop_error = Some(message.to_owned());
        }
        return;
    }
    if !state.desktop.supports_native_transfer() {
        return;
    }
    state.select(Section::Tools);
    if state.active == Section::Tools {
        state.show_native_transfer_tool(tool);
    }
}

/// Same actions as the visible File items, via Rune's normalized Ctrl chords.
/// Do not reset an already open connection draft.
pub(crate) fn shortcut(state: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !in_window_menu()
        || !can_open_file_dialog(state)
        || !ev.mods.cmd
        || ev.mods.alt
        || ev.mods.shift
        || ev.mods.logo
    {
        return false;
    }
    let id = match ev.key {
        Key::Command('n') => "new-connection",
        Key::Command(',') => "open-settings",
        _ => return false,
    };
    if tx.key_repeat() {
        return true;
    }
    state.titlebar_menu.open_menu = None;
    state.theme_toggle_open = false;
    dispatch(state, id, tx);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_connection_export_tracks_only_its_own_capability() {
        for enabled in [false, true] {
            let menus = supported_menus(
                MenuBarTheme::Light,
                false,
                false,
                false,
                false,
                enabled,
                false,
                false,
                false,
            );
            let file = menus.iter().find(|menu| menu.id == "file").unwrap();
            assert_eq!(
                file.items
                    .iter()
                    .filter(|item| item.id == "export-connections")
                    .count(),
                usize::from(enabled),
            );
            assert!(file
                .items
                .iter()
                .any(|item| item.id == "import-connections"));
        }
    }

    #[test]
    fn restore_and_logs_follow_their_own_capabilities() {
        for (restore, logs) in [(false, false), (true, false), (false, true), (true, true)] {
            let menus = supported_menus(
                MenuBarTheme::Light,
                false,
                true,
                restore,
                logs,
                false,
                false,
                false,
                false,
            );
            let tools = menus.iter().find(|menu| menu.id == "tools").unwrap();
            let tail: Vec<_> = tools
                .items
                .iter()
                .filter(|item| !item.separator)
                .skip_while(|item| item.id != "backup")
                .map(|item| item.id.as_str())
                .collect();
            let mut expected = vec!["backup"];
            if restore {
                expected.push("restore");
            }
            if logs {
                expected.push("view-logs");
            }
            assert_eq!(tail, expected);
        }
    }

    #[test]
    fn tools_menu_keeps_workflow_and_dashboard_routes() {
        let menus = supported_menus(
            MenuBarTheme::Light,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
            false,
        );
        assert_eq!(
            menus
                .iter()
                .map(|menu| menu.id.as_str())
                .collect::<Vec<_>>(),
            ["file", "view", "tools", "help"]
        );
        let tools = menus.iter().find(|menu| menu.id == "tools").unwrap();
        assert!(tools.items.iter().any(|item| item.id == "workflow"));
        assert!(tools.items.iter().any(|item| item.id == "dashboard"));

        let mut state = AppState::default();
        dispatch(&mut state, "workflow", &mut Tx::default());
        assert_eq!(state.active, Section::Workflows);

        dispatch(&mut state, "dashboard", &mut Tx::default());
        assert_eq!(state.active, Section::Dashboards);
    }
}
