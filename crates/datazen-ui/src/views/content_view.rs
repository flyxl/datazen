//! Port of `packages/frontend/src/windows/connection/ContentView.tsx` (view
//! composition only), consumed by `views::connection_page::connection_content`.
//!
//! React's 782-line component is mostly hooks: schema loading, panel/table
//! stores, AI draft bridging, KV slots and a dozen dialog open flags. Those
//! have no Rune equivalents yet; this module ports the *rendered structure*
//! honestly and leaves the missing host capabilities documented rather than
//! faking them:
//!
//! - toolbar: React skips the 48pt band for a KV panel — [`ContentViewVm`]
//!   pins that gate; the host keeps its existing always-mounted key.
//! - tab strip: reused from `views::tab_strip` (Workspace only).
//! - main row: the existing `views::page_body` (query editor / result grid /
//!   table view / home) plus a right-hand drawer host.
//! - split panes: React's `focusedPaneId` keeps a secondary pane per tab. Rune
//!   has no pane store, so the secondary pane is VM-gated and empty.
//! - status bar reused; connection dialogs mount through the single owned
//!   window layer in `connection_page`/ `modal_layer`, not a second content
//!   snapshot with no action owner.
//!
//! Keys: `content-view`, `content-view-main`, `content-view-panes`,
//! `content-view-split`, `content-view-pane-secondary`, `content-view-drawers`,
//! `content-view-detail`, `content-view-detail-close`, `content-view-ai`,
//! `content-view-ai-close`. Existing pinned keys
//! (`content-toolbar`, `tab-strip`/`tab-strip-absent`, `content-status-bar`,
//! `page_body`'s keys) are composed unchanged.
//!
//! Every reusable item carries `#[allow(dead_code)]` with the same removal
//! stage: the panel-store / drawer / dialog view track that wires real content.

use std::rc::Rc;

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
    /// React's `aiChatOpen` drawer.
    pub ai_chat_open: bool,
    /// React's `detailPanelApplicable` gate for the detail affordance.
    pub detail_panel_applicable: bool,
    /// The active panel has a second pane (React `focusedPaneId` split).
    pub split_secondary: bool,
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
        (self.detail_open && self.detail_panel_applicable) || self.ai_chat_open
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
            ai_chat_open: false,
            detail_panel_applicable: has_active_panel,
            split_secondary: false,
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
    let mut panes = crate::ui::layout::full_column("content-view-panes")
        .flex_pane()
        // The single overlay layer is shared by the body and both asides.
        .child(override_body.unwrap_or_else(|| super::page_body(state, theme, dark, layer)));

    if vm.split_secondary {
        panes = panes
            .child(
                crate::ui::layout::full_row("content-view-split")
                    .h(1.0)
                    .fill(theme.text_secondary),
            )
            .child(
                crate::ui::layout::full_row("content-view-pane-secondary")
                    .flex_pane()
                    .label("Secondary pane"),
            );
    }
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

    if vm.detail_open && vm.detail_panel_applicable && !vm.ai_chat_open {
        main = main.child(crate::data_grid::query_detail::mount(state, dark, layer));
    } else if vm.show_drawers() {
        // Legacy standalone composition interface: the live AI route is
        // separately owned, and from_host never supplies its old AI flag.
        // T245: the drawer host is the real `ContentViewDrawers` port. The VM
        // carries the two flags; every other input defaults (the host that owns
        // the panel store will fill it). The pinned drawer keys are preserved by
        // the port itself.
        let drawer_vm = super::content_view_drawers::DrawerState {
            detail_open: vm.detail_open,
            ai_chat_open: vm.ai_chat_open,
            detail_panel_applicable: vm.detail_panel_applicable,
            // The pre-port host has no db-session id, but its existing tests
            // pin that `ai_chat_open` alone mounts the AI drawer. Supply the
            // flag as the gate so the old composition behavior is preserved.
            has_db_session: vm.ai_chat_open,
            panel_id: String::new(),
            panel_kind: if crate::data_grid::query_detail::applicable(state) {
                super::content_view_drawers::PanelKind::Query
            } else {
                super::content_view_drawers::PanelKind::Other
            },
            focused_pane: None,
            panes: std::collections::HashMap::new(),
            editor_selection: String::new(),
            verdict: None,
            resolving_origin: false,
            key_props_slot: false,
            // The pre-port host has no resizable sidebar; use the minimum so
            // the AI drawer fits the fixed 280pt drawer column at 960px.
            sidebar_width: 240.0,
            table_columns: Vec::new(),
            table_rows: Vec::new(),
            table_detail_row_index: None,
            kv_selected_key: None,
        };
        let mut layer = Vec::new();
        super::content_view_drawers::build::<AppState>(
            &drawer_vm,
            None::<Rc<dyn Fn(&mut AppState, super::content_view_drawers::DrawerAction) + 'static>>,
            dark,
            &mut layer,
        );
        // The port mounts the `content-view-drawers` root and its drawers.
        main = main.children(layer);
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
