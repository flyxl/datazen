use super::*;

#[test]
fn key_refresh_keeps_applied_filters_and_rejects_pending_or_dirty_state() {
    let mut vm = KvWorkbench::new("owner".into(), 2);
    vm.databases = vec![0];
    let previous = vm.activate_database(0, true).unwrap();
    assert!(vm.refresh_keys().is_none());
    vm.receive(previous.clone(), Err("old scan failed".into()));
    vm.pattern = "applied:*".into();
    vm.filter = TextEdit::new("unapplied");
    vm.key_type = RedisKeyType::Hash;
    vm.persistent = true;
    vm.draft = Some(Draft {
        mode: EditMode::String,
        original: "original".into(),
        value: TextEdit::new("dirty"),
    });
    assert!(vm.refresh_keys().is_none());
    assert_eq!(vm.draft.as_ref().unwrap().value.text, "dirty");
    vm.draft = None;
    let refresh = vm.refresh_keys().unwrap();
    assert_eq!(refresh.db_index, Some(0));
    assert!(matches!(&refresh.kind, KvReadKind::Scan {
            cursor: 0, pattern, key_type: RedisKeyType::Hash, persistent: true,
        } if pattern == "applied:*"));
    assert_eq!(vm.filter.text, "unapplied");
    vm.receive(previous, Err("late old scan".into()));
    assert!(vm.scan_error.is_none());
    assert_eq!(vm.scan_request, Some(refresh.request_id));
}

#[test]
fn footer_projects_only_active_scanned_database_and_fresh_detail() {
    let mut vm = KvWorkbench::new("owner".into(), 2);
    vm.databases = vec![0, 2];
    assert!(vm.database_status().is_none());
    let initial = vm.activate_database(0, true).unwrap();
    assert_eq!(vm.database_status().unwrap().scan, None);
    vm.receive(initial, Err("initial SCAN refused".into()));
    assert_eq!(vm.database_status().unwrap().scan, None);
    let scan = vm.next_page().unwrap();
    vm.receive(
        scan,
        Ok(KvReply::Page(datazen_ui_api::native_kv::KvPage {
            cursor: 7,
            create_typed_keys: false,
            keys: vec![KvKey {
                key: "db0-key".into(),
                key_type: "string".into(),
                ttl: -1,
            }],
            truncated: false,
            writable: false,
            db_index: 0,
            databases: vec![0, 2],
            cluster: false,
        })),
    );
    let detail = vm.select("db0-key".into());
    assert_eq!(vm.database_status().unwrap().selection, None);
    vm.receive(
        detail,
        Ok(KvReply::Detail(KvDetail {
            key_type: "string".into(),
            ttl: -1,
            preview: "sample".into(),
            string_hex: None,
            string_edit: None,
            hash_fields: vec![],
            list_has_next: false,
            collection_preview: None,
            collection_edits: vec![],
        })),
    );
    assert_eq!(
        vm.database_status(),
        Some(KvDatabaseStatus {
            database: 0,
            scan: Some((1, 7)),
            selection: Some(("db0-key", "string")),
        })
    );
    vm.server_folders = Some(folders::State::default());
    assert!(vm.database_status().unwrap().scan.is_none());
    vm.server_folders = None;
    vm.activate_database(2, true);
    assert_eq!(
        vm.database_status(),
        Some(KvDatabaseStatus {
            database: 2,
            scan: None,
            selection: None,
        })
    );
    vm.activate_database(0, true);
    assert_eq!(vm.database_status().unwrap().scan, Some((1, 7)));
    vm.set_overview_visible(true);
    assert!(vm.database_status().is_none());
}
