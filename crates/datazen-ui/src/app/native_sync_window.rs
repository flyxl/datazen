//! Stock Linux/Windows read-only migration tool singletons; the existing embedded view remains the fallback.
use std::{cell::Cell, rc::Rc, time::Duration};

use rune::{col, App, AppHandle, AppSpec, Cx, El, ScrollSpec, Tx, WindowHandle, WindowSpec};
use crate::{
    constants::{APP_FONTS, APP_FONT_FAMILIES},
    i18n::{t, with_language},
    native_transfer_state::{MigrationHistoryLoad, NativeTool},
    state_def::AppState,
    types::Section,
    views::appearance_section::ThemeMode,
};

const POLL: Duration = Duration::from_millis(40);

#[derive(Clone, Copy)]
enum Tool { Sync, Schema }

impl Tool {
    fn config(self) -> (&'static str, &'static str, (f32, f32), (f32, f32)) {
        match self {
            Self::Sync => ("data-sync-singleton", "common.dataSyncTitle", (1000.0, 700.0), (600.0, 480.0)),
            Self::Schema => ("schema-diff-singleton", "win.schemaDiff", (900.0, 640.0), (560.0, 420.0)),
        }
    }

    fn slot(self, parent: &mut AppState) -> &mut Option<OpenWindow> {
        match self {
            Self::Sync => &mut parent.native_sync_window,
            Self::Schema => &mut parent.native_schema_window,
        }
    }

    fn body(self) -> NativeTool {
        match self { Self::Sync => NativeTool::SyncPreview, Self::Schema => NativeTool::SchemaDiff }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Life { Opening, Open, Failed, Closed }

pub(crate) struct OpenWindow {
    handle: WindowHandle,
    app: AppHandle<AppState>,
    life: Rc<Cell<Life>>,
    origin: Section,
}

pub(crate) struct Lifetime(Rc<Cell<Life>>);

impl Drop for Lifetime {
    fn drop(&mut self) {
        self.0.set(match self.0.get() {
            Life::Opening => Life::Failed,
            Life::Open => Life::Closed,
            other => other,
        });
    }
}

/// File/menu activation is blank by default. Existing children keep their endpoints and draft.
pub(crate) fn open_or_focus(parent: &mut AppState, tx: &mut Tx) -> bool {
    open_tool(parent, tx, Tool::Sync)
}

pub(crate) fn open_schema_or_focus(parent: &mut AppState, tx: &mut Tx) -> bool {
    open_tool(parent, tx, Tool::Schema)
}

fn open_tool(parent: &mut AppState, tx: &mut Tx, tool: Tool) -> bool {
    if rune::is_headless() || !parent.desktop.supports_native_transfer() { return false; }
    if let Some(window) = tool.slot(parent).as_ref() {
        match window.life.get() {
            Life::Opening => return true,
            Life::Open => { window.handle.open(); return true; }
            Life::Failed | Life::Closed => {}
        }
    }
    let port = match tool {
        Tool::Sync => parent.desktop.open_native_sync_window_port(),
        Tool::Schema => parent.desktop.open_native_schema_window_port(),
    };
    let Some(port) = port else { return false; };
    let (key, title_key, size, minimum) = tool.config();
    let title = with_language(parent.builtin_language(), || t(title_key));
    let life = Rc::new(Cell::new(Life::Opening));
    let guard = Lifetime(life.clone());
    let ready = life.clone();
    let app = App::new(AppSpec {
        min_size: Some(minimum),
        fonts: APP_FONTS,
        families: APP_FONT_FAMILIES,
        poll: Some(poll_child),
        ..AppSpec::new(title, size, AppState::default, view)
    })
    .init(move || {
        // Keep the lifetime in the child AppState, so startup cancellation
        // and native teardown are visible even if on_close has no chance to run.
        let mut state = AppState::default();
        state.native_sync_child_lifetime = Some(guard);
        state.desktop = port;
        state.active = Section::Tools;
        state.set_native_tool(tool.body());
        state.sync_desktop_connections();
        state
    })
    .on_close(|state, _| {
        if let Some(lifetime) = state.native_sync_child_lifetime.take() {
            lifetime.0.set(Life::Closed);
        }
        // Explicitly retire the typed port/lease; queued work cannot outlive
        // this window's answer channel, even if the runtime is retained briefly.
        state.desktop = Box::new(datazen_ui_api::UnimplementedAdapter);
    });

    let app_handle = app.handle();
    let handle = rune::open_window(WindowSpec::from_app(key, app)
        .on_created(|window| window.center())
        .on_ready(move |_| {
            if ready.get() == Life::Opening { ready.set(Life::Open); }
        }));
    let origin = parent.active;
    *tool.slot(parent) = Some(OpenWindow { handle, app: app_handle, life, origin });
    tx.wake_after(POLL);
    true
}

pub(crate) fn poll_open(parent: &mut AppState, tx: &mut Tx) -> bool {
    poll_tool(parent, tx, Tool::Sync) | poll_tool(parent, tx, Tool::Schema)
}

fn poll_tool(parent: &mut AppState, tx: &mut Tx, tool: Tool) -> bool {
    let Some(window) = tool.slot(parent).as_ref() else { return false; };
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
            let restore_embedded = parent.active == origin
                && !parent.connection_dialog_open
                && !parent.import_dialog_open
                && !parent.native_object_search_is_current();
            *tool.slot(parent) = None;
            if restore_embedded {
                match tool {
                    Tool::Sync => crate::views::shell_menu::open_embedded_data_sync(parent),
                    Tool::Schema => crate::views::shell_menu::open_embedded_schema_diff(parent),
                }
                return true;
            }
        }
        Life::Closed => *tool.slot(parent) = None,
        Life::Opening | Life::Open => {}
    }
    false
}

fn poll_child(state: &mut AppState, _: f64, tx: &mut Tx) -> bool {
    let deliveries = state.desktop.poll_jobs();
    let dirty = !deliveries.is_empty();
    for delivery in deliveries { state.deliver_host_job(delivery); }
    let sync = &state.native_transfer;
    if sync.previewing_sync || sync.comparing_schema || sync.source.loading || sync.target.loading
        || matches!(sync.history, Some(MigrationHistoryLoad::Loading))
    {
        tx.wake_after(POLL);
    }
    dirty
}

fn view(state: &AppState, cx: &mut Cx<AppState>) -> El {
    with_language(state.builtin_language(), || {
        let dark = match state.theme_mode() {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => cx.system_dark(),
        };
        let theme = crate::ui::theme::app_theme(dark);
        let schema = state.native_transfer.tool == NativeTool::SchemaDiff;
        let root = if schema { "native-schema-diff-window" } else { "native-data-sync-window" };
        let page = col().key(root).w_full().h_full().min_h(0.0)
            .gap(9.0).padding(10.0).fill(theme.bg)
            .scroll(ScrollSpec { stick_bottom: false });
        let viewport_height = cx.layout_with(root, |rect| rect[3]);
        if schema {
            crate::views::native_transfer::schema_diff_view(page, state, theme, dark, viewport_height)
        } else {
            crate::views::native_transfer::sync_preview_view(page, state, theme, dark, viewport_height)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage};

    struct EmbeddedOnly;
    impl DesktopAdapter for EmbeddedOnly {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> { Ok(Vec::new()) }
        fn supports_native_transfer(&self) -> bool { true }
        fn read_table_page(
            &mut self, _: &str, _: u32, _: u32, _: Option<&ColumnSort>, _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> { Err("unused".into()) }
        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("Data Sync surface must not write")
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
        assert!(matches!(state.native_transfer.tool, NativeTool::SyncPreview));

        for size in [(1000.0, 700.0), (600.0, 480.0)] {
            let mut child = AppState::default();
            child.desktop = Box::new(EmbeddedOnly);
            child.active = Section::Tools;
            child.set_native_tool(NativeTool::SyncPreview);
            let mut rt = Runtime::new(child, view, size, Env::new(false, 1.0));
            for _ in 0..20 { rt.frame(1.0 / 60.0); }
            let nodes = rt.elements();
            let has = |key| nodes.iter().any(|n| !n.exiting && n.key.as_deref() == Some(key));
            assert!(has("native-data-sync-window") && has("native-sync-endpoints-card"));
            assert!(has("native-sync-compare") && !has("native-tool-transfer"));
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
        assert_eq!(minimum, (560.0, 420.0));
        for size in [wide, minimum] {
            let mut child = AppState::default();
            child.desktop = Box::new(EmbeddedOnly);
            child.active = Section::Tools;
            child.set_native_tool(NativeTool::SchemaDiff);
            let mut rt = Runtime::new(child, view, size, Env::new(false, 1.0));
            for _ in 0..20 { rt.frame(1.0 / 60.0); }
            let nodes = rt.elements();
            let has = |key| nodes.iter().any(|n| !n.exiting && n.key.as_deref() == Some(key));
            assert!(has("native-schema-diff-window") && has("native-schema-endpoints-card"));
            assert!(has("native-schema-compare") && !has("native-sync-compare"));
            assert!(!has("native-tool-transfer") && !has("datazen-rail"));
        }
    }
}
