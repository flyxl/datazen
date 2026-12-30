//! Give each open query tab its own editor without changing the native input
//! and rendering entry points. The selected draft lives in `AppState::sql`;
//! switching moves it, with its undo and redo history, into the parked map.

use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use datazen_ui_api::{NativeExecuteShortcut, TabKind, WorkspaceApi};
use rune::Tx;

use crate::{sql_editor::SqlEditor, state_def::AppState, types::Section};

pub(crate) mod execution_ask;
pub(crate) mod execution_review;
pub(crate) mod unsaved;

/// A dialog callback can consume only the draft that created it. A stale
/// button must leave a newer draft intact, even if the values are equal.
pub(crate) struct OneShot<T>(Option<(Rc<()>, T)>);

impl<T> Default for OneShot<T> {
    fn default() -> Self {
        Self(None)
    }
}

impl<T> OneShot<T> {
    pub(crate) fn clear(&mut self) {
        self.0 = None;
    }
    pub(crate) fn current(&self) -> Option<(&Rc<()>, &T)> {
        self.0.as_ref().map(|(token, p)| (token, p))
    }
    pub(crate) fn arm(&mut self, value: T) {
        self.0 = Some((Rc::new(()), value));
    }
    pub(crate) fn current_mut(&mut self) -> Option<&mut T> {
        self.0.as_mut().map(|(_, draft)| draft)
    }

    pub(crate) fn get(&self, token: &Rc<()>) -> Option<&T> {
        self.current()
            .filter(|(current, _)| Rc::ptr_eq(current, token))
            .map(|(_, draft)| draft)
    }

    pub(crate) fn take(&mut self, token: &Rc<()>) -> Option<T> {
        self.0
            .take_if(|(current, _)| Rc::ptr_eq(current, token))
            .map(|(_, draft)| draft)
    }
}

/// Capture the exact document revision and selection independently of the
/// route and session checks required by each operation.
pub(crate) struct EditorSnapshot {
    identity: Rc<()>,
    revision: u64,
    selection: crate::sql_editor::Selection,
}

impl EditorSnapshot {
    pub(crate) fn capture(sql: &SqlEditor) -> Self {
        let (identity, revision) = sql.query_document_stamp();
        Self {
            identity: Rc::clone(identity),
            revision,
            selection: sql.selection().clone(),
        }
    }

    pub(crate) fn matches(&self, sql: &SqlEditor) -> bool {
        let (identity, revision) = sql.query_document_stamp();
        Rc::ptr_eq(identity, &self.identity)
            && revision == self.revision
            && sql.selection() == &self.selection
    }
}

type EditorScroll = Rc<Cell<[f32; 2]>>;

/// The callback and its internal scroll anchor belong to the same draft.
#[derive(Clone, Debug)]
pub(crate) struct QueryEditorViewport {
    pub anchor: String,
    pub offset: EditorScroll,
}

impl QueryEditorViewport {
    /// A dock action built for another draft (including a reset/reused tab
    /// id) must never select ranges in the now-mounted editor.
    pub(crate) fn owns_current_query(&self, state: &AppState) -> bool {
        state.active == Section::Workspace
            && state.native_kv.is_none()
            && state.connect_loading.is_none()
            && state.query_editor_matches_connection()
            && state.tabs.selected().is_some_and(|tab| {
                tab.kind == TabKind::Query && state.query_editor_tabs.active == Some(tab.id)
            })
            && Rc::ptr_eq(&self.offset, &state.query_editor_tabs.scroll)
    }
}

struct ParkedDraft {
    editor: SqlEditor,
    scroll: EditorScroll,
    connection: Option<String>,
    bind_param_edits: BTreeMap<String, rune::TextEdit>,
}

#[derive(Default)]
struct RetainedResults {
    tabs: Vec<crate::state_def::QueryResultTab>,
    selected: Option<u32>,
    grid: Option<crate::data_grid::DataGrid>,
    view: crate::types::ResultView,
    focused: bool,
    find: rune::TextEdit,
    find_owner: Option<(u32, u32)>,
    find_query: crate::data_grid::FindQuery,
    find_replace: rune::TextEdit,
    find_column_open: bool,
    find_operator_open: bool,
    export_dialog: Option<u32>,
    export_form: crate::components::data_table::data_export_dialog::DataExportVm,
    edit_input: rune::TextEdit,
    notice: Option<String>,
}

struct ResultDelivery {
    generation: u32,
    editor: u32,
    delivered: bool,
}

#[derive(Default)]
pub(crate) struct QueryEditorTabs {
    unsaved: unsaved::Unsaved,
    active: Option<u32>,
    scroll: EditorScroll,
    connection: Option<String>,
    parked: HashMap<u32, ParkedDraft>,
    pub(crate) bind_param_edits: BTreeMap<String, rune::TextEdit>,
    /// Non-sensitive submitted values shared by parameter stable ID.
    pub(crate) bind_param_history: BTreeMap<String, Vec<String>>,
    pub(crate) bind_param_history_open: Option<String>,
    pub(crate) bind_param_history_index: usize,
    results: HashMap<u32, RetainedResults>,
    running_result: Option<ResultDelivery>,
    scroll_mount: Option<u32>,
    scroll_restore_pending: Option<u32>,
    pending_scroll: Option<[f32; 2]>,
    snippets_menu: Option<u32>,
    pub(crate) context_point: Option<rune::PointerPress>,
    pub(crate) context_favorite: Option<crate::app::query_favorite::FavoriteDraft>,
    pub(crate) context_epoch: u64,
    pub(crate) tab_session: Rc<()>,
    pub(crate) tab_close_menu: Option<TabCloseMenu>,
    execution_ask: execution_ask::Ask,
    execution_review: execution_review::Review,
}

pub(crate) struct TabCloseMenu {
    pub(crate) id: u32,
    pub(crate) point: rune::PointerPress,
    pub(crate) lease: Rc<()>,
}

impl QueryEditorTabs {
    fn viewport(&self, id: u32) -> QueryEditorViewport {
        QueryEditorViewport {
            anchor: format!("query-editor-draft-{id}-scroll-anchor"),
            offset: self.scroll.clone(),
        }
    }

    // A first layout can report zero before the draft is restored, even
    // when it has already been switched out again.
    fn apply_pending_scroll(&mut self) {
        if let Some(offset) = self.pending_scroll.take() {
            self.scroll.set(offset);
        }
    }
}

impl AppState {
    fn replace_query_results(&mut self, next: RetainedResults) -> RetainedResults {
        RetainedResults {
            tabs: std::mem::replace(&mut self.query_result_tabs, next.tabs),
            selected: std::mem::replace(&mut self.selected_query_result, next.selected),
            grid: std::mem::replace(&mut self.result_grid, next.grid),
            view: std::mem::replace(&mut self.result_view, next.view),
            focused: std::mem::replace(&mut self.result_focused, next.focused),
            find: std::mem::replace(&mut self.result_find, next.find),
            find_owner: std::mem::replace(&mut self.result_find_owner, next.find_owner),
            find_query: std::mem::replace(&mut self.result_find_query, next.find_query),
            find_replace: std::mem::replace(&mut self.result_find_replace, next.find_replace),
            find_column_open: std::mem::replace(
                &mut self.result_find_column_open,
                next.find_column_open,
            ),
            find_operator_open: std::mem::replace(
                &mut self.result_find_operator_open,
                next.find_operator_open,
            ),
            export_dialog: std::mem::replace(&mut self.query_export_dialog, next.export_dialog),
            export_form: std::mem::replace(&mut self.query_export_form, next.export_form),
            edit_input: std::mem::replace(&mut self.result_edit_input, next.edit_input),
            notice: std::mem::replace(&mut self.query_notice, next.notice),
        }
    }

    pub(crate) fn bind_query_result_delivery(&mut self, generation: u32) {
        self.query_editor_tabs.running_result =
            self.query_editor_tabs.active.map(|editor| ResultDelivery {
                generation,
                editor,
                delivered: false,
            });
    }

    pub(crate) fn query_loading_for_editor(&self) -> bool {
        self.query_loading.is_some_and(|generation| {
            self.query_editor_tabs
                .running_result
                .as_ref()
                .filter(|owner| owner.generation == generation)
                .is_none_or(|owner| self.query_editor_tabs.active == Some(owner.editor))
        })
    }

    pub(crate) fn deliver_to_query_editor(
        &mut self,
        generation: u32,
        deliver: impl FnOnce(&mut Self),
    ) {
        let Some(delivery) = self
            .query_editor_tabs
            .running_result
            .as_mut()
            .filter(|owner| owner.generation == generation)
        else {
            deliver(self);
            return;
        };
        if delivery.delivered {
            return;
        }
        // Retain the delivery record until the next run so a duplicate
        // completion cannot take the unbound path into the visible tab.
        delivery.delivered = true;
        let owner = delivery.editor;
        if self.query_editor_tabs.active == Some(owner) {
            deliver(self);
        } else if self
            .tabs
            .get(owner)
            .is_some_and(|tab| tab.kind == TabKind::Query)
        {
            let destination = self
                .query_editor_tabs
                .results
                .remove(&owner)
                .unwrap_or_default();
            let visible = self.replace_query_results(destination);
            deliver(self);
            let destination = self.replace_query_results(visible);
            self.query_editor_tabs.results.insert(owner, destination);
        }
    }

    pub(crate) fn retained_query_result_mut(
        &mut self,
        id: u32,
    ) -> Option<&mut crate::state_def::QueryResultTab> {
        self.retained_result_with_editor_grid(id)
            .map(|(tab, _)| tab)
    }

    /// Each editor stores its selected result's grid separately from the tab.
    /// Other results keep their grids on the tabs themselves.
    pub(crate) fn retained_result_with_editor_grid(
        &mut self,
        id: u32,
    ) -> Option<(
        &mut crate::state_def::QueryResultTab,
        Option<&mut crate::data_grid::DataGrid>,
    )> {
        let active = (
            &mut self.query_result_tabs,
            self.selected_query_result,
            &mut self.result_grid,
        );
        let parked = self
            .query_editor_tabs
            .results
            .values_mut()
            .map(|editor| (&mut editor.tabs, editor.selected, &mut editor.grid));
        std::iter::once(active)
            .chain(parked)
            .find_map(|(tabs, selected, grid)| {
                let tab = tabs.iter_mut().find(|tab| tab.id == id)?;
                Some((tab, grid.as_mut().filter(|_| selected == Some(id))))
            })
    }

    /// These point-anchored overlays share a single Query keyboard surface.
    /// Clearing the old request also invalidates its delayed callbacks.
    pub(crate) fn dismiss_query_point_menus(&mut self) {
        self.close_query_document_context();
        self.query_history.row_menu = None;
        self.query_editor_tabs.tab_close_menu = None;
        self.query_favorite_menu.clear();
    }

    pub(crate) fn open_query_document_context(&mut self, point: rune::PointerPress) {
        self.dismiss_query_point_menus();
        self.set_query_snippet_menu_owner(None);
        self.query_editor_tabs.context_favorite = self.capture_query_context_favorite();
        self.query_editor_tabs.context_epoch = self.query_editor_tabs.context_epoch.wrapping_add(1);
        self.query_editor_tabs.context_point = Some(point);
    }

    pub(crate) fn close_query_document_context(&mut self) {
        self.query_editor_tabs.context_point = None;
        self.query_editor_tabs.context_favorite = None;
    }

    pub(crate) fn query_drafts_allow_sql_disconnect(&self) -> bool {
        self.tabs
            .tabs()
            .iter()
            .all(|tab| tab.kind != TabKind::Query || self.can_context_close_query_tab(tab.id))
    }

    pub(crate) fn can_context_close_query_tab(&self, id: u32) -> bool {
        self.active == Section::Workspace
            && self.native_kv.is_none()
            && self.connect_loading.is_none()
            && (self.query_tab_draft_is_pristine(id)
                || (self.query_has_saved_baseline(id) && !self.unsaved_query(id)))
    }

    pub(crate) fn query_tab_draft_is_pristine(&self, id: u32) -> bool {
        if !self
            .tabs
            .get(id)
            .is_some_and(|tab| tab.kind == TabKind::Query)
        {
            return false;
        }
        if self.query_editor_tabs.active == Some(id) {
            self.sql.is_pristine_empty()
        } else {
            self.query_editor_tabs
                .parked
                .get(&id)
                .is_some_and(|draft| draft.editor.is_pristine_empty())
        }
    }

    pub(crate) fn sync_query_editor_to_selected_tab(&mut self) {
        let next = self.tabs.selected_query().map(|tab| tab.id);
        let previous = self.query_editor_tabs.active;
        if next == previous {
            return;
        }

        self.cancel_query_editor_input();
        self.query_editor_tabs.execution_ask.clear();
        self.query_editor_tabs.execution_review.clear();
        self.query_editor_tabs.apply_pending_scroll();
        let old = ParkedDraft {
            editor: std::mem::replace(&mut self.sql, SqlEditor::from_doc("")),
            scroll: std::mem::take(&mut self.query_editor_tabs.scroll),
            connection: self.query_editor_tabs.connection.take(),
            bind_param_edits: std::mem::take(&mut self.query_editor_tabs.bind_param_edits),
        };
        if let Some(id) = previous {
            if self
                .tabs
                .get(id)
                .is_some_and(|tab| tab.kind == TabKind::Query)
            {
                self.query_editor_tabs.parked.insert(id, old);
            }
        }

        self.query_export_dialog = None;
        self.reset_native_result_find();
        for tab in &mut self.query_result_tabs {
            tab.chart.dismiss_overlays();
            tab.result_edits.dismiss();
        }
        let results = next
            .and_then(|id| self.query_editor_tabs.results.remove(&id))
            .unwrap_or_default();
        let previous_results = self.replace_query_results(results);
        if let Some(id) = previous.filter(|id| self.tabs.tabs().iter().any(|tab| tab.id == *id)) {
            self.query_editor_tabs.results.insert(id, previous_results);
        } else {
            self.release_result_resources(previous_results.tabs);
        }
        self.query_editor_tabs.active = next;
        self.query_editor_tabs.scroll_mount = None;
        if let Some(id) = next {
            if let Some(draft) = self.query_editor_tabs.parked.remove(&id) {
                self.sql = draft.editor;
                self.query_editor_tabs.pending_scroll = Some(draft.scroll.get());
                self.query_editor_tabs.scroll = draft.scroll;
                self.query_editor_tabs.connection = draft.connection;
                self.query_editor_tabs.bind_param_edits = draft.bind_param_edits;
            } else {
                self.query_editor_tabs.connection = self.query_editor_current_connection();
            }
        }
        self.result_focused = false;
    }

    pub(crate) fn discard_query_editor_tab(&mut self, tab: u32) {
        if self
            .query_editor_tabs
            .tab_close_menu
            .as_ref()
            .is_some_and(|menu| menu.id == tab)
        {
            self.query_editor_tabs.tab_close_menu = None;
        }
        self.query_editor_tabs.unsaved.saved.remove(&tab);
        self.query_editor_tabs.parked.remove(&tab);
        if let Some(results) = self.query_editor_tabs.results.remove(&tab) {
            self.release_result_resources(results.tabs);
        }
    }

    pub(crate) fn reset_query_editor_tabs(&mut self) {
        self.cancel_native_query_format();
        self.cancel_query_regex();
        self.cancel_regex_marks();
        self.sql = SqlEditor::from_doc("");
        let ask_enabled = self.query_editor_tabs.execution_ask.enabled;
        let results = std::mem::take(&mut self.query_editor_tabs).results;
        self.query_editor_tabs.execution_ask.enabled = ask_enabled;
        let current = self.replace_query_results(RetainedResults::default());
        self.release_result_resources(current.tabs);
        for (_, result) in results {
            self.release_result_resources(result.tabs);
        }
        self.query_export_dialog = None;
    }

    pub(crate) fn release_result_resources(
        &mut self,
        tabs: impl IntoIterator<Item = crate::state_def::QueryResultTab>,
    ) {
        for source in tabs
            .into_iter()
            .filter_map(|tab| tab.artifact)
            .filter(|source| !source.writable_keys.is_empty())
        {
            self.desktop
                .begin_job(datazen_ui_api::AdapterJob::ReleaseNativeQueryResult {
                    execution_id: source.execution_id,
                });
        }
    }

    pub(crate) fn cancel_query_editor_input(&mut self) {
        self.query_export_dialog = None;
        if let Some(tab) = self.selected_result_mut() {
            tab.chart.dismiss_overlays();
            tab.result_edits.dismiss();
        }
        self.cancel_native_query_format();
        self.cancel_query_regex();
        self.cancel_regex_marks();
        self.query_editor_tabs.snippets_menu = None;
        self.dismiss_query_point_menus();
        self.sql.preedit("");
        self.sql.dismiss_find();
        self.sql.goto_lease = None;
        self.sql.blur();
        self.query_editor_tabs.scroll_mount = None;
        self.query_editor_tabs.scroll_restore_pending = None;
        if self.query_editor_tabs.active.is_some()
            && self.query_editor_tabs.pending_scroll.is_none()
        {
            self.query_editor_tabs.pending_scroll = Some(self.query_editor_tabs.scroll.get());
        }
    }

    pub(crate) fn query_snippet_menu_owner(&self) -> Option<u32> {
        self.query_editor_tabs
            .snippets_menu
            .filter(|owner| self.snippet_edit_owner() == Some(*owner))
    }

    pub(crate) fn snippet_edit_owner(&self) -> Option<u32> {
        if self.active != Section::Workspace
            || self.native_kv.is_some()
            || self.query_loading.is_some()
            || self.native_query_selected()
            || self.sql.composition().is_some()
        {
            return None;
        }
        let tab = self.tabs.selected_query()?;
        (self.query_editor_tabs.active == Some(tab.id)).then_some(tab.id)
    }

    pub(crate) fn set_query_snippet_menu_owner(&mut self, owner: Option<u32>) {
        if owner.is_some() {
            self.dismiss_query_point_menus();
        }
        self.query_editor_tabs.snippets_menu = owner;
    }

    pub(crate) fn retire_invalid_query_snippet_menu(&mut self) -> bool {
        if self.query_editor_tabs.snippets_menu.is_some()
            && self.query_snippet_menu_owner().is_none()
        {
            self.query_editor_tabs.snippets_menu = None;
            return true;
        }
        false
    }

    pub(crate) fn query_editor_viewport(&self) -> Option<QueryEditorViewport> {
        let tabs = &self.query_editor_tabs;
        Some(tabs.viewport(tabs.active?))
    }

    pub(crate) fn restore_query_editor_scroll(&mut self, tx: &mut Tx) -> bool {
        let tabs = &mut self.query_editor_tabs;
        let mounted = tabs
            .active
            .filter(|_| self.active == Section::Workspace && self.native_kv.is_none());
        if mounted == tabs.scroll_mount && tabs.scroll_restore_pending.is_none() {
            return false;
        }
        let Some(id) = mounted else {
            tabs.scroll_mount = None;
            tabs.scroll_restore_pending = None;
            return false;
        };
        // Poll precedes the view commit. Target the new editor after it mounts.
        if tabs.scroll_restore_pending != Some(id) {
            tabs.scroll_restore_pending = Some(id);
            tx.wake_after(std::time::Duration::from_millis(16));
            return false;
        }
        tabs.scroll_restore_pending = None;
        tabs.scroll_mount = Some(id);
        // A new tab has no saved offset. Sending (0, 0) here would consume
        // the first wheel gesture delivered with this frame.
        if tabs.pending_scroll.is_some() {
            tabs.apply_pending_scroll();
            tabs.viewport(id)
                .restore(tx, self.native_editor_soft_wrap_policy() == Some(true));
        }
        true
    }

    pub(crate) fn query_editor_current_connection(&self) -> Option<String> {
        self.desktop_connection.clone().or_else(|| {
            // Do not reinterpret the in-memory demo as the current connection
            // when a real live catalog is present without a profile identity.
            if self.desktop_catalog.is_some() {
                return None;
            }
            self.workspace
                .session()
                .map(|session| session.connection_id.clone())
        })
    }

    pub(crate) fn query_editor_matches_connection(&self) -> bool {
        self.query_editor_tabs
            .connection
            .as_ref()
            .is_none_or(|owner| self.query_editor_current_connection().as_ref() == Some(owner))
    }

    pub(crate) fn query_tab_connection(&self, id: u32) -> Option<&str> {
        if self.query_editor_tabs.active == Some(id) {
            self.query_editor_tabs.connection.as_deref()
        } else {
            self.query_editor_tabs
                .parked
                .get(&id)
                .and_then(|draft| draft.connection.as_deref())
        }
    }

    pub(crate) fn uses_alternate_execute_shortcut(&self) -> bool {
        self.desktop.native_execute_shortcut() == Some(NativeExecuteShortcut::ModR)
    }

    pub(crate) fn owns_query_execution_shortcut(&self, tx: &Tx) -> bool {
        crate::sql_editor::query_canvas_focused(tx)
            && self.sql.focused()
            && !self.result_focused
            && self.connect_loading.is_none()
            && self.snippet_edit_owner().is_some()
            && self.query_editor_matches_connection()
    }

    pub(crate) fn owns_results_rerun_shortcut(&self, tx: &Tx) -> bool {
        tx.focused() == Some("result-data-grid-scroll")
            && self.result_focused
            && self.selected_query_result.is_some()
            && self
                .result_grid
                .as_ref()
                .is_some_and(|grid| grid.has_selection())
            && self.effective_result_view() == crate::types::ResultView::Table
            && self.connect_loading.is_none()
            && self.snippet_edit_owner().is_some()
            && self.query_editor_matches_connection()
    }

    pub(crate) fn owns_query_document_shortcut(&self, tx: &Tx) -> bool {
        self.active == Section::Workspace
            && self.native_kv.is_none()
            && crate::sql_editor::query_canvas_focused(tx)
            && self.sql.focused()
            && self.sql.composition().is_none()
            && !self.result_focused
            && self.connect_loading.is_none()
            && self.tabs.selected().is_some_and(|tab| {
                tab.kind == TabKind::Query && self.query_editor_tabs.active == Some(tab.id)
            })
            && self.query_editor_matches_connection()
    }

    pub(crate) fn bind_query_editor_for_execution(&mut self) -> bool {
        if !self.query_editor_matches_connection() {
            self.query_action_notice("This query tab belongs to a different connection. Reopen that connection or start a new query.");
            return false;
        }
        if self.query_editor_tabs.active.is_some() && self.query_editor_tabs.connection.is_none() {
            self.query_editor_tabs.connection = self.query_editor_current_connection();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn restore_after_mount(state: &mut AppState) {
        assert!(!state.restore_query_editor_scroll(&mut Tx::default()));
        assert!(state.restore_query_editor_scroll(&mut Tx::default()));
    }

    #[test]
    fn find_dock_owner_never_targets_a_new_draft_even_with_the_same_tab_id() {
        let mut state = AppState::default();
        let a = state.open_query_tab("A").unwrap();
        let owner = state.query_editor_viewport().unwrap();
        assert!(owner.owns_current_query(&state));
        state.open_query_tab("B").unwrap();
        assert!(!owner.owns_current_query(&state));
        assert!(state.select_tab(a));
        assert!(
            owner.owns_current_query(&state),
            "the parked draft retains its identity"
        );
        state.reset_query_editor_tabs();
        state.sync_query_editor_to_selected_tab();
        assert_eq!(state.tabs.selected().unwrap().id, a);
        assert!(
            !owner.owns_current_query(&state),
            "an old dock cannot hit a new editor"
        );
    }

    #[test]
    fn first_layout_report_cannot_clobber_a_pending_offset_even_on_rapid_switch() {
        let mut s = AppState::default();
        let a = s.open_query_tab("A").unwrap();
        restore_after_mount(&mut s);
        let a_frame = s.query_editor_viewport().unwrap();
        a_frame.offset.set([83.0, 414.0]);

        let b = s.open_query_tab("B").unwrap();
        restore_after_mount(&mut s);
        let b_frame = s.query_editor_viewport().unwrap();
        b_frame.offset.set([19.0, 212.0]);
        assert_ne!(
            a_frame.anchor, b_frame.anchor,
            "queued A scroll cannot find B's viewport"
        );

        assert!(s.select_tab(a));
        // In Rune the new view's first layout can run before the next poll.
        // Simulate a zero layout report and an immediate second tab click.
        let a_again = s.query_editor_viewport().unwrap();
        assert_eq!(a_again.anchor, a_frame.anchor);
        a_again.offset.set([0.0, 0.0]);
        assert!(s.select_tab(b));
        restore_after_mount(&mut s);
        assert_eq!(b_frame.offset.get(), [19.0, 212.0]);

        assert!(s.select_tab(a));
        s.query_editor_viewport().unwrap().offset.set([0.0, 0.0]);
        restore_after_mount(&mut s);
        assert_eq!(a_frame.offset.get(), [83.0, 414.0]);
    }
}
