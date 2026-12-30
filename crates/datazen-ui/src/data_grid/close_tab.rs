//! Narrow keyboard close eligibility for an ordinary Data sheet.
//! The close target is the tab, never the data displayed within it.
use crate::AppState;
use rune::Tx;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Lease(u32, u32, u32); // tab, session, read generation

pub(super) fn current(state: &AppState) -> Option<Lease> {
    let (tab, session, generation) = state.table_page_size_control_owner()?;
    if state.er_schema.is_some()
        || state.table_loading.is_some()
        || state.commit_loading.is_some()
        || state.table_next_probe.is_some()
        // Refuse inconsistent or transitional grid editability.
        || state.grid.is_editable() != state.grid.read_only_reason().is_none()
    {
        return None;
    }
    Some(Lease(tab, session, generation))
}

pub(super) fn focus_from_cell(state: &mut AppState, lease: Lease, row: u32, raw: u32, tx: &mut Tx) {
    if current(state) == Some(lease)
        && state.grid.has_loaded_cell(row, raw)
        && state.grid.displayed_index(raw).is_some()
    {
        state.grid.close_focus = Some(lease);
        tx.focus("data-grid-scroll", false);
    }
}

fn eligible_without_focus(state: &AppState) -> Option<Lease> {
    let lease = current(state)?;
    if state.grid.has_unfinished_interaction()
        || state.edit_preview.blocks_session_close()
        // The legacy fallback can keep drafts from a previous read or tab.
        // It lacks native tab identity; decline rather than guess ownership.
        || (state.grid.is_editable() && state.workspace.has_staged_cells())
        || state.table_page_size_picker.is_some()
        || state.table_freeze.has_popup()
        || state.table_field_filter.has_popup()
        || super::detail::is_open(state)
        || super::filter_sql::panel_open(state)
        || state.grid.filter_picker.is_some()
        || state.grid.filter_sql_menu.is_some()
        || !state.filter_editor.text.is_empty()
    {
        return None;
    }
    Some(lease)
}

/// Data-local capability only: a hint must say the shortcut applies *when
/// the grid is focused*. Rendering cannot establish actual Rune focus, and
/// the caller still owns shell modal/menu/IME precedence.
pub(super) fn can_hint_when_focused(state: &AppState) -> bool {
    if eligible_without_focus(state).is_none() {
        return false;
    }
    let grid = &state.grid;
    super::view::empty_table_close_focus_key(state).is_some()
        || (0..grid.displayed_count())
            .filter_map(|display| grid.displayed_raw(display))
            .any(|raw| (0..grid.rows).any(|row| grid.has_loaded_cell(row, raw)))
}

fn target(state: &AppState, focus: Option<&str>) -> Option<u32> {
    let lease = eligible_without_focus(state)?;
    let owns_focus = match focus {
        Some("data-grid-scroll") => state.grid.close_focus == Some(lease),
        Some(key) => super::view::empty_table_close_focus_key(state).as_deref() == Some(key),
        None => false,
    };
    owns_focus.then_some(lease.0)
}

// Shell shortcuts must also honor global modal/menu/IME precedence.
pub(crate) fn clean_focused_table_close_target(state: &AppState, tx: &Tx) -> Option<u32> {
    target(state, tx.focused())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Section, TableView};
    use datazen_ui_api::{
        AdapterDelivery, AdapterJob, Catalog, ColumnFilter, ColumnSort, ConnectionProfile,
        DatabaseNode, DesktopAdapter, SchemaNode, TabKind, TablePage, WorkspaceApi,
    };

    struct QueuedRead;
    datazen_ui_api::default_desktop_ports!(QueuedRead);

    impl datazen_ui_api::ports::ConnectionPort for QueuedRead {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
    }

    impl datazen_ui_api::ports::TablePort for QueuedRead {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("fallback must not be used")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("no mutations")
        }
    }

    impl DesktopAdapter for QueuedRead {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            matches!(job, AdapterJob::ReadTable { .. })
        }
    }

    fn loaded_page(read_only: Option<&str>, total_rows: u32, rows: Vec<Vec<String>>) -> AppState {
        let mut state = AppState::default();
        state.desktop = Box::new(QueuedRead);
        state.desktop_connection = Some("fixture".into());
        state.navigator_value_search_session_generation = Some(7);
        state.desktop_catalog = Some(Catalog {
            databases: vec![DatabaseNode {
                name: "db".into(),
                schemas: vec![SchemaNode {
                    name: "schema".into(),
                    tables: vec!["a".into(), "b".into()],
                    views: vec![],
                }],
            }],
        });
        state.tabs.open(TabKind::Table, "a").unwrap();
        state.active = Section::Workspace;
        state.table_view = TableView::Data;
        let page_size = state.effective_table_page_size("a");
        assert!(state.show_table("a"));
        assert_eq!(current(&state), None);
        deliver_page(&mut state, page_size, total_rows, rows, read_only);
        state
    }

    fn deliver_page(
        state: &mut AppState,
        page_size: u32,
        total_rows: u32,
        rows: Vec<Vec<String>>,
        read_only: Option<&str>,
    ) {
        state.deliver_host_job(AdapterDelivery::TablePage {
            generation: state.read_generation,
            page: Ok(TablePage {
                table: "a".into(),
                columns: vec!["name".into()],
                rows,
                page: 0,
                page_size,
                total_rows,
                sort: None,
                filter: None,
                primary_key: vec![],
                read_only: read_only.map(str::to_owned),
            }),
        });
    }

    fn loaded_with_read_only(read_only: Option<&str>) -> AppState {
        loaded_page(read_only, 1, vec![vec!["original".into()]])
    }

    #[test]
    fn hint_requires_clean_landing_but_does_not_claim_focus() {
        let mut loaded = loaded_with_read_only(None);
        assert!(can_hint_when_focused(&loaded));
        assert_eq!(target(&loaded, None), None);
        assert_eq!(target(&loaded, Some("data-grid-scroll")), None);
        loaded.grid.begin_edit();
        assert!(!can_hint_when_focused(&loaded));
        loaded.grid.commit_edit();
        assert!(!can_hint_when_focused(&loaded));

        let empty = loaded_page(Some("read-only profile"), 0, vec![]);
        assert!(can_hint_when_focused(&empty));
        assert_eq!(target(&empty, None), None);
        let incomplete = loaded_page(Some("read-only profile"), 1, vec![]);
        assert!(!can_hint_when_focused(&incomplete));
        let no_materialized_cell = loaded_page(Some("read-only profile"), 1, vec![vec![]]);
        assert!(!can_hint_when_focused(&no_materialized_cell));
    }

    #[test]
    fn exact_empty_table_accepts_only_its_live_focus_key() {
        for read_only in [None, Some("read-only profile")] {
            let mut state = loaded_page(read_only, 0, vec![]);
            let lease = current(&state).unwrap();
            let focus_key = super::super::view::empty_table_close_focus_key(&state).unwrap();
            assert_eq!(target(&state, Some(focus_key.as_str())), Some(lease.0));
            for focus in [
                None,
                Some("data-grid-scroll"),
                Some("data-grid-empty-close-focus"),
                Some("filter-input"),
            ] {
                assert_eq!(target(&state, focus), None);
            }
            state.filter_editor.text = "unfinished filter".into();
            assert_eq!(target(&state, Some(focus_key.as_str())), None);
            state.filter_editor.text.clear();
            state.table_loading = Some(lease.2);
            assert_eq!(target(&state, Some(focus_key.as_str())), None);
            state.table_loading = None;
            state.navigator_value_search_session_generation = Some(lease.1 + 1);
            assert_eq!(target(&state, Some(focus_key.as_str())), None);

            let nonempty = loaded_with_read_only(read_only);
            assert_eq!(target(&nonempty, Some(focus_key.as_str())), None);
            let incomplete = loaded_page(read_only, 2, vec![]);
            assert_eq!(target(&incomplete, Some(focus_key.as_str())), None);
        }
    }

    fn loaded() -> AppState {
        loaded_with_read_only(Some("read-only profile"))
    }

    #[test]
    fn page_size_change_cannot_discard_active_or_staged_edits() {
        let mut state = loaded_with_read_only(None);
        let (tab, session, read) = state.table_page_size_control_owner().unwrap();
        let original_size = state.grid.page_size();
        let new_size = if original_size == 100 { 50 } else { 100 };
        assert!(state.table_page_size_editable());
        state.grid.begin_edit();
        state.grid.editor.text = "retained draft".into();
        assert!(!state.table_page_size_editable());
        state.choose_table_page_size(tab, session, read, new_size);
        assert!(state.grid.is_editing());
        state.grid.commit_edit();
        assert_eq!(state.grid.dirty_cells(), 1);
        assert!(!state.table_page_size_editable());
        state.choose_table_page_size(tab, session, read, new_size);
        assert_eq!(state.grid.staged_edits()[0].2, "retained draft");
        assert_eq!(state.effective_table_page_size("a"), original_size);
        assert_eq!(state.read_generation, read);

        state.rollback_staged_edits();
        deliver_page(
            &mut state,
            original_size,
            1,
            vec![vec!["original".into()]],
            None,
        );
        assert!(state.grid.staged_edits().is_empty());
        assert!(state.table_page_size_editable());
        state.choose_table_page_size(tab, session, read, new_size);
        assert_eq!(state.effective_table_page_size("a"), original_size);
        let (tab, session, fresh) = state.table_page_size_control_owner().unwrap();
        assert_ne!(fresh, read);
        state.choose_table_page_size(tab, session, fresh, new_size);
        assert_eq!(state.effective_table_page_size("a"), new_size);
    }

    #[test]
    fn editable_close_requires_both_staging_layers_clean() {
        let mut state = loaded_with_read_only(None);
        let lease = current(&state).unwrap();
        state.grid.close_focus = Some(lease);
        let focus = Some("data-grid-scroll");
        assert_eq!(target(&state, focus), Some(lease.0));
        state.commit_loading = Some(lease.2);
        assert_eq!(target(&state, focus), None);
        state.commit_loading = None;

        // The fallback store can retain a draft after the grid resets/reloads.
        state.workspace.connect("local").unwrap();
        let page = state
            .workspace
            .open_table("customers", 0, 25, None, None)
            .unwrap();
        state
            .workspace
            .stage_cell(0, "name", page.rows[0][1].clone())
            .unwrap();
        assert_eq!(state.grid.dirty_cells(), 0);
        assert_eq!(target(&state, focus), None);
        state.workspace.rollback_staged();
        assert_eq!(target(&state, focus), Some(lease.0));

        state.grid.begin_edit();
        assert_eq!(target(&state, focus), None);
        state.grid.commit_edit(); // even an edit staged back to the original
        assert_eq!(state.grid.dirty_cells(), 0);
        assert_eq!(state.grid.staged_edits().len(), 1);
        assert_eq!(target(&state, focus), None);
    }

    #[test]
    fn requires_exact_grid_focus_owner_and_session() {
        let mut state = loaded();
        let lease = current(&state).unwrap();
        assert_eq!(target(&state, Some("data-grid-scroll")), None);
        state.grid.close_focus = Some(lease);
        assert_eq!(target(&state, Some("data-grid-scroll")), Some(lease.0));
        for focus in [
            None,
            Some("filter-input"),
            Some("detail-panel-value"),
            Some("result-data-grid-scroll"),
        ] {
            assert_eq!(target(&state, focus), None);
        }
        state.navigator_value_search_session_generation = Some(8);
        assert_eq!(target(&state, Some("data-grid-scroll")), None);
        state.navigator_value_search_session_generation = Some(7);
        state.tabs.open(TabKind::Table, "b").unwrap();
        assert_eq!(target(&state, Some("data-grid-scroll")), None);
    }

    #[test]
    fn preserves_staged_original_values_and_filter_work() {
        let mut state = loaded();
        let lease = current(&state).unwrap();
        state.grid.close_focus = Some(lease);
        state.filter_editor.text = "incomplete filter".into();
        assert_eq!(target(&state, Some("data-grid-scroll")), None);
        state.filter_editor.text.clear();
        state.table_page_size_picker = Some((lease.0, lease.1, lease.2));
        assert_eq!(target(&state, Some("data-grid-scroll")), None);
        state.table_page_size_picker = None;
        state.grid.set_editable(true);
        state.grid.begin_edit();
        state.grid.commit_edit();
        state.grid.set_editable(false);
        assert_eq!(state.grid.dirty_cells(), 0);
        assert_eq!(state.grid.staged_edits().len(), 1);
        assert_eq!(target(&state, Some("data-grid-scroll")), None);
    }
}
