use super::*;
use datazen_ui_api::{ColumnFilter, ColumnSort, ConnectionProfile, TablePage, WorkspaceApi};

#[test]
fn delayed_dismiss_cannot_take_the_new_menu_and_wrong_route_is_retired() {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    state.desktop_connection = Some("fixture".into());
    state.open_query_tab("Query").unwrap();
    state.select_query_sidebar(QuerySidebarPanel::Favorites);
    let make = || {
        Rc::new(Request {
            owner: state.query_editor_viewport().unwrap(),
            connection: "fixture".into(),
            favorite: FavoriteRow::Legacy(FavoriteSpec {
                id: "one".into(),
                title: "Saved".into(),
                connection: "fixture".into(),
                sql: "SELECT 1".into(),
            }),
            point: PointerPress { x: 10.0, y: 20.0 },
        })
    };
    let first = make();
    let second = make();
    state.query_favorite_menu.current = Some(second.clone());
    dismiss(&mut state, &first);
    assert!(state.query_favorite_menu.matches(&second));
    assert!(state.query_favorite_menu.restore.is_none());
    assert!(active(&state));
    state.close_query_sidebar();
    assert!(!active(&state));
    assert!(state.query_favorite_menu.current.is_none());
    assert!(state.query_favorite_menu.restore.is_none());
    assert!(!poll(&mut state, &mut Tx::default()));

    // Leaving the workspace without closing the dock still needs the
    // polling fallback to retire a menu from the previous route.
    state.select_query_sidebar(QuerySidebarPanel::Favorites);
    state.query_favorite_menu.current = Some(second.clone());
    assert!(active(&state));
    state.active = crate::types::Section::Settings;
    assert!(!active(&state));
    assert!(poll(&mut state, &mut Tx::default()));
    assert!(!state.query_favorite_menu.matches(&second));
    assert!(state.query_favorite_menu.restore.is_none());
}

struct Probe {
    owner: Rc<std::cell::RefCell<Option<ToolbarFavoritesOwner>>>,
    jobs: Rc<std::cell::RefCell<Vec<u64>>>,
}

datazen_ui_api::default_desktop_ports!(Probe, except SqlWorkspacePort);

impl datazen_ui_api::ports::ConnectionPort for Probe {
    fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
        panic!("favorites probe unexpectedly listed connections")
    }
}

impl datazen_ui_api::ports::SqlWorkspacePort for Probe {
    fn supports_native_toolbar_favorites(&self) -> bool {
        true
    }

    fn native_toolbar_favorites_owner(&self) -> Option<ToolbarFavoritesOwner> {
        self.owner.borrow().clone()
    }

    fn favorites(&self) -> Result<Vec<FavoriteSpec>, String> {
        panic!("scoped UI must not call the legacy Favorites list")
    }
}

impl datazen_ui_api::ports::TablePort for Probe {
    fn read_table_page(
        &mut self,
        _: &str,
        _: u32,
        _: u32,
        _: Option<&ColumnSort>,
        _: Option<&ColumnFilter>,
    ) -> Result<TablePage, String> {
        panic!("favorites probe unexpectedly read a table")
    }

    fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
        panic!("favorites probe unexpectedly committed cells")
    }
}

impl datazen_ui_api::DesktopAdapter for Probe {
    fn begin_job(&mut self, job: AdapterJob) -> bool {
        if let AdapterJob::ReadToolbarFavorites { generation, owner } = job {
            assert!(self.owner.borrow().as_ref() == Some(&owner));
            self.jobs.borrow_mut().push(generation);
            return true;
        }
        false
    }
}

#[test]
fn scoped_rows_fail_closed_on_owner_or_generation_change_without_touching_history() {
    let mut state = AppState::default();
    state.workspace.connect("local").unwrap();
    state.desktop_connection = Some("fixture".into());
    state.active = crate::types::Section::Workspace;
    state.open_query_tab("Query").unwrap();
    let owner = ToolbarFavoritesOwner {
        connection_id: "fixture".into(),
        session_generation: 11,
        attachment_token: "synthetic-admission".into(),
    };
    let holder = Rc::new(std::cell::RefCell::new(Some(owner.clone())));
    let jobs = Rc::new(std::cell::RefCell::new(Vec::new()));
    state.desktop = Box::new(Probe {
        owner: holder.clone(),
        jobs: jobs.clone(),
    });
    use crate::query_history_state::QueryLibraryDock::*;
    state.open_query_library_dock(Favorites);
    let mut tx = Tx::default();
    assert!(poll(&mut state, &mut tx));
    assert!(matches!(rows(&state), Rows::Pending));
    assert!(!poll(&mut state, &mut tx));
    assert_eq!(jobs.borrow().len(), 1);
    let first = jobs.borrow()[0];
    let response = ToolbarFavoritesSnapshot {
        owner,
        root_instance: [7; 32],
        rows: vec![datazen_ui_api::ToolbarFavoriteRow {
            favorite: FavoriteSpec {
                id: "one".into(),
                title: "Saved".into(),
                connection: "fixture".into(),
                sql: "SELECT 1".into(),
            },
            artifact: [8; 32],
            version: [9; 32],
        }],
    };
    deliver(&mut state, first, Ok(response.clone()));
    // The actual render iterator carries the original typed DTO and only the
    // immutable scoped identity for later callbacks, not a second SQL string.
    {
        let authoritative = &snapshot(&state).unwrap().rows[0].favorite;
        let mut entries = rows(&state).entries();
        let (spec, handle) = entries.next().expect("the scoped row");
        assert!(matches!(spec, Cow::Borrowed(row) if std::ptr::eq(row, authoritative)));
        assert!(
            matches!(handle, FavoriteRow::Scoped { generation, root, artifact, version }
            if generation == first && root == [7; 32] && artifact == [8; 32] && version == [9; 32])
        );
        assert!(entries.next().is_none());
    }
    let row = FavoriteRow::Scoped {
        generation: first,
        root: [7; 32],
        artifact: [8; 32],
        version: [9; 32],
    };
    assert!(row.saved(&state).is_some());

    state.open_query_library_dock(History);
    assert!(
        row.saved(&state).is_some(),
        "independent History must not rebase Favorites"
    );
    manual_refresh(&mut state);
    assert!(state.query_library_dock_is_open(History));
    assert!(row.saved(&state).is_none());
    deliver(&mut state, first, Ok(response.clone()));
    assert!(matches!(rows(&state), Rows::Pending));
    let second = jobs.borrow()[1];
    deliver(&mut state, second, Err(ToolbarFavoritesError::RootChanged));
    assert!(matches!(rows(&state), Rows::Unavailable));

    *holder.borrow_mut() = None;
    assert!(poll(&mut state, &mut tx));
    assert!(matches!(rows(&state), Rows::Unavailable));
    *holder.borrow_mut() = Some(response.owner.clone());
    assert!(poll(&mut state, &mut tx));
    let third = jobs.borrow()[2];
    state.close_query_library_dock(Favorites);
    state.open_query_library_dock(Favorites);
    deliver(&mut state, third, Ok(response.clone()));
    assert!(matches!(rows(&state), Rows::Pending));
    assert!(row.saved(&state).is_none());
    assert!(state.query_library_dock_is_open(History));

    // The navigator search owns a fresh read, independent of the editor dock.
    state.open_sql_search();
    let library_generation = *jobs.borrow().last().unwrap();
    assert_ne!(third, library_generation);
    deliver(&mut state, third, Ok(response.clone()));
    assert!(matches!(rows(&state), Rows::Pending));
    deliver(&mut state, library_generation, Ok(response));
    let library_row = FavoriteRow::Scoped {
        generation: library_generation,
        root: [7; 32],
        artifact: [8; 32],
        version: [9; 32],
    };
    assert_eq!(library_row.saved(&state).unwrap().title, "Saved");
    assert!(row.saved(&state).is_none());
    *holder.borrow_mut() = None;
    assert!(library_row.saved(&state).is_none());
}

#[test]
fn legacy_entries_keep_the_original_full_identity_and_owned_row() {
    let original = FavoriteSpec {
        id: "legacy".into(),
        title: "Saved".into(),
        connection: "legacy-profile".into(),
        sql: "SELECT 'unchanged'".into(),
    };
    let mut entries = Rows::Legacy(vec![original.clone()]).entries();
    let (spec, handle) = entries.next().unwrap();
    assert!(matches!(spec, Cow::Owned(row) if row == original));
    assert!(matches!(handle, FavoriteRow::Legacy(row) if row == original));
    assert!(entries.next().is_none());
}
