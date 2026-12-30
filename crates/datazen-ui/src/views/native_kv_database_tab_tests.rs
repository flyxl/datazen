use super::*;
use datazen_ui_api::native_kv::KvPage;

fn page(db: u32) -> Result<KvReply, String> {
    Ok(KvReply::Page(KvPage {
        cursor: 0,
        create_typed_keys: false,
        keys: vec![],
        truncated: false,
        writable: true,
        db_index: db,
        databases: vec![0, 2],
        cluster: false,
    }))
}

fn connected() -> KvWorkbench {
    let mut vm = KvWorkbench::new("owner".into(), 4);
    let scan = vm.next_page().unwrap();
    let overview = vm.receive(scan, page(0)).unwrap();
    vm.receive(overview, Ok(KvReply::Tool("owned overview".into())));
    vm
}

#[test]
fn writable_bootstrap_gets_one_exact_first_attach_scan_without_losing_jump() {
    let mut vm = connected();
    assert!(vm.pane.started && !vm.pane.scoped_scan_accepted);
    assert!(!vm.pane.create_typed_keys);
    vm.filter = TextEdit::new("unapplied draft");
    vm.keys.push(KvKey {
        key: "stale bootstrap".into(),
        key_type: "string".into(),
        ttl: -1,
    });
    vm.seen.insert("stale bootstrap".into());

    let scan = vm
        .activate_database(0, true)
        .expect("exact scan despite exhausted bootstrap");
    assert_eq!(scan.db_index, Some(0));
    assert!(matches!(scan.kind, KvReadKind::Scan { cursor: 0, .. }));
    assert!(vm.activate_database(0, true).is_none());
    assert_eq!(vm.keys[0].key, "stale bootstrap");
    assert!(!vm.pane.create_typed_keys);

    // Overview Big Keys / Recent uses select() after activating the tab.
    let mut jump = vm.select("jumped key".into());
    jump.kind = KvReadKind::OverviewDetail {
        key: "jumped key".into(),
    };
    let response = Ok(KvReply::Page(KvPage {
        cursor: 3,
        create_typed_keys: true,
        keys: vec![KvKey {
            key: "new first page".into(),
            key_type: "hash".into(),
            ttl: -1,
        }],
        truncated: false,
        writable: true,
        db_index: 0,
        databases: vec![0, 2],
        cluster: false,
    }));
    vm.receive(scan, response);
    assert!(vm.pane.scoped_scan_accepted && vm.pane.create_typed_keys);
    assert_eq!(
        vm.keys.iter().map(|k| k.key.as_str()).collect::<Vec<_>>(),
        vec!["new first page"]
    );
    assert_eq!(vm.cursor, 3);
    assert_eq!(vm.selected.as_deref(), Some("jumped key"));
    assert_eq!(vm.detail_request, Some(jump.request_id));
    assert_eq!(vm.filter.text, "unapplied draft");
    assert!(vm.activate_database(0, true).is_none());
    assert_eq!(vm.cursor, 3);
}

#[test]
fn first_attach_has_no_implicit_retry_on_negative_or_malformed_response() {
    for outcome in [page(0), page(2), Err("denied".into())] {
        let mut vm = connected();
        let request = vm.activate_database(0, true).unwrap();
        vm.receive(request, outcome);
        assert!(!vm.pane.create_typed_keys);
        assert!(vm.pane.first_attach_scan.is_none());
        assert!(vm.activate_database(0, true).is_none());
    }
    let mut vm = connected();
    vm.writable = false;
    assert!(vm.activate_database(0, true).is_none());
}

#[test]
fn resumed_live_lease_reads_first_open_panel_and_rejects_old_read() {
    let mut vm = connected();
    vm.activate_database(2, true);
    vm.activate_database(0, true);
    let old_read = vm.select("coincident-key".into());
    let ids: Vec<_> = vm.database_tabs.iter().map(|tab| tab.id.clone()).collect();
    vm.suspend_connection();
    let fresh = vm.resume_connection().expect("fresh SCAN on first DB");
    assert_eq!(fresh.db_index, Some(2));
    assert_eq!(fresh.session_generation, old_read.session_generation);
    assert!(fresh.request_id > old_read.request_id);
    assert_eq!(
        ids,
        vm.database_tabs
            .iter()
            .map(|tab| tab.id.clone())
            .collect::<Vec<_>>()
    );
    vm.receive(old_read, Err("late DB0 detail".into()));
    assert!(vm.detail_error.is_none());
    assert!(vm.parked[&0].detail_error.is_none());
    assert!(vm.parked[&0].selected.is_none());
}

#[test]
fn database_tabs_deduplicate_and_restore_each_live_pane_before_closing() {
    let mut vm = connected();
    assert!(vm.database_tabs.is_empty());
    let first_scoped = vm
        .activate_database(0, true)
        .expect("first attached DB0 scan");
    vm.receive(first_scoped, page(0));
    let db0 = vm.database_tabs[0].id.clone();
    let read = vm.select("db0-key".into());
    vm.receive(read, Err("owned DB0 detail error".into()));
    vm.begin_edit(EditMode::String, "original".into());
    vm.tools.change_section(tools::Section::Console);
    vm.tools.output = "DB0 console".into();

    let db2_read = vm.activate_database(2, true).unwrap();
    assert_eq!(db2_read.db_index, Some(2));
    assert!(vm.selected.is_none());
    assert!(vm.tools.output.is_empty());
    vm.receive(db2_read, page(2));
    vm.tools.output = "DB2 console".into();
    let db2 = vm.database_tabs[1].id.clone();

    assert!(vm.activate_database(0, true).is_none());
    assert_eq!(vm.database_tabs.len(), 2);
    assert_eq!(vm.database_tabs[0].id, db0);
    assert_eq!(vm.selected.as_deref(), Some("db0-key"));
    assert_eq!(vm.detail_error.as_deref(), Some("owned DB0 detail error"));
    assert!(vm.draft.is_some());
    assert_eq!(vm.tools.output, "DB0 console");
    vm.draft.as_mut().unwrap().value.text = "dirty".into();
    assert!(vm.close_database_tab(&db0).is_none());
    assert_eq!(vm.database_tabs.len(), 2);
    vm.draft.as_mut().unwrap().value.text = "original".into();

    assert!(vm.close_database_tab(&db0).is_none());
    assert_eq!(vm.database_tabs[0].id, db2);
    assert_eq!(vm.db_index, Some(2));
    assert_eq!(vm.tools.output, "DB2 console");
    let overview = vm
        .close_database_tab(&db2)
        .expect("last close returns to Overview");
    assert_eq!(overview.kind, KvReadKind::Tool(KvTool::Overview));
    assert_eq!(vm.tab_owner(), ("owner", 4));
    assert!(vm.database_tabs.is_empty());
}

#[test]
fn inactive_close_reopen_and_connection_owner_reject_stale_delivery() {
    let mut vm = connected();
    vm.activate_database(0, true);
    let db0 = vm.database_tabs[0].id.clone();
    let stale = vm.select("same-key".into());
    let scan = vm.activate_database(2, true).unwrap();
    vm.receive(scan, page(2));
    vm.close_database_tab(&db0);
    assert_eq!(vm.db_index, Some(2));
    let new_scan = vm.activate_database(0, true).unwrap();
    vm.receive(new_scan, page(0));
    let fresh = vm.select("same-key".into());
    assert_ne!(vm.database_tabs[1].id, db0);
    assert!(stale.request_id < fresh.request_id);
    vm.receive(stale, Err("closed pane".into()));
    let mut wrong = fresh.clone();
    wrong.connection_id = "other".into();
    vm.receive(wrong, Err("wrong connection".into()));
    let mut wrong = fresh.clone();
    wrong.session_generation += 1;
    vm.receive(wrong, Err("wrong generation".into()));
    assert_eq!(vm.detail_request, Some(fresh.request_id));
    assert!(vm.detail_error.is_none());
    vm.receive(fresh, Err("fresh pane".into()));
    assert_eq!(vm.detail_error.as_deref(), Some("fresh pane"));

    vm.set_overview_visible(true);
    assert!(vm.database_tabs().all(|(_, _, selected)| !selected));
    let reopened = KvWorkbench::new("owner".into(), 5);
    assert!(reopened.database_tabs.is_empty());
    assert!(reopened.parked.is_empty());
}

#[test]
fn picker_token_is_invalid_after_overview_or_same_database_reopen() {
    let mut vm = connected();
    vm.writable = false;
    vm.activate_database(0, true);
    vm.tools.open = true;
    let first = vm.database_tool_route().unwrap();
    vm.set_overview_visible(true);
    assert!(vm.database_tool_route().is_none());
    vm.activate_database(0, true);
    let returned = vm.database_tool_route().unwrap();
    assert_eq!(first.pane_id, returned.pane_id);
    assert_ne!(first, returned);

    let id = vm.database_tabs[0].id.clone();
    vm.close_database_tab(&id);
    assert!(vm.database_tool_route().is_none());
    vm.activate_database(0, true);
    let reopened = vm.database_tool_route().unwrap();
    assert_eq!(first.generation, reopened.generation);
    assert_ne!(first.pane_id, reopened.pane_id);
    assert_ne!(returned, reopened);
    assert!(!vm.writable);
}

#[test]
fn only_newest_picker_is_consumed_once_even_before_a_path_is_chosen() {
    let mut vm = connected();
    vm.activate_database(0, true);
    vm.tools.open = true;
    let first = vm.open_database_picker(DatabasePickerKind::Export).unwrap();
    let second = vm.open_database_picker(DatabasePickerKind::Import).unwrap();
    assert_eq!(first.route, second.route);
    assert!(first.token < second.token);
    assert!(!vm.take_database_picker(&first, DatabasePickerKind::Export));
    assert_eq!(vm.pending_picker.as_ref(), Some(&second));
    // This is the same consume step used on both success and cancellation.
    assert!(vm.take_database_picker(&second, DatabasePickerKind::Import));
    assert!(!vm.take_database_picker(&second, DatabasePickerKind::Import));

    let last = vm.open_database_picker(DatabasePickerKind::Export).unwrap();
    vm.retire_database_picker(); // Workspace hide also uses this transition.
    assert!(!vm.take_database_picker(&last, DatabasePickerKind::Export));
    let last = vm.open_database_picker(DatabasePickerKind::Import).unwrap();
    vm.writable = false;
    assert!(!vm.take_database_picker(&last, DatabasePickerKind::Import));
    assert!(vm.pending_picker.is_none());
    assert!(vm
        .open_database_picker(DatabasePickerKind::Import)
        .is_none());
}

#[test]
fn parked_scan_and_detail_finish_only_in_their_own_pane() {
    let mut vm = connected();
    let scan = vm.activate_database(0, true).unwrap();
    let read = vm.select("same-key".into());
    let foreground = vm.activate_database(2, true).unwrap();
    vm.receive(foreground, page(2));
    let selected = vm.select("same-key".into());

    let Ok(KvReply::Page(mut delayed)) = page(0) else {
        unreachable!()
    };
    delayed.writable = false;
    delayed.databases = vec![0];
    delayed.cluster = true;
    delayed.cursor = 17;
    assert!(vm.receive(scan, Ok(KvReply::Page(delayed))).is_none());
    assert!(vm.receive(read, Err("background".into())).is_none());

    assert!(vm.writable && !vm.cluster);
    assert_eq!(vm.databases, [0, 2]);
    assert_eq!(vm.cursor, 0);
    assert_eq!(vm.detail_request, Some(selected.request_id));
    assert_eq!(vm.detail_error, None);
    assert!(vm.activate_database(0, true).is_none());
    assert_eq!(vm.cursor, 17);
    assert_eq!(vm.detail_error.as_deref(), Some("background"));
    assert!(vm.scan_request.is_none() && vm.detail_request.is_none());
}
