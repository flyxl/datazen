//! Port of `packages/frontend/src/windows/connection/ContentView.tsx` (view
//! composition only), consumed by `views::connection_page::connection_content`.
//!
//! The live workspace owns the toolbar, tab strip, content panes and status
//! bar. Table Detail, Query Detail and AI Chat attach through their actual
//! owners, and the KV workbench provides its own details/tools. All overlays
//! share the connection window's single layer.
//!
//! The workbench retains its existing real Query/AI/Table/Redis keys and
//! splitter behavior. React's independently focused second query editor is
//! still separate work; don't render an empty secondary pane as a substitute.

use crate::ui::layout::Flexible;
use rune::tok::{self};
use rune::{row, El, KeyEvent, Tx};

use crate::state_def::AppState;

/// Match React's window-level Space Details shortcut. The owning page root
/// receives preview events from siblings such as the navigator splitter too;
/// attaching this to ContentView alone misses those focused targets.
pub fn query_detail_key_preview(state: &mut AppState, event: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(&event.key, rune::Key::Text(value) if value == " ")
        || tx.key_repeat()
        || tx.text_focused()
        || !crate::data_grid::query_detail::applicable(state)
        || tx.focus_within("query-code-editor")
        || tx.focus_within("content-toolbar")
        || tx.focus_within("tab-strip")
        || tx.focus_within("content-view-drawers")
        || tx.focus_within("query-toolbar")
        || tx.focus_within("query-history-list")
        || tx.focus_within("query-error-actions")
        || tx.focus_within("query-explain-panel")
        || tx.focus_within("query-result-tabs")
    {
        return false;
    }
    crate::data_grid::query_detail::toggle(state, tx);
    true
}

/// The conditional structure of React `ContentView` that Rune can represent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ContentViewVm {
    /// A panel tab is active (React `activePanel != null`).
    pub has_active_panel: bool,
    /// Key-value panel: React hides the whole toolbar band.
    pub is_kv_panel: bool,
    /// React's `detailOpen` drawer.
    pub detail_open: bool,
    /// React's `detailPanelApplicable` gate for the detail affordance.
    pub detail_panel_applicable: bool,
    /// React `activePanel && !isKvPanel` — the toolbar gate.
    pub react_toolbar_gate: bool,
    /// React `activePanel` — the status-bar gate.
    pub react_status_gate: bool,
    /// The selected database object; `None` until a host object store owns one.
    pub object_vm: Option<super::database_object_view::DatabaseObjectVm>,
    /// The document browser; `None` until a host owns a document connection.
    pub document_vm: Option<super::document_connection_view::DocumentViewVm>,
}

impl ContentViewVm {
    pub fn show_toolbar(&self) -> bool {
        self.has_active_panel && !self.is_kv_panel
    }

    pub fn show_status_bar(&self) -> bool {
        self.has_active_panel
    }

    pub fn show_drawers(&self) -> bool {
        self.detail_open && self.detail_panel_applicable
    }

    /// An active database panel owns its status; a saved tab on another
    /// section or a disconnected landing is not an active database panel.
    pub fn from_host(state: &crate::state_def::AppState) -> Self {
        let has_active_panel = state.active == crate::types::Section::Workspace
            && state.connect_loading.is_none()
            && (state.tabs.selected().is_some()
                || state.native_kv.is_some()
                || state.er_schema.is_some());
        Self {
            has_active_panel,
            is_kv_panel: false,
            detail_open: crate::data_grid::query_detail::applicable(state)
                && state.query_detail_open,
            detail_panel_applicable: has_active_panel,
            // A retained DB tab is not an active panel on the Connections landing.
            react_toolbar_gate: false,
            react_status_gate: true,
            object_vm: None,
            document_vm: None,
        }
    }
}

/// Compose the content view from the existing Rune views. `vm` decides the
/// conditional structure; `state`/`theme` feed the reused body functions.
pub fn build(
    state: &crate::state_def::AppState,
    theme: tok::Theme,
    dark: bool,
    vm: &ContentViewVm,
    layer: &mut Vec<El>,
) -> El {
    let mut root = crate::ui::layout::full_column("content-view").flex_pane();
    let plain_home = super::connection_page::plain_connections_home(state, vm);
    let connected_home = super::connection_page::plain_connected_sql_home(state, vm);
    // Catalog views use the workspace toolbar while the attached relation is
    // current. Scoped inspection tabs opened from ER stay read-only.
    let scoped_table_inspection = state.active == crate::types::Section::Workspace
        && state.selected_bound_table().is_some_and(|target| {
            !state.selected_bound_view() || !state.bound_structure_is_current(target)
        });
    // React mounts this toolbar only for a selected, non-KV panel.
    // On the empty SQL Home, the real New Query and ER actions live in its cards.
    if plain_home || connected_home || scoped_table_inspection {
        root = root.child(row().key("content-toolbar-absent").h(0.0));
    } else if state.native_kv.is_some() && state.active == crate::types::Section::Workspace {
        root = root.child(row().key("content-toolbar-absent").h(0.0));
    } else if vm.react_toolbar_gate && vm.show_toolbar() {
        root = root.child(super::content_toolbar(state, theme, dark));
    } else if vm.react_toolbar_gate {
        root = root.child(row().key("content-toolbar-absent").h(0.0));
    } else {
        root = root.child(super::content_toolbar(state, theme, dark));
    }

    root = root
        .children(super::connection_open_view::failed_notice(state, dark))
        .children(state.sql_close_notice.as_ref().map(|notice| {
            crate::ui::typography::secondary_label(theme, notice.clone()).key("disconnect-notice")
        }))
        .children(super::navigation::saved_object_filter::status(state, theme));

    root = root.child(if state.active != crate::types::Section::Workspace {
        row().key("tab-strip-absent").h(0.0)
    } else if state.native_kv.is_some() {
        super::native_kv::workbench_tab_strip(state, dark)
            .unwrap_or_else(|| row().key("tab-strip-absent").h(0.0))
    } else if state.tabs.tabs().is_empty() {
        row().key("tab-strip-absent").h(0.0)
    } else {
        super::chrome::tab_strip_with_context(state, theme, dark, layer)
    });

    // Keep the existing body selection and AI admission. An overriding
    // connecting/monitor/object view or the KV workbench did not mount the
    // regular workspace AI aside. The live workspace's own content is now
    // bare, so its actual Detail and AI peers can be composed in order here.
    let override_body = super::connection_open_view::workspace_connecting_pane(state, dark)
        .or_else(|| super::navigator::native_monitor::view(state, dark))
        .or_else(|| super::navigator::native_objects::view(state, dark));
    let show_live_ai = override_body.is_none()
        && state.active == crate::types::Section::Workspace
        && state.native_kv.is_none()
        && state.ai_chat_open;
    let panes = crate::ui::layout::full_column("content-view-panes")
        .flex_pane()
        // The single overlay layer is shared by the body and both asides.
        .child(override_body.unwrap_or_else(|| super::page_body(state, theme, dark, layer)));

    // Build the AI aside at its previous point in the overlay sequence;
    // only its layout position changes, after Detail.
    let live_ai_aside = show_live_ai.then(|| super::ai_chat_aside(state, theme, dark, layer));
    let mut main = if show_live_ai {
        // Preserve the original AI group's and content pane's keys. Detail
        // must be a peer between the flexible content and the AI aside.
        crate::ui::layout::full_row("workspace-with-ai-chat")
            .flex_pane()
            .child(
                crate::ui::layout::split_column("workspace-content")
                    .min_h(0.0)
                    .child(panes),
            )
    } else {
        crate::ui::layout::full_row("content-view-main")
            .flex_pane()
            .child(panes)
    };
    if let Some(detail) = crate::data_grid::detail::mount(state, dark, layer) {
        main = main.child(detail);
    }

    if vm.show_drawers()
        && crate::data_grid::query_detail::applicable(state)
        && state.query_detail_open
    {
        main = main.child(crate::data_grid::query_detail::mount(state, dark, layer));
    } else {
        main = main.child(row().key("content-view-drawers-absent").size(0.0, 0.0));
    }
    root = root.child(if let Some(aside) = live_ai_aside {
        crate::ui::layout::full_row("content-view-main")
            .flex_pane()
            .child(main.child(aside))
    } else {
        main
    });

    if !plain_home && (!vm.react_status_gate || vm.show_status_bar()) {
        let live_panel = state.active == crate::types::Section::Workspace && vm.has_active_panel;
        root = root.child(super::chrome::content_status_bar_with_live_table_paint(
            state, dark, live_panel,
        ));
    } else {
        root = root.child(row().key("content-status-bar-absent").h(0.0));
    }

    root
}
