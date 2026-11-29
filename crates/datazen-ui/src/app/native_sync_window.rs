//! Stock Linux/Windows Data Sync singleton; the existing embedded view remains the fallback.
use std::{cell::Cell, rc::Rc, time::Duration};

use rune::{col, App, AppHandle, AppSpec, Cx, El, ScrollSpec, Tx, WindowHandle, WindowSpec};
use crate::{
    constants::{APP_FONTS, APP_FONT_FAMILIES},
    i18n::{t, with_language},
    native_transfer_state::NativeTool,
    state_def::AppState,
    types::Section,
    views::appearance_section::ThemeMode,
};

const KEY: &str = "data-sync-singleton";
const POLL: Duration = Duration::from_millis(40);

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
    if rune::is_headless() || !parent.desktop.supports_native_transfer() { return false; }
    if let Some(window) = parent.native_sync_window.as_ref() {
        match window.life.get() {
            Life::Opening => return true,
            Life::Open => { window.handle.open(); return true; }
            Life::Failed | Life::Closed => {}
        }
    }
    let Some(port) = parent.desktop.open_native_sync_window_port() else { return false; };
    let title = with_language(parent.builtin_language(), || t("common.dataSyncTitle"));
    let life = Rc::new(Cell::new(Life::Opening));
    let guard = Lifetime(life.clone());
    let ready = life.clone();
    let app = App::new(AppSpec {
        min_size: Some((600.0, 480.0)),
        fonts: APP_FONTS,
        families: APP_FONT_FAMILIES,
        poll: Some(poll_child),
        ..AppSpec::new(title, (1000.0, 700.0), AppState::default, view)
    })
    .init(move || {
        // Keep the lifetime in the child AppState, so startup cancellation
        // and native teardown are visible even if on_close has no chance to run.
        let mut state = AppState::default();
        state.native_sync_child_lifetime = Some(guard);
        state.desktop = port;
        state.active = Section::Tools;
        state.set_native_tool(NativeTool::SyncPreview);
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
    let handle = rune::open_window(WindowSpec::from_app(KEY, app)
        .on_created(|window| window.center())
        .on_ready(move |_| {
            if ready.get() == Life::Opening { ready.set(Life::Open); }
        }));
    parent.native_sync_window = Some(OpenWindow { handle, app: app_handle, life, origin: parent.active });
    tx.wake_after(POLL);
    true
}

pub(crate) fn poll_open(parent: &mut AppState, tx: &mut Tx) -> bool {
    let Some(window) = parent.native_sync_window.as_ref() else { return false; };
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
            let restore_embedded = parent.active == window.origin
                && !parent.connection_dialog_open
                && !parent.import_dialog_open
                && !parent.native_object_search_is_current();
            parent.native_sync_window = None;
            if restore_embedded {
                crate::views::shell_menu::open_embedded_data_sync(parent);
                return true;
            }
        }
        Life::Closed => parent.native_sync_window = None,
        Life::Opening | Life::Open => {}
    }
    false
}

fn poll_child(state: &mut AppState, _: f64, tx: &mut Tx) -> bool {
    let deliveries = state.desktop.poll_jobs();
    let dirty = !deliveries.is_empty();
    for delivery in deliveries { state.deliver_host_job(delivery); }
    let sync = &state.native_transfer;
    if sync.previewing_sync || sync.source.loading || sync.target.loading { tx.wake_after(POLL); }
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
        let page = col().key("native-data-sync-window").w_full().h_full().min_h(0.0)
            .gap(9.0).padding(10.0).fill(theme.bg)
            .scroll(ScrollSpec { stick_bottom: false });
        crate::views::native_transfer::sync_preview_view(page, state, theme, dark)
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
}
