use super::*;

#[cfg(unix)]
#[test]
fn fake_worker_sees_only_explicit_confirm_once_and_never_a_stale_scope() {
    use datazen_ui_api::{
        native_navigator_objects::Attachment, ColumnFilter, ColumnSort, ConnectionProfile,
        DesktopAdapter, TablePage, WorkspaceApi,
    };
    use std::{cell::RefCell, rc::Rc};

    struct Worker(Rc<RefCell<Vec<AdapterJob>>>);
    datazen_ui_api::default_desktop_ports!(Worker);

    impl datazen_ui_api::ports::ConnectionPort for Worker {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }

        fn native_navigator_objects_attachment(&self) -> Option<Attachment> {
            Some(Attachment {
                connection: "qa-current".into(),
                generation: 7,
                attachment_token: "a".repeat(64),
                engine: "sqlite".into(),
                quote_char: '"',
                default_database: Some("main".into()),
                object_kinds: vec![],
                object_databases: vec![],
                database_counts: false,
                relation_reads: true,
                batch_export: false,
                file_csv_import: false,
                server_status: false,
                process_list: false,
                terminate_process: false,
                privileges: false,
                grant_options: Vec::new(),
                revoke_table_privilege: false,
                drop_privilege_role: false,
                document_reads: false,
                document_writes: false,
            })
        }
    }

    impl datazen_ui_api::ports::TablePort for Worker {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            panic!("no database reads")
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            panic!("no database writes")
        }
    }

    impl DesktopAdapter for Worker {
        fn begin_job(&mut self, job: AdapterJob) -> bool {
            self.0.borrow_mut().push(job);
            true
        }
    }

    let jobs = Rc::new(RefCell::new(vec![]));
    let mut state = AppState::default();
    state.desktop = Box::new(Worker(jobs.clone()));
    state.workspace.connect("local").unwrap();
    state.desktop_connection = Some("qa-current".into());
    state.open_query_tab("Query").unwrap();
    state.select_query_sidebar(QuerySidebarPanel::History);
    state.sql.insert("synthetic draft, not SQL");
    state.sql.set_main_selection(12, 1);
    let selection = state.sql.selection().clone();
    jobs.borrow_mut().clear();

    // The real header menu is only a pointer-anchored review entry. It
    // neither submits work on open nor can use a stale owner/scope/epoch.
    let point = rune::PointerPress { x: 10.0, y: 20.0 };
    state.open_toolbar_history_clear_header_menu(point);
    let old_menu = state.toolbar_history_clear_header_menu().unwrap().0;
    assert!(crate::app::workspace_fallback_keys_blocked(&state));
    assert!(jobs.borrow().is_empty());
    state.query_history.scope = HistoryScope::All;
    state.select_toolbar_history_clear_header_menu(old_menu);
    assert!(jobs.borrow().is_empty());
    state.query_history.scope = HistoryScope::Current;
    state.open_toolbar_history_clear_header_menu(point);
    let menu_epoch = state.toolbar_history_clear_header_menu().unwrap().0;
    assert_ne!(menu_epoch, old_menu);
    state.dismiss_toolbar_history_clear_header_menu(old_menu);
    assert_eq!(state.toolbar_history_clear_header_menu().unwrap().0, menu_epoch);
    state.select_toolbar_history_clear_header_menu(menu_epoch);
    assert!(state.toolbar_history_clear_header_menu().is_none());
    assert_eq!(jobs.borrow().len(), 1);
    assert!(matches!(&jobs.borrow()[0], AdapterJob::ReviewToolbarHistoryClear {
        owner, scope: Scope::CurrentExactDb { database }
    } if owner.epoch != menu_epoch && database == "main"));
    let menu_review = state.toolbar_history_clear.epoch;
    state.deliver_toolbar_history_clear(menu_review, Ok(Outcome::Reviewed {
        count: 2,
        ticket: Some(Ticket::from_host_bytes([6; 16])),
    }));
    assert!(state.toolbar_history_clear_dialog().is_some());
    state.dismiss_toolbar_history_clear(menu_review, true);
    state.select_toolbar_history_clear_header_menu(menu_epoch);
    assert!(jobs.borrow().iter().all(|job| !matches!(job, AdapterJob::ConfirmToolbarHistoryClear { .. })));
    jobs.borrow_mut().clear();

    state.review_toolbar_history_clear();
    assert!(
        matches!(&jobs.borrow()[0], AdapterJob::ReviewToolbarHistoryClear {
            scope: Scope::CurrentExactDb { database }, ..
        } if database == "main")
    );
    let first = state.toolbar_history_clear.epoch;
    let reviewed = || {
        Ok(Outcome::Reviewed {
            count: 2,
            ticket: Some(Ticket::from_host_bytes([7; 16])),
        })
    };
    state.deliver_toolbar_history_clear(first, reviewed());
    assert!(state.toolbar_history_clear_dialog().is_some());
    state.dismiss_toolbar_history_clear(first, true);
    state.confirm_toolbar_history_clear(first);
    state.deliver_toolbar_history_clear(first, reviewed());
    assert!(state.toolbar_history_clear_dialog().is_none());
    assert_eq!(
        jobs.borrow()
            .iter()
            .filter(|job| matches!(job, AdapterJob::ConfirmToolbarHistoryClear { .. }))
            .count(),
        0
    );

    state.review_toolbar_history_clear();
    let second = state.toolbar_history_clear.epoch;
    state.deliver_toolbar_history_clear(second, reviewed());
    state.query_history.scope = HistoryScope::All;
    state.confirm_toolbar_history_clear(second);
    state.poll_toolbar_history_clear(0.0, &mut rune::Tx::default());
    assert!(state.toolbar_history_clear_dialog().is_none());
    assert_eq!(
        jobs.borrow()
            .iter()
            .filter(|job| matches!(job, AdapterJob::ConfirmToolbarHistoryClear { .. }))
            .count(),
        0
    );

    state.review_toolbar_history_clear();
    let retired = state.toolbar_history_clear.epoch;
    state.deliver_toolbar_history_clear(retired, reviewed());
    // Legacy close/reopen with the same owner must not resurrect a ticket.
    state.close_query_sidebar();
    state.select_query_sidebar(QuerySidebarPanel::History);
    state.deliver_toolbar_history_clear(retired, reviewed());
    state.confirm_toolbar_history_clear(retired);
    assert!(state.toolbar_history_clear_dialog().is_none());
    assert_eq!(jobs.borrow().iter().filter(|job| matches!(job,
            AdapterJob::CancelToolbarHistoryClear { owner, ticket: Some(_) } if owner.epoch == retired
        )).count(), 1);

    use crate::query_history_state::QueryLibraryDock::{Favorites, History};
    state.open_query_library_dock(Favorites);
    state.review_toolbar_history_clear();
    let retired_pending = state.toolbar_history_clear.epoch;
    state.close_query_library_dock(History);
    state.open_query_library_dock(History);
    state.deliver_toolbar_history_clear(retired_pending, reviewed());
    state.confirm_toolbar_history_clear(retired_pending);
    assert!(state.toolbar_history_clear_dialog().is_none());
    assert!(state.query_library_dock_is_open(Favorites));
    assert_eq!(jobs.borrow().iter().filter(|job| matches!(job,
            AdapterJob::CancelToolbarHistoryClear { owner, ticket: None } if owner.epoch == retired_pending
        )).count(), 1);
    assert_eq!(
        jobs.borrow()
            .iter()
            .filter(|job| matches!(job, AdapterJob::ConfirmToolbarHistoryClear { .. }))
            .count(),
        0
    );

    state.review_toolbar_history_clear();
    let third = state.toolbar_history_clear.epoch;
    state.deliver_toolbar_history_clear(third, Ok(Outcome::Committed { count: 2 }));
    state.deliver_toolbar_history_clear(third, Ok(Outcome::Canceled));
    assert_eq!(state.toolbar_history_clear_awaiting_review(), Some(third));
    state.deliver_toolbar_history_clear(third, reviewed());
    state.deliver_toolbar_history_clear(third, Err(Error::Stale));
    state.dismiss_toolbar_history_clear(first, true);
    state.confirm_toolbar_history_clear(second);
    assert_eq!(
        state
            .toolbar_history_clear_dialog()
            .map(|(epoch, _, count)| (epoch, count)),
        Some((third, 2))
    );
    state.confirm_toolbar_history_clear(third);
    state.deliver_toolbar_history_clear(third, reviewed());
    state.deliver_toolbar_history_clear(third, Ok(Outcome::Canceled));
    state.confirm_toolbar_history_clear(third);
    state.dismiss_toolbar_history_clear(third, true);
    state.close_query_library_dock(History);
    assert!(state.query_library_dock_is_open(Favorites));
    assert!(!jobs.borrow().iter().any(|job| matches!(job,
        AdapterJob::CancelToolbarHistoryClear { owner, .. } if owner.epoch == third
    )));
    assert_eq!(
        jobs.borrow()
            .iter()
            .filter(|job| matches!(job, AdapterJob::ConfirmToolbarHistoryClear { .. }))
            .count(),
        1
    );
    assert!(matches!(
        state
            .toolbar_history_clear
            .pending
            .as_ref()
            .map(|p| &p.phase),
        Some(Phase::Committing)
    ));
    assert_eq!(state.sql.doc(), "synthetic draft, not SQL");
    assert_eq!(state.sql.selection(), &selection);
}

#[test]
fn zero_or_missing_ticket_never_produces_a_confirmable_review() {
    let ticket = Ticket::from_host_bytes([7; 16]);
    assert!(ticket_for_review(0, Some(ticket.clone())).is_none());
    assert!(ticket_for_review(5, None).is_none());
    assert_eq!(
        ticket_for_review(5, Some(ticket)).map(|(count, _)| count),
        Some(5)
    );
    assert!(!safe_database(" main "));
    assert!(!safe_database("/private/file.sqlite"));
    assert!(safe_database("main"));
}
