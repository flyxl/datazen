use super::*;
use datazen_ui_api::native_kv::KvPage;

fn workbench(generation: u32) -> KvWorkbench {
    KvWorkbench::new("redis-profile".into(), generation)
}

fn reply(preview: &str) -> Result<KvReply, String> {
    Ok(KvReply::Detail(KvDetail {
        key_type: "string".into(),
        ttl: -1,
        preview: preview.into(),
        string_hex: None,
        string_edit: None,
        hash_fields: Vec::new(),
        list_has_next: false,
        collection_preview: None,
        collection_edits: Vec::new(),
    }))
}

#[test]
fn monitor_overview_tool_renders_the_typed_overview_summary() {
    let mut vm = workbench(3);
    vm.set_overview_visible(false);
    let request = vm.request(KvReadKind::Tool(KvTool::Overview));
    vm.tools.request = Some(request.request_id);

    vm.receive(
        request,
        Ok(KvReply::Overview(datazen_ui_api::native_kv::KvOverview {
            summary: "Redis version: 8.4.0".into(),
            ..Default::default()
        })),
    );

    assert_eq!(vm.tools.output, "Redis version: 8.4.0");
    assert!(vm.tools.request.is_none());
}

#[test]
fn old_selection_and_reconnected_session_cannot_overwrite_detail() {
    let mut vm = workbench(3);
    let first = vm.select("old".into());
    let second = vm.select("current".into());
    let mut previous_session = second.clone();
    previous_session.session_generation = 2;
    vm.receive(previous_session, reply("wrong session"));
    vm.receive(first.clone(), reply("wrong selection"));
    assert!(vm.detail.is_none());
    assert_eq!(vm.detail_request, Some(second.request_id));
    vm.receive(second, reply("correct"));
    vm.receive(first, reply("late"));
    assert_eq!(
        vm.detail.as_ref().expect("current value").preview,
        "correct"
    );
}

#[test]
fn dirty_redis_draft_only_clears_after_confirmed_save() {
    let mut vm = workbench(3);
    vm.writable = true;
    vm.selected = Some("current".into());
    vm.begin_edit(EditMode::String, "original".into());
    vm.draft.as_mut().expect("draft").value.text = "replacement".into();
    assert!(!vm.can_leave());
    let save = vm.submit().expect("write request");
    assert!(!vm.can_leave());
    assert!(vm.receive(save, Err("write rejected".into())).is_none());
    assert_eq!(
        vm.draft.as_ref().expect("draft persists").value.text,
        "replacement"
    );
    assert!(!vm.can_leave());
    let retry = vm.submit().expect("retry");
    assert!(vm.receive(retry, Ok(KvReply::Edited)).is_some());
    assert!(vm.draft.is_none());
}

#[test]
fn ttl_rejects_delete_values_and_allows_expiry_removal() {
    let mut draft = Draft {
        mode: EditMode::Ttl("string".into()),
        original: "100".into(),
        value: TextEdit::new("0"),
    };
    assert!(draft.change().is_err());
    draft.value.text = "-2".into();
    assert!(draft.change().is_err());
    draft.value.text = "-1".into();
    assert_eq!(
        draft.change(),
        Ok(KvChange::Ttl {
            expected_type: "string".into(),
            seconds: -1
        })
    );
}

#[test]
fn empty_scan_page_is_not_completion_and_repeated_keys_are_deduplicated() {
    let mut vm = workbench(3);
    let first = vm.next_page().expect("initial scan");
    vm.receive(
        first,
        Ok(KvReply::Page(KvPage {
            cursor: 24,
            create_typed_keys: false,
            keys: vec![],
            truncated: true,
            writable: false,
            db_index: 0,
            databases: vec![0],
            cluster: false,
        })),
    );
    let second = vm.next_page().expect("empty page kept the cursor");
    assert_eq!(
        second.kind,
        KvReadKind::Scan {
            cursor: 24,
            pattern: "*".into(),
            key_type: RedisKeyType::Any,
            persistent: false
        }
    );
    let key = KvKey {
        key: "k".into(),
        key_type: "string".into(),
        ttl: -1,
    };
    vm.receive(
        second,
        Ok(KvReply::Page(KvPage {
            cursor: 0,
            create_typed_keys: false,
            keys: vec![key.clone(), key],
            truncated: false,
            writable: false,
            db_index: 0,
            databases: vec![0],
            cluster: false,
        })),
    );
    assert_eq!(vm.keys.len(), 1);
    assert!(vm.next_page().is_none());
}

#[test]
fn failed_open_detaches_only_the_retired_current_redis_generation() {
    use datazen_ui_api::{
        AdapterDelivery, ColumnFilter, ColumnSort, ConnectionProfile, DesktopAdapter, TablePage,
    };

    struct Lease(Option<u32>);
    datazen_ui_api::default_desktop_ports!(Lease, except KeyValuePort);

    impl datazen_ui_api::ports::ConnectionPort for Lease {
        fn list_connections(&mut self) -> Result<Vec<ConnectionProfile>, String> {
            Ok(vec![])
        }
    }

    impl datazen_ui_api::ports::KeyValuePort for Lease {
        fn native_kv_foreground_generation(&self, id: &str) -> Option<u32> {
            assert_eq!(id, "redis-profile");
            self.0
        }
    }

    impl datazen_ui_api::ports::TablePort for Lease {
        fn read_table_page(
            &mut self,
            _: &str,
            _: u32,
            _: u32,
            _: Option<&ColumnSort>,
            _: Option<&ColumnFilter>,
        ) -> Result<TablePage, String> {
            unreachable!()
        }

        fn commit_cells(&mut self, _: &str, _: &[(u32, String, String)]) -> Result<u32, String> {
            unreachable!()
        }
    }

    impl DesktopAdapter for Lease {}
    for (id, foreground, delivered, detached) in [
        ("another-profile", Some(3), 8, false),
        ("redis-profile", Some(3), 8, false),
        ("redis-profile", None, 7, false),
        ("redis-profile", None, 8, true),
    ] {
        let mut state = AppState::default();
        state.desktop = Box::new(Lease(foreground));
        state.connection.desktop_connection = Some("redis-profile".into());
        state.connection.navigator_value_search_session_generation = Some(3);
        state.connection.native_kv = Some(workbench(3));
        state.connection.native_kv.as_mut().unwrap().lease_confirmed = true;
        state.table.read_generation = 8;
        state.connection.connect_loading = Some(8);
        state.deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation: delivered,
            id: id.into(),
            catalog: Err("failed open".into()),
        });
        assert_eq!(state.connection.native_kv.is_none(), detached);
        assert_eq!(state.connection.desktop_connection.is_none(), detached);
        assert_eq!(
            state.connection.navigator_value_search_session_generation.is_none(),
            detached
        );
        if delivered == 8 {
            assert_eq!(state.connection.desktop_error.as_deref(), Some("failed open"));
        }
    }
}
