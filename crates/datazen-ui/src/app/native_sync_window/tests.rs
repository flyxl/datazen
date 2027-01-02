use super::*;
use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage};
use rune::{Env, Runtime};

struct EmbeddedOnly;
datazen_ui_api::default_desktop_ports!(EmbeddedOnly, except TransferPort);

impl datazen_ui_api::ports::ConnectionPort for EmbeddedOnly {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        Ok(Vec::new())
    }
}

impl datazen_ui_api::ports::TablePort for EmbeddedOnly {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        Err("unused".into())
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("Data Sync surface must not write")
    }
}

impl datazen_ui_api::ports::TransferPort for EmbeddedOnly {
    fn native_migration_engines(&self) -> datazen_ui_api::native_transfer::MigrationEngines {
        crate::native_transfer_state::engines::test_engines()
    }

    fn supports_native_transfer(&self) -> bool {
        true
    }

    fn supports_native_migration_history(&self) -> bool {
        true
    }
}

impl DesktopAdapter for EmbeddedOnly {}

#[test]
fn detached_migration_windows_keep_default_and_minimum_sizes() {
    for (tool, expected_default, expected_minimum) in [
        (Tool::Transfer, (1000.0, 720.0), (880.0, 600.0)),
        (Tool::Sync, (1000.0, 700.0), (600.0, 480.0)),
        (Tool::Schema, (900.0, 640.0), (880.0, 600.0)),
    ] {
        let (_, _, default_size, minimum) = tool.config();
        assert_eq!(default_size, expected_default);
        assert_eq!(minimum, expected_minimum);
        assert!(default_size.0 >= minimum.0 && default_size.1 >= minimum.1);
    }
}

#[test]
fn detached_sync_mounts_the_current_preview_and_keeps_embedded_fallback() {
    let mut state = AppState::default();
    state.desktop = Box::new(EmbeddedOnly);
    assert!(!open_or_focus(&mut state, &mut Tx::default()));
    assert!(state.shell.native_sync_window.is_none());
    crate::views::shell_menu::open_embedded_data_sync(&mut state);
    assert_eq!(state.active, Section::Tools);
    assert!(matches!(
        state.tools.native_transfer.tool,
        NativeTool::SyncPreview
    ));

    let (_, _, wide, minimum) = Tool::Sync.config();
    for size in [wide, minimum] {
        let mut child = AppState::default();
        child.desktop = Box::new(EmbeddedOnly);
        child.active = Section::Tools;
        child.set_native_tool(NativeTool::SyncPreview);
        let mut rt = Runtime::new(child, view, size, Env::new(false, 1.0));
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        let nodes = rt.elements();
        let has = |key| {
            nodes
                .iter()
                .any(|n| !n.exiting && n.key.as_deref() == Some(key))
        };
        assert!(
            has("native-data-sync-window") && has("data-sync-source-connection-field-trigger")
        );
        assert!(has("data-sync-next") && !has("native-tool-transfer"));
        assert!(!has("datazen-rail") && !has("native-schema-compare"));
    }
}

#[test]
fn detached_schema_uses_its_own_slot_and_mounts_the_current_comparison() {
    let mut state = AppState::default();
    state.desktop = Box::new(EmbeddedOnly);
    assert!(!open_schema_or_focus(&mut state, &mut Tx::default()));
    assert!(state.shell.native_sync_window.is_none() && state.shell.native_schema_window.is_none());
    crate::views::shell_menu::open_embedded_schema_diff(&mut state);
    assert!(matches!(state.tools.native_transfer.tool, NativeTool::SchemaDiff));
    let (key, _, wide, minimum) = Tool::Schema.config();
    assert_eq!(key, "schema-diff-singleton");
    assert_ne!(key, Tool::Sync.config().0);
    assert_eq!(wide, (900.0, 640.0));
    for size in [wide, minimum] {
        let mut child = AppState::default();
        child.desktop = Box::new(EmbeddedOnly);
        child.active = Section::Tools;
        child.set_native_tool(NativeTool::SchemaDiff);
        let mut rt = Runtime::new(child, view, size, Env::new(false, 1.0));
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        let nodes = rt.elements();
        let has = |key| {
            nodes
                .iter()
                .any(|n| !n.exiting && n.key.as_deref() == Some(key))
        };
        assert!(
            has("native-schema-diff-window")
                && has("schema-diff-source-connection-field-trigger")
        );
        assert!(has("schema-diff-next") && !has("native-sync-compare"));
        assert!(!has("native-tool-transfer") && !has("datazen-rail"));
    }
}

#[test]
fn detached_transfer_mounts_the_production_transfer_surface_and_history_when_resized() {
    let mut state = AppState::default();
    state.desktop = Box::new(EmbeddedOnly);
    assert!(!open_transfer_or_focus(&mut state, &mut Tx::default()));
    assert!(state.shell.native_transfer_window.is_none());
    crate::views::shell_menu::open_embedded_data_transfer(&mut state);
    assert!(matches!(state.tools.native_transfer.tool, NativeTool::Transfer));
    let (key, _, wide, minimum) = Tool::Transfer.config();
    assert_eq!(key, "data-transfer-singleton");
    assert_ne!(key, Tool::Sync.config().0);
    assert_ne!(key, Tool::Schema.config().0);
    assert_eq!(wide, (1000.0, 720.0));
    for (size, dark, stacked) in [
        (wide, false, false),
        (minimum, true, false),
        ((640.0, 480.0), true, true),
    ] {
        let mut child = AppState::default();
        child.desktop = Box::new(EmbeddedOnly);
        child.active = Section::Tools;
        child.set_native_tool(NativeTool::Transfer);
        let mut rt = Runtime::new(child, view, size, Env::new(dark, 1.0));
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
        let nodes = rt.elements();
        let has = |key| {
            nodes
                .iter()
                .any(|n| !n.exiting && n.key.as_deref() == Some(key))
        };
        assert!(
            has("native-data-transfer-window")
                && has("data-transfer-source-connection-field-trigger")
        );
        assert!(has("migration-history-open") && has("data-transfer-next"));
        assert!(!has("native-tool-transfer") && !has("datazen-rail"));

        let locate = |key| {
            nodes
                .iter()
                .find(|node| !node.exiting && node.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("missing {key}"))
        };
        let source = locate("data-transfer-source-connection-field-trigger").rect;
        let target = locate("data-transfer-target-connection-field-trigger").rect;
        if stacked {
            assert!(target[1] > source[1] + source[3]);
            assert_eq!(source[0], target[0]);
        } else {
            assert_eq!(target[1], source[1]);
            assert!(target[0] > source[0] + source[2]);
        }
        let next = locate("data-transfer-next");
        assert!(!next.focusable, "a blank wizard must not admit a request");
        assert!(next.rect[1] + next.rect[3] < size.1 - 40.0);
    }
}
