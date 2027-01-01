//! Stock migration tool singletons; the embedded view remains the fallback.
use std::{cell::Cell, rc::Rc, time::Duration};

use crate::views::native_transfer::wizard;
use crate::{
    constants::{APP_FONTS, APP_FONT_FAMILIES},
    i18n::{t, with_language},
    native_transfer_state::NativeTool,
    state_def::AppState,
    types::Section,
};
use datazen_ui_api::native_transfer::TransferSide;
use rune::{App, AppHandle, AppSpec, Cx, El, Titlebar, Tx, WindowHandle, WindowSpec};

const POLL: Duration = Duration::from_millis(40);
const MINIMUM_CLIENT_SIZE: (f32, f32) = (880.0, 600.0);

#[derive(Clone, Copy)]
enum Tool {
    Sync,
    Schema,
    Transfer,
}

impl Tool {
    fn config(self) -> (&'static str, &'static str, (f32, f32), (f32, f32)) {
        match self {
            Self::Sync => (
                "data-sync-singleton",
                "common.dataSyncTitle",
                (1000.0, 700.0),
                (600.0, 480.0),
            ),
            Self::Schema => (
                "schema-diff-singleton",
                "win.schemaDiff",
                (900.0, 640.0),
                MINIMUM_CLIENT_SIZE,
            ),
            Self::Transfer => (
                "data-transfer-singleton",
                "common.dataTransfer",
                (1000.0, 720.0),
                MINIMUM_CLIENT_SIZE,
            ),
        }
    }

    fn slot(self, parent: &mut AppState) -> &mut Option<OpenWindow> {
        match self {
            Self::Sync => &mut parent.native_sync_window,
            Self::Schema => &mut parent.native_schema_window,
            Self::Transfer => &mut parent.native_transfer_window,
        }
    }

    fn body(self) -> NativeTool {
        match self {
            Self::Sync => NativeTool::SyncPreview,
            Self::Schema => NativeTool::SchemaDiff,
            Self::Transfer => NativeTool::Transfer,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Life {
    Opening,
    Open,
    Failed,
    Closed,
}

pub(crate) struct OpenWindow {
    handle: WindowHandle,
    app: AppHandle<AppState>,
    pub(crate) life: Rc<Cell<Life>>,
    origin: Section,
    prefill: Option<SourcePrefill>,
}

pub(crate) struct Lifetime {
    pub(crate) life: Rc<Cell<Life>>,
    pub(crate) opener: Option<AppHandle<AppState>>,
}

impl Drop for Lifetime {
    fn drop(&mut self) {
        self.life.set(match self.life.get() {
            Life::Opening => Life::Failed,
            Life::Open => Life::Closed,
            other => other,
        });
    }
}

/// File/menu activation is blank by default. Existing children keep their endpoints and draft.
pub(crate) fn open_or_focus(parent: &mut AppState, tx: &mut Tx) -> bool {
    open_tool(parent, tx, Tool::Sync, None)
}

pub(crate) fn open_sync_for_connection(parent: &mut AppState, tx: &mut Tx, connection: String) {
    if !open_tool(
        parent,
        tx,
        Tool::Sync,
        Some(SourcePrefill::Saved(connection.clone())),
    ) {
        open_embedded(parent, Tool::Sync, Some(SourcePrefill::Saved(connection)));
    }
}

pub(crate) fn open_schema_or_focus(parent: &mut AppState, tx: &mut Tx) -> bool {
    open_tool(parent, tx, Tool::Schema, None)
}

pub(crate) fn open_transfer_or_focus(parent: &mut AppState, tx: &mut Tx) -> bool {
    open_tool(parent, tx, Tool::Transfer, None)
}

fn apply_prefill(state: &mut AppState, prefill: Option<SourcePrefill>) {
    match prefill {
        Some(SourcePrefill::Context(source)) => state.prefill_migration_source(source),
        Some(SourcePrefill::Saved(source))
            if crate::views::native_transfer::supports_sync_source(state, &source) =>
        {
            state.choose_migration_connection(TransferSide::Source, source);
        }
        _ => {}
    }
}

fn open_embedded(parent: &mut AppState, tool: Tool, prefill: Option<SourcePrefill>) {
    use crate::views::shell_menu;
    match tool {
        Tool::Sync => shell_menu::open_embedded_data_sync(parent),
        Tool::Schema => shell_menu::open_embedded_schema_diff(parent),
        Tool::Transfer => shell_menu::open_embedded_data_transfer(parent),
    }
    if parent.active == Section::Tools && parent.native_transfer.tool == tool.body() {
        apply_prefill(parent, prefill);
    }
}

pub(crate) fn open_for_migration_context(
    parent: &mut AppState,
    tx: &mut Tx,
    action: NativeTool,
    source: crate::native_transfer_state::MigrationSource,
) {
    let tool = match action {
        NativeTool::SyncPreview => Tool::Sync,
        NativeTool::SchemaDiff => Tool::Schema,
        NativeTool::Transfer => Tool::Transfer,
    };
    if !open_tool(
        parent,
        tx,
        tool,
        Some(SourcePrefill::Context(source.clone())),
    ) {
        open_embedded(parent, tool, Some(SourcePrefill::Context(source)));
    }
}

#[derive(Clone)]
enum SourcePrefill {
    Saved(String),
    Context(crate::native_transfer_state::MigrationSource),
}

fn open_tool(
    parent: &mut AppState,
    tx: &mut Tx,
    tool: Tool,
    prefill: Option<SourcePrefill>,
) -> bool {
    if !super::can_open_detached_window() || !parent.desktop.supports_native_transfer() {
        return false;
    }
    if let Some(window) = tool.slot(parent).as_ref() {
        match window.life.get() {
            Life::Opening => return true,
            Life::Open => {
                window.handle.open();
                return true;
            }
            Life::Failed | Life::Closed => {}
        }
    }
    let port = match tool {
        Tool::Sync => parent.desktop.open_native_sync_window_port(),
        Tool::Schema => parent.desktop.open_native_schema_window_port(),
        Tool::Transfer => parent.desktop.open_native_transfer_window_port(),
    };
    let Some(port) = port else {
        return false;
    };
    let (key, title_key, size, minimum) = tool.config();
    let title = with_language(parent.builtin_language(), || t(title_key));
    let life = Rc::new(Cell::new(Life::Opening));
    let guard = Lifetime {
        life: life.clone(),
        opener: parent.native_app_handle.clone(),
    };
    let ready = life.clone();
    let child_prefill = prefill.clone();
    let app = App::new(AppSpec {
        min_size: Some(minimum),
        fonts: APP_FONTS,
        families: APP_FONT_FAMILIES,
        poll: Some(poll_child),
        ..AppSpec::new(title, size, AppState::default, view)
    })
    .titlebar(Titlebar::new(wizard::TITLEBAR_HEIGHT))
    .init(move || {
        // Keep the lifetime in the child AppState, so startup cancellation
        // and native teardown are visible even if on_close has no chance to run.
        let mut state = AppState::default();
        state.native_sync_child_lifetime = Some(guard);
        state.desktop = port;
        state.active = Section::Tools;
        state.show_native_transfer_tool(tool.body());
        state.sync_desktop_connections();
        apply_prefill(&mut state, child_prefill);
        state.list_migration_profiles();
        if tool.body() == NativeTool::SyncPreview {
            state
                .desktop
                .begin_job(datazen_ui_api::AdapterJob::ReadNativeDataSyncJobs);
        }
        state
    })
    .on_quit(|state, _| {
        if let Some(lifetime) = &mut state.native_sync_child_lifetime {
            lifetime.opener = None;
        }
    })
    .on_close(|state, _| {
        // Retire the port before returning focus to the opener.
        state.desktop = Box::new(datazen_ui_api::UnimplementedAdapter);
        if let Some(lifetime) = state.native_sync_child_lifetime.take() {
            let previous = lifetime.life.replace(Life::Closed);
            if previous == Life::Open {
                if let Some(opener) = &lifetime.opener {
                    opener.focus();
                }
            }
        }
    });

    let app_handle = app.handle();
    let handle = rune::open_window(
        WindowSpec::from_app(key, app)
            .on_created(|window| window.center())
            .on_ready(move |_| {
                if ready.get() == Life::Opening {
                    ready.set(Life::Open);
                }
            }),
    );
    let origin = parent.active;
    *tool.slot(parent) = Some(OpenWindow {
        handle,
        app: app_handle,
        life,
        origin,
        prefill,
    });
    tx.wake_after(POLL);
    true
}

pub(crate) fn poll_open(parent: &mut AppState, tx: &mut Tx) -> bool {
    poll_tool(parent, tx, Tool::Sync)
        | poll_tool(parent, tx, Tool::Schema)
        | poll_tool(parent, tx, Tool::Transfer)
}

fn poll_tool(parent: &mut AppState, tx: &mut Tx, tool: Tool) -> bool {
    let Some(window) = tool.slot(parent).as_ref() else {
        return false;
    };
    if window.life.get() == Life::Opening {
        if window.app.window_error().is_some() {
            window.life.set(Life::Failed);
        } else {
            tx.wake_after(POLL);
            return false;
        }
    }
    match window.life.get() {
        Life::Failed => {
            let origin = window.origin;
            let prefill = window.prefill.clone();
            let restore_embedded = parent.active == origin
                && !parent.connection_dialog_open
                && !parent.import_dialog_open
                && !parent.native_object_search_is_current();
            *tool.slot(parent) = None;
            if restore_embedded {
                open_embedded(parent, tool, prefill);
                return true;
            }
        }
        Life::Closed => *tool.slot(parent) = None,
        Life::Opening | Life::Open => {}
    }
    false
}

fn poll_child(state: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    let deliveries = state.desktop.poll_jobs();
    let dirty = !deliveries.is_empty() | state.native_transfer.tick_operation_error_copy(now);
    for delivery in deliveries {
        state.deliver_host_job(delivery);
    }
    state.restore_migration_profile_focus(tx);
    state.restore_schema_config_focus(tx);
    state.restore_transfer_mapping_focus(tx);
    state.restore_database_transfer_focus(tx);
    state.restore_formal_sync_focus(tx);
    let transfer = &state.native_transfer;
    if transfer.previewing_sync
        || transfer.comparing_schema
        || transfer.source.loading
        || transfer.target.loading
        || transfer.migration_history_pending()
        || transfer.reviewing.is_some()
        || transfer.running
        || transfer.database_transfer.busy()
        || transfer.sql_file.busy()
        || transfer.profiles.busy()
        || transfer.schema_deployment.busy()
        || transfer.schema_objects.busy()
        || transfer.schema_config.exporting()
        || transfer.formal_sync.busy()
        || transfer.sync_explanation.pending()
    {
        tx.wake_after(POLL);
    }
    dirty
}

fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    with_language(state.builtin_language(), || {
        let dark = state.theme_mode().resolve_dark(|| cx.system_dark());
        let tool = state.native_transfer.tool;
        let root = match tool {
            NativeTool::SchemaDiff => "native-schema-diff-window",
            NativeTool::SyncPreview => "native-data-sync-window",
            NativeTool::Transfer => "native-data-transfer-window",
        };
        let viewport = cx.layout_with(root, |rect| rect);
        wizard::view(state, root, viewport, cx.chrome_insets(), dark)
    })
}

#[cfg(test)]
mod tests {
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
        assert!(state.native_sync_window.is_none());
        crate::views::shell_menu::open_embedded_data_sync(&mut state);
        assert_eq!(state.active, Section::Tools);
        assert!(matches!(
            state.native_transfer.tool,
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
        assert!(state.native_sync_window.is_none() && state.native_schema_window.is_none());
        crate::views::shell_menu::open_embedded_schema_diff(&mut state);
        assert!(matches!(state.native_transfer.tool, NativeTool::SchemaDiff));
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
        assert!(state.native_transfer_window.is_none());
        crate::views::shell_menu::open_embedded_data_transfer(&mut state);
        assert!(matches!(state.native_transfer.tool, NativeTool::Transfer));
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
}
