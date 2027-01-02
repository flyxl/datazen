use std::{
    cell::Cell,
    collections::{BTreeMap, HashMap},
    rc::Rc,
};

use datazen_ui_api::{NativeExecuteShortcut, TabKind, WorkspaceApi};
use rune::Tx;

use crate::{
    sql_editor::SqlEditor,
    state_def::{AppState, QueryResultSession, QueryResultTab, QueryStore},
    types::Section,
};

pub(crate) mod execution_ask;
pub(crate) mod execution_review;
pub(crate) mod paste_in;
pub(crate) mod unsaved;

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

#[derive(Clone, Debug)]
pub(crate) struct QueryEditorViewport {
    pub anchor: String,
    pub offset: EditorScroll,
}

impl QueryEditorViewport {
    pub(crate) fn owns_current_query(&self, state: &AppState) -> bool {
        state.active == Section::Workspace
            && state.connection.native_kv.is_none()
            && state.connection.connect_loading.is_none()
            && state.query_editor_matches_connection()
            && state.tabs.selected().is_some_and(|tab| {
                tab.kind == TabKind::Query && state.query.active_editor.owner == Some(tab.id)
            })
            && Rc::ptr_eq(&self.offset, &state.query.active_editor.scroll)
    }
}

pub struct QueryEditorDraft {
    owner: Option<u32>,
    pub sql: SqlEditor,
    pub results: QueryResultSession,
    scroll: EditorScroll,
    connection: Option<String>,
    pub(crate) bind_param_edits: BTreeMap<String, rune::TextEdit>,
}

impl Default for QueryEditorDraft {
    fn default() -> Self {
        Self::with_editor(None, SqlEditor::new())
    }
}

impl QueryEditorDraft {
    fn with_editor(owner: Option<u32>, sql: SqlEditor) -> Self {
        Self {
            owner,
            sql,
            results: QueryResultSession::default(),
            scroll: EditorScroll::default(),
            connection: None,
            bind_param_edits: BTreeMap::new(),
        }
    }

    fn empty_for_switch(owner: Option<u32>) -> Self {
        Self::with_editor(owner, SqlEditor::from_doc(""))
    }

    fn viewport(&self, id: u32) -> QueryEditorViewport {
        QueryEditorViewport {
            anchor: format!("query-editor-draft-{id}-scroll-anchor"),
            offset: self.scroll.clone(),
        }
    }
}

struct ResultDelivery {
    generation: u32,
    editor: u32,
    delivered: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum ResultSlot {
    Unbound,
    Editor(u32),
}

#[derive(Default)]
pub(crate) struct QueryEditorTabs {
    unsaved: unsaved::Unsaved,
    parked: HashMap<u32, QueryEditorDraft>,
    running_result: Option<ResultDelivery>,
    next_result_id: u32,
    pub(crate) bind_param_history: BTreeMap<String, Vec<String>>,
    pub(crate) bind_param_history_open: Option<String>,
    pub(crate) bind_param_history_index: usize,
    scroll_mount: Option<u32>,
    scroll_restore_pending: Option<u32>,
    pending_scroll: Option<[f32; 2]>,
    snippets_menu: Option<u32>,
    pub(crate) paste_in: paste_in::PasteInState,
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
    pub(crate) fn result_ids(&mut self) -> &mut u32 {
        &mut self.next_result_id
    }

    fn apply_pending_scroll(&mut self, draft: &QueryEditorDraft) {
        if let Some(offset) = self.pending_scroll.take() {
            draft.scroll.set(offset);
        }
    }
}

impl QueryStore {
    fn switch_editor_draft(
        &mut self,
        next: Option<u32>,
        retain_previous: Option<u32>,
        new_connection: Option<String>,
    ) -> Vec<QueryResultTab> {
        let old = std::mem::replace(
            &mut self.active_editor,
            QueryEditorDraft::empty_for_switch(next),
        );
        let released = if let Some(id) = retain_previous {
            self.query_editor_tabs.parked.insert(id, old);
            Vec::new()
        } else {
            old.results.tabs
        };
        self.query_editor_tabs.scroll_mount = None;
        if let Some(draft) = next.and_then(|id| self.query_editor_tabs.parked.remove(&id)) {
            self.query_editor_tabs.pending_scroll = Some(draft.scroll.get());
            self.active_editor = draft;
        } else if next.is_some() {
            self.active_editor.connection = new_connection;
        }
        self.active_editor.results.focused = false;
        released
    }

    pub(crate) fn result_slot(
        &mut self,
        slot: ResultSlot,
    ) -> Option<(&mut QueryResultSession, &mut u32)> {
        let session = match slot {
            ResultSlot::Unbound => &mut self.active_editor.results,
            ResultSlot::Editor(editor) if self.active_editor.owner == Some(editor) => {
                &mut self.active_editor.results
            }
            ResultSlot::Editor(editor) => {
                &mut self.query_editor_tabs.parked.get_mut(&editor)?.results
            }
        };
        Some((session, &mut self.query_editor_tabs.next_result_id))
    }

    fn claim_result_delivery(&mut self, generation: u32) -> Option<ResultSlot> {
        let tabs = &mut self.query_editor_tabs;
        let Some(owner) = tabs
            .running_result
            .as_mut()
            .filter(|owner| owner.generation == generation)
        else {
            return Some(ResultSlot::Unbound);
        };
        if std::mem::replace(&mut owner.delivered, true) {
            return None;
        }
        let editor = owner.editor;
        (self.active_editor.owner == Some(editor) || tabs.parked.contains_key(&editor))
            .then_some(ResultSlot::Editor(editor))
    }
}

impl AppState {
    pub(crate) fn bind_query_result_delivery(&mut self, generation: u32) {
        let tabs = &mut self.query.query_editor_tabs;
        tabs.running_result = self.query.active_editor.owner.map(|editor| ResultDelivery {
            generation,
            editor,
            delivered: false,
        });
    }

    pub(crate) fn query_loading_for_editor(&self) -> bool {
        let tabs = &self.query.query_editor_tabs;
        self.query.query_loading.is_some_and(|generation| {
            tabs.running_result
                .as_ref()
                .filter(|owner| owner.generation == generation)
                .is_none_or(|owner| self.query.active_editor.owner == Some(owner.editor))
        })
    }

    pub(crate) fn query_result_delivery_slot(&mut self, generation: u32) -> Option<ResultSlot> {
        self.query.claim_result_delivery(generation)
    }

    pub(crate) fn editor_result_notice(&mut self, editor: u32, notice: &str) {
        if let Some((session, _)) = self.query.result_slot(ResultSlot::Editor(editor)) {
            session.notice = Some(notice.into());
        }
    }

    pub(crate) fn retained_query_result_mut(&mut self, id: u32) -> Option<&mut QueryResultTab> {
        self.retained_result_with_editor_grid(id)
            .map(|(tab, _)| tab)
    }

    pub(crate) fn retained_result_with_editor_grid(
        &mut self,
        id: u32,
    ) -> Option<(&mut QueryResultTab, Option<&mut crate::data_grid::DataGrid>)> {
        std::iter::once(&mut self.query.active_editor.results)
            .chain(
                self.query
                    .query_editor_tabs
                    .parked
                    .values_mut()
                    .map(|draft| &mut draft.results),
            )
            .find_map(|session| {
                let tab = session.tabs.iter_mut().find(|tab| tab.id == id)?;
                Some((
                    tab,
                    session
                        .grid
                        .as_mut()
                        .filter(|_| session.selected == Some(id)),
                ))
            })
    }

    pub(crate) fn dismiss_query_point_menus(&mut self) {
        self.close_query_document_context();
        self.query.query_history.row_menu = None;
        self.retire_toolbar_history_clear_header_menu();
        self.query.query_editor_tabs.tab_close_menu = None;
        self.query.query_favorite_menu.clear();
    }

    pub(crate) fn open_query_document_context(&mut self, point: rune::PointerPress) {
        self.dismiss_query_point_menus();
        self.set_query_snippet_menu_owner(None);
        self.query.query_editor_tabs.context_favorite = self.capture_query_context_favorite();
        self.query.query_editor_tabs.context_epoch =
            self.query.query_editor_tabs.context_epoch.wrapping_add(1);
        self.query.query_editor_tabs.context_point = Some(point);
        self.refresh_paste_in_menu();
    }

    pub(crate) fn close_query_document_context(&mut self) {
        self.query.query_editor_tabs.paste_in.dismiss_menu();
        self.query.query_editor_tabs.context_point = None;
        self.query.query_editor_tabs.context_favorite = None;
    }

    pub(crate) fn query_drafts_allow_sql_disconnect(&self) -> bool {
        self.tabs
            .tabs()
            .iter()
            .all(|tab| tab.kind != TabKind::Query || self.can_context_close_query_tab(tab.id))
    }

    pub(crate) fn can_context_close_query_tab(&self, id: u32) -> bool {
        self.active == Section::Workspace
            && self.connection.native_kv.is_none()
            && self.connection.connect_loading.is_none()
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
        if self.query.active_editor.owner == Some(id) {
            self.query.active_editor.sql.is_pristine_empty()
        } else {
            self.query
                .query_editor_tabs
                .parked
                .get(&id)
                .is_some_and(|draft| draft.sql.is_pristine_empty())
        }
    }

    pub(crate) fn sync_query_editor_to_selected_tab(&mut self) {
        let next = self.tabs.selected_query().map(|tab| tab.id);
        let previous = self.query.active_editor.owner;
        if next == previous {
            return;
        }

        self.cancel_query_editor_input();
        self.query.query_editor_tabs.execution_ask.clear();
        self.query.query_editor_tabs.execution_review.clear();
        self.query
            .query_editor_tabs
            .apply_pending_scroll(&self.query.active_editor);
        self.query.active_editor.results.dismiss_overlays();
        for tab in &mut self.query.active_editor.results.tabs {
            tab.dismiss_overlays();
        }
        let retain_previous = previous.filter(|id| {
            self.tabs
                .get(*id)
                .is_some_and(|tab| tab.kind == TabKind::Query)
        });
        let new_connection = next
            .filter(|id| !self.query.query_editor_tabs.parked.contains_key(id))
            .and_then(|_| self.query_editor_current_connection().map(str::to_owned));
        let released = self
            .query
            .switch_editor_draft(next, retain_previous, new_connection);
        self.release_result_resources(released);
    }

    pub(crate) fn discard_query_editor_tab(&mut self, tab: u32) {
        if self
            .query
            .query_editor_tabs
            .tab_close_menu
            .as_ref()
            .is_some_and(|menu| menu.id == tab)
        {
            self.query.query_editor_tabs.tab_close_menu = None;
        }
        self.query.query_editor_tabs.unsaved.saved.remove(&tab);
        if let Some(draft) = self.query.query_editor_tabs.parked.remove(&tab) {
            self.release_result_resources(draft.results.tabs);
        }
    }

    pub(crate) fn reset_query_editor_tabs(&mut self) {
        self.cancel_native_query_format();
        self.cancel_query_regex();
        self.cancel_regex_marks();
        self.query.active_editor.sql = SqlEditor::from_doc("");
        self.next_query_generation();
        self.query.query_loading = None;
        let old = std::mem::take(&mut self.query.query_editor_tabs);
        self.query.query_editor_tabs.next_result_id = old.next_result_id;
        self.query.query_editor_tabs.execution_ask.enabled = old.execution_ask.enabled;
        self.query.query_editor_tabs.paste_in.last_mode = old.paste_in.last_mode;
        let active = std::mem::take(&mut self.query.active_editor.results);
        self.query.active_editor.owner = None;
        self.query.active_editor.scroll = EditorScroll::default();
        self.query.active_editor.connection = None;
        self.query.active_editor.bind_param_edits.clear();
        self.release_result_resources(
            active.tabs.into_iter().chain(
                old.parked
                    .into_values()
                    .flat_map(|draft| draft.results.tabs),
            ),
        );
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
        self.cancel_paste_in();
        self.query.active_editor.results.export_dialog = None;
        if let Some(tab) = self.query.active_editor.results.selected_mut() {
            tab.chart.dismiss_overlays();
            tab.result_edits.dismiss();
        }
        self.cancel_native_query_format();
        self.cancel_query_regex();
        self.cancel_regex_marks();
        self.query.query_editor_tabs.snippets_menu = None;
        self.dismiss_query_point_menus();
        self.query.active_editor.sql.preedit("");
        self.query.active_editor.sql.dismiss_find();
        self.query.active_editor.sql.goto_lease = None;
        self.query.active_editor.sql.blur();
        self.query.query_editor_tabs.scroll_mount = None;
        self.query.query_editor_tabs.scroll_restore_pending = None;
        if self.query.active_editor.owner.is_some()
            && self.query.query_editor_tabs.pending_scroll.is_none()
        {
            self.query.query_editor_tabs.pending_scroll =
                Some(self.query.active_editor.scroll.get());
        }
    }

    pub(crate) fn query_snippet_menu_owner(&self) -> Option<u32> {
        self.query
            .query_editor_tabs
            .snippets_menu
            .filter(|owner| self.snippet_edit_owner() == Some(*owner))
    }

    pub(crate) fn snippet_edit_owner(&self) -> Option<u32> {
        if self.active != Section::Workspace
            || self.connection.native_kv.is_some()
            || self.query.query_loading.is_some()
            || self.native_query_selected()
            || self.query.active_editor.sql.composition().is_some()
        {
            return None;
        }
        let tab = self.tabs.selected_query()?;
        (self.query.active_editor.owner == Some(tab.id)).then_some(tab.id)
    }

    pub(crate) fn set_query_snippet_menu_owner(&mut self, owner: Option<u32>) {
        if owner.is_some() {
            self.dismiss_query_point_menus();
        }
        self.query.query_editor_tabs.snippets_menu = owner;
    }

    pub(crate) fn retire_invalid_query_snippet_menu(&mut self) -> bool {
        if self.query.query_editor_tabs.snippets_menu.is_some()
            && self.query_snippet_menu_owner().is_none()
        {
            self.query.query_editor_tabs.snippets_menu = None;
            return true;
        }
        false
    }

    pub(crate) fn query_editor_viewport(&self) -> Option<QueryEditorViewport> {
        let draft = &self.query.active_editor;
        Some(draft.viewport(draft.owner?))
    }

    pub(crate) fn restore_query_editor_scroll(&mut self, tx: &mut Tx) -> bool {
        let tabs = &mut self.query.query_editor_tabs;
        let draft = &self.query.active_editor;
        let mounted = draft
            .owner
            .filter(|_| self.active == Section::Workspace && self.connection.native_kv.is_none());
        if mounted == tabs.scroll_mount && tabs.scroll_restore_pending.is_none() {
            return false;
        }
        let Some(id) = mounted else {
            tabs.scroll_mount = None;
            tabs.scroll_restore_pending = None;
            return false;
        };
        if tabs.scroll_restore_pending != Some(id) {
            tabs.scroll_restore_pending = Some(id);
            tx.wake_after(std::time::Duration::from_millis(16));
            return false;
        }
        tabs.scroll_restore_pending = None;
        tabs.scroll_mount = Some(id);
        if tabs.pending_scroll.is_some() {
            tabs.apply_pending_scroll(draft);
            draft
                .viewport(id)
                .restore(tx, self.native_editor_soft_wrap_policy() == Some(true));
        }
        true
    }

    pub(crate) fn query_editor_current_connection(&self) -> Option<&str> {
        self.connection.desktop_connection.as_deref().or_else(|| {
            if self.connection.desktop_catalog.is_some() {
                return None;
            }
            self.workspace
                .session()
                .map(|session| session.connection_id.as_str())
        })
    }

    pub(crate) fn query_editor_matches_connection(&self) -> bool {
        self.query
            .active_editor
            .connection
            .as_deref()
            .is_none_or(|owner| self.query_editor_current_connection() == Some(owner))
    }

    pub(crate) fn query_tab_connection(&self, id: u32) -> Option<&str> {
        if self.query.active_editor.owner == Some(id) {
            self.query.active_editor.connection.as_deref()
        } else {
            self.query
                .query_editor_tabs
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
            && self.query.active_editor.sql.focused()
            && !self.query.active_editor.results.focused
            && self.connection.connect_loading.is_none()
            && self.snippet_edit_owner().is_some()
            && self.query_editor_matches_connection()
    }

    pub(crate) fn owns_results_rerun_shortcut(&self, tx: &Tx) -> bool {
        tx.focused() == Some("result-data-grid-scroll")
            && self.query.active_editor.results.focused
            && self.query.active_editor.results.selected.is_some()
            && self
                .query
                .active_editor
                .results
                .grid
                .as_ref()
                .is_some_and(|grid| grid.has_selection())
            && self.effective_result_view() == crate::types::ResultView::Table
            && self.connection.connect_loading.is_none()
            && self.snippet_edit_owner().is_some()
            && self.query_editor_matches_connection()
    }

    pub(crate) fn owns_query_document_shortcut(&self, tx: &Tx) -> bool {
        self.active == Section::Workspace
            && self.connection.native_kv.is_none()
            && crate::sql_editor::query_canvas_focused(tx)
            && self.query.active_editor.sql.focused()
            && self.query.active_editor.sql.composition().is_none()
            && !self.query.active_editor.results.focused
            && self.connection.connect_loading.is_none()
            && self.tabs.selected().is_some_and(|tab| {
                tab.kind == TabKind::Query && self.query.active_editor.owner == Some(tab.id)
            })
            && self.query_editor_matches_connection()
    }

    pub(crate) fn bind_query_editor_for_execution(&mut self) -> bool {
        if !self.query_editor_matches_connection() {
            self.query_action_notice("This query tab belongs to a different connection. Reopen that connection or start a new query.");
            return false;
        }
        if self.query.active_editor.owner.is_some() && self.query.active_editor.connection.is_none()
        {
            self.query.active_editor.connection =
                self.query_editor_current_connection().map(str::to_owned);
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
    fn current_connection_borrows_the_real_owner_and_keeps_the_existing_fallback_boundary() {
        let mut state = AppState::default();
        assert_eq!(state.query_editor_current_connection(), None);
        assert!(
            state.query_editor_matches_connection(),
            "unbound editor remains unbound"
        );
        state.workspace.connect("local").unwrap();
        let demo_id = state.workspace.session().unwrap().connection_id.as_str();
        assert!(std::ptr::eq(
            state.query_editor_current_connection().unwrap(),
            demo_id
        ));
        state.connection.desktop_catalog = Some(datazen_ui_api::Catalog {
            databases: Vec::new(),
        });
        assert_eq!(
            state.query_editor_current_connection(),
            None,
            "live catalog without a profile cannot borrow demo owner"
        );
        state.connection.desktop_connection = Some("native-profile".into());
        assert!(std::ptr::eq(
            state.query_editor_current_connection().unwrap(),
            state.connection.desktop_connection.as_deref().unwrap()
        ));
        let tab = state.open_query_tab("Draft").unwrap();
        assert_eq!(state.query_tab_connection(tab), Some("native-profile"));
        assert!(state.query_editor_matches_connection());
        state.connection.desktop_connection = Some("other".into());
        assert!(!state.query_editor_matches_connection());
        state.connection.desktop_connection = None;
        assert!(!state.query_editor_matches_connection());
        state.connection.desktop_connection = Some("native-profile".into());
        assert!(
            state.query_editor_matches_connection(),
            "same profile can return without rebasing the draft"
        );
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

#[cfg(test)]
mod owner_tests;
