//! Real Native saved inventory only. Do not mount the full editor before its
//! process/config controls have a corresponding host capability.
use crate::ui::button::KeyedButton;
use crate::ui::typography::styled_text;
use datazen_ui_api::{NativeMcpClientInventoryError, NativeMcpRuntimeSupport};
use rune::tok::{self, type_};
use rune::El;

use crate::{i18n::t, AppState};

pub(super) fn view(state: &AppState, theme: tok::Theme, dark: bool) -> El {
    // Only hosts without the full editor may use the legacy stdio editor.
    let editable =
        !state.native_mcp_client.available && state.desktop.supports_native_mcp_stdio_edit();
    let note = |key: &str, message: &str| {
        styled_text(t(message).to_owned(), type_::LABEL, theme.text_secondary)
            .key(key.to_owned())
            .role("status")
            .w_full()
            .wrap()
    };
    let mut body = crate::ui::layout::stack("settings-section-mcpClient", 12.0)
        .child(super::section_title(t("settings.mcpClient.title"), theme));
    match state.native_mcp_inventory.as_ref() {
        Some(Ok(inventory)) => {
            match inventory.runtime {
                NativeMcpRuntimeSupport::Unsupported => {
                    body = body.child(note(
                        "mcp-client-readonly-status",
                        if state.native_mcp_client.available {
                            "settings.nativeMcpClientPartialInventory"
                        } else if editable {
                            "settings.nativeMcpStdioScope"
                        } else {
                            "settings.nativeMcpClientReadOnly"
                        },
                    ));
                }
            }
            body = body.child(super::section_title(t("mcpClient.savedConfigs"), theme));
            if inventory.saved.is_empty() {
                body = body.child(note(
                    "mcp-client-inventory-empty",
                    "mcpClient.noSavedConfigs",
                ));
            }
            if editable {
                body = body.child(super::mcp_stdio_editor::add_button(dark));
            }
            for saved in &inventory.saved {
                body = body.child(
                    crate::ui::typography::label(theme, saved.display_name.clone())
                        .key(format!("mcp-client-inventory-row-{}", saved.id))
                        .w_full()
                        .wrap(),
                );
                if editable {
                    body = body.child(super::mcp_stdio_editor::edit_button(dark, &saved.id));
                }
            }
        }
        error => {
            let message = match error {
                Some(Err(NativeMcpClientInventoryError::UnreadableSettings)) => {
                    "settings.nativeMcpClientInventoryUnreadable"
                }
                Some(Err(NativeMcpClientInventoryError::InvalidInventory)) => {
                    "settings.nativeMcpClientInventoryInvalid"
                }
                _ => "settings.nativeMcpClientInventoryUnsupported",
            };
            body = body.child(note("mcp-client-inventory-unavailable", message));
        }
    }
    if matches!(
        state.native_mcp_inventory.as_ref(),
        Some(Ok(_))
            | Some(Err(NativeMcpClientInventoryError::UnreadableSettings
                | NativeMcpClientInventoryError::InvalidInventory))
    ) {
        let refresh = rune_kit::Button::new(t("connWin.refresh"))
            .on_press(|state: &mut AppState| {
                if state.active == crate::types::Section::Settings
                    && state.settings_section() == "mcpClient"
                {
                    super::mcp_client_live::enter(state);
                }
            })
            .build_keyed(crate::ui::kit::kit(dark), "mcp-client-inventory-refresh");
        body = body.child(rune::row().child(refresh));
    }
    if editable {
        body = body.child(super::mcp_stdio_editor::view(state, dark));
    }
    body
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::{
        ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, NativeMcpClientInventory,
        SavedMcpClientSummary, TablePage,
    };
    use rune::{Env, Runtime};
    use std::{cell::Cell, rc::Rc};

    struct Fixture(Rc<Cell<bool>>);
    datazen_ui_api::default_desktop_ports!(Fixture, except McpPort);

    impl datazen_ui_api::ports::ConnectionPort for Fixture {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(Vec::new())
        }
    }

    impl datazen_ui_api::ports::McpPort for Fixture {
        fn read_native_mcp_client_inventory(
            &self,
        ) -> Result<NativeMcpClientInventory, NativeMcpClientInventoryError> {
            if self.0.get() {
                return Err(NativeMcpClientInventoryError::InvalidInventory);
            }
            Ok(NativeMcpClientInventory {
                saved: vec![SavedMcpClientSummary {
                    id: "fixture-only".into(),
                    display_name: "Fixture server".into(),
                }],
                runtime: NativeMcpRuntimeSupport::Unsupported,
            })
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
            Err("not used".into())
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            Err("not used".into())
        }
    }

    impl DesktopAdapter for Fixture {}

    #[test]
    fn actual_settings_route_lists_saved_names_and_retires_on_failed_reload() {
        let fail = Rc::new(Cell::new(false));
        let mut state = AppState::default();
        state.desktop = Box::new(Fixture(fail.clone()));
        state.open_settings(Some("mcpClient"));
        let mut rt = Runtime::new(
            state,
            crate::app::view,
            (1440.0, 900.0),
            Env {
                system_dark: false,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        let rows = rt.elements();
        let row = rows
            .iter()
            .find(|n| n.key.as_deref() == Some("mcp-client-inventory-row-fixture-only"))
            .unwrap();
        assert_eq!(row.text.as_deref(), Some("Fixture server"));
        assert!(!row.focusable);
        assert!(rt.find("mcp-client-readonly-status").is_some());
        for key in [
            "mcp-client-section",
            "mcp-client-inventory-unavailable",
            "mcp-client-inventory-empty",
        ] {
            assert!(rt.find(key).is_none(), "unexpected {key}");
        }

        fail.set(true);
        let click_refresh = |rt: &mut Runtime<AppState>| {
            let (x, y) = rt.find("mcp-client-inventory-refresh").unwrap();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.settle_all();
        };
        click_refresh(&mut rt);
        rt.settle_all();
        rt.frame(0.016);
        assert!(rt.find("mcp-client-inventory-unavailable").is_some());
        assert!(rt.find("mcp-client-inventory-empty").is_none());
        assert!(rt.find("mcp-client-inventory-row-fixture-only").is_none());

        fail.set(false);
        click_refresh(&mut rt);
        rt.frame(0.032);
        assert!(rt.find("mcp-client-inventory-row-fixture-only").is_some());
        assert!(rt.find("mcp-client-inventory-unavailable").is_none());
    }
}
