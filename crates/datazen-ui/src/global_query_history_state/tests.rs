use super::*;
use datazen_ui_api::{native_query_retention::Surface, GlobalQueryHistoryOrder};

fn attachment(connection: &str, generation: u32, token: &str) -> Attachment {
    Attachment {
        connection: connection.into(),
        generation,
        attachment_token: token.into(),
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
    }
}

fn preview_page(rows: &[(&str, &str)]) -> GlobalQueryHistoryPage {
    use datazen_ui_api::{GlobalQueryHistoryEntry, QueryHistoryRecord};
    GlobalQueryHistoryPage {
        total: rows.len() as u64,
        entries: rows
            .iter()
            .map(|(owner, id)| GlobalQueryHistoryEntry {
                connection_id: (*owner).into(),
                record: QueryHistoryRecord {
                    id: (*id).into(),
                    executed_at: "2026-11-29T00:00:00Z".into(),
                    database: Some("main".into()),
                    sql: format!("SELECT '{id}'"),
                    success: true,
                    error_message: None,
                },
                schema: None,
                execution_time_ms: 7,
                rows_affected: Some(1),
            })
            .collect(),
    }
}

#[test]
fn history_reopens_sql_without_running_it_from_every_entry_point() {
    use datazen_ui_api::{AdapterDelivery, Catalog};
    for section in [Section::Connections, Section::Workspace] {
        let mut state = AppState::default();
        state.active = section;
        if section == Section::Workspace {
            state.open_sql_search();
        }
        let h = &mut state.query.global_query_history;
        h.vm.open = true;
        h.vm.loading = true;
        h.deliver(h.epoch, Ok(preview_page(&[("local", "prior")])));
        let generation = state.table.read_generation;
        let row = h.vm.page.entries[0].clone();
        let sql_ptr = row.record.sql.as_ptr();
        h.pending_open = Some((generation, row));
        h.vm.open = false;
        state.deliver_host_job(AdapterDelivery::ConnectionOpened {
            generation,
            id: "local".into(),
            catalog: Ok(Catalog { databases: vec![] }),
        });
        assert_eq!(state.active, Section::Workspace);
        assert_eq!(state.query.active_editor.sql.doc(), "SELECT 'prior'");
        assert_eq!(
            state.query.active_editor.sql.doc().as_ptr(),
            sql_ptr,
            "move the already-owned pending SQL into the editor"
        );
        assert!(state.query.query_loading.is_none());
        assert!(state.query.global_query_history.pending_open.is_none());
    }
}

#[test]
fn home_read_is_exact_and_modal_stays_independent_during_owner_switch() {
    let mut h = GlobalQueryHistoryState::default();
    let a = attachment("all", 1, "A");
    let b = attachment("b", 2, "B");
    let (stale, a_request) = h.observe_home(Some(a.clone())).unwrap();
    assert_eq!(a_request.connection_id.as_deref(), Some("all"));
    assert_eq!(a_request.order, GlobalQueryHistoryOrder::Recent);
    h.vm.open = true;
    h.vm.loading = true;
    let modal = h.invalidate();
    let (live, b_request) = h.observe_home(Some(b.clone())).unwrap();
    assert_eq!(b_request.connection_id.as_deref(), Some("b"));
    assert!(stale.0 < modal.0 && modal.0 < live.0);
    assert_eq!(h.epoch, modal);
    assert!(h.observe_home(Some(b.clone())).is_none());
    h.deliver_history(
        Some(&b),
        true,
        stale,
        Ok(preview_page(&[("all", "a-secret")])),
    );
    assert!(h.visible_home_rows(&a).is_none());
    assert!(matches!(
        h.visible_home_rows(&b),
        Some(HomeRecentRows::Pending)
    ));
    h.deliver_history(
        Some(&b),
        true,
        live,
        Ok(preview_page(&[
            ("b", "newest"),
            ("b", "second"),
            ("b", "third"),
            ("b", "fourth"),
        ])),
    );
    let Some(HomeRecentRows::Loaded(rows)) = h.visible_home_rows(&b) else {
        panic!("B not loaded")
    };
    assert_eq!(
        rows.iter()
            .map(|r| r.sql_preview.as_str())
            .collect::<Vec<_>>(),
        ["SELECT 'newest'", "SELECT 'second'", "SELECT 'third'"]
    );
    assert!(h.vm.loading && h.vm.page.entries.is_empty());
    h.deliver_history(
        Some(&b),
        true,
        modal,
        Ok(preview_page(&[("all", "modal-row")])),
    );
    assert_eq!(h.vm.page.entries[0].record.id, "modal-row");
    assert!(
        matches!(h.visible_home_rows(&b), Some(HomeRecentRows::Loaded(rows)) if rows.len() == 3)
    );
}

#[test]
fn home_reentry_and_same_id_reconnect_never_reuse_a_pending_delivery() {
    let mut h = GlobalQueryHistoryState::default();
    let first = attachment("same", 1, "old");
    let old = h.observe_home(Some(first.clone())).unwrap().0;
    assert!(h.observe_home(None).is_none());
    let again = h.observe_home(Some(first.clone())).unwrap().0;
    assert_ne!(old, again);
    h.deliver_history(
        Some(&first),
        false,
        old,
        Ok(preview_page(&[("same", "old")])),
    );
    assert!(matches!(
        h.visible_home_rows(&first),
        Some(HomeRecentRows::Pending)
    ));
    let replacement = attachment("same", 1, "fresh-token");
    h.deliver_history(
        Some(&replacement),
        false,
        again,
        Ok(preview_page(&[("same", "earlier")])),
    );
    assert!(h.visible_home_rows(&first).is_none());
    let fresh = h.observe_home(Some(replacement.clone())).unwrap().0;
    h.deliver_history(Some(&replacement), false, fresh, Ok(preview_page(&[])));
    assert!(
        matches!(h.visible_home_rows(&replacement), Some(HomeRecentRows::Loaded(rows)) if rows.is_empty())
    );
}

#[test]
fn home_mixed_or_failed_deliveries_publish_no_rows() {
    let a = attachment("a", 7, "owned");
    let mut h = GlobalQueryHistoryState::default();
    for result in [
        Ok(preview_page(&[
            ("a", "one"),
            ("a", "two"),
            ("a", "three"),
            ("", "unknown"),
        ])),
        Ok(preview_page(&[("a", "one"), ("other", "secret")])),
        Ok(preview_page(&[("a", "duplicate"), ("a", "duplicate")])),
        Err("host failure with raw content".into()),
    ] {
        h.observe_home(None);
        let next = h.observe_home(Some(a.clone())).unwrap().0;
        h.deliver_history(Some(&a), false, next, result);
        assert!(matches!(
            h.visible_home_rows(&a),
            Some(HomeRecentRows::Failed)
        ));
    }
}

#[test]
fn painted_global_clear_dispatch_rejects_reopened_and_replaced_reviews() {
    let mut h = GlobalQueryHistoryState::default();
    h.vm.open = true;
    h.vm.open_epoch = 10;
    assert!(h.matches_clear_opener(10, 0));
    h.vm.open_epoch = 11;
    assert!(!h.matches_clear_opener(10, 0));
    let a = Owner {
        surface: Surface::GlobalHistory,
        epoch: 10,
        operation_serial: 1,
    };
    let b = Owner {
        surface: Surface::GlobalHistory,
        epoch: 11,
        operation_serial: 2,
    };
    let n_a = Nonce::from_host_bytes([1; 16]);
    let n_b = Nonce::from_host_bytes([2; 16]);
    h.vm.confirm_clear = true;
    h.clear = Some(ClearFlight {
        owner: b,
        stage: ClearStage::Reviewed(n_b.clone()),
        abandoned: false,
    });
    let dispatches =
        [(&a, &n_a), (&b, &n_a), (&b, &n_b)].map(|(o, n)| h.matches_clear_review(*o, n));
    assert_eq!(dispatches, [false, false, true]);
    h.clear.as_mut().unwrap().abandoned = true;
    assert!(!h.matches_clear_review(b, &n_b));
}

#[test]
fn modal_delivery_retains_the_exact_owned_page_and_row_allocations() {
    let mut h = GlobalQueryHistoryState::default();
    h.vm.open = true;
    h.vm.loading = true;
    let mut page = preview_page(&[("fixture-a", "first"), ("fixture-b", "second")]);
    page.entries[0].record.sql = " SELECT '雪' FROM t; ".repeat(4000);
    page.entries[0].rows_affected = Some(u64::MAX);
    page.entries[1].record.success = false;
    page.entries[1].record.error_message = Some("actual failure".into());
    page.entries[1].schema = Some("exact".into());
    page.entries[1].rows_affected = None;
    let expected = page.entries.clone();
    let vec_ptr = page.entries.as_ptr();
    let sql_ptr = page.entries[0].record.sql.as_ptr();
    h.deliver(h.epoch, Ok(page));
    assert_eq!(h.vm.page.entries, expected);
    assert_eq!(h.vm.page.entries.as_ptr(), vec_ptr);
    assert_eq!(h.vm.page.entries[0].record.sql.as_ptr(), sql_ptr);
}

#[test]
fn preserves_full_native_metric_range_and_unknown_rows() {
    use datazen_ui_api::{GlobalQueryHistoryEntry, QueryHistoryRecord};

    let mut history = GlobalQueryHistoryState::default();
    history.vm.open = true;
    history.vm.loading = true;
    let epoch = history.invalidate();
    let make_row = |id: &str, rows_affected| GlobalQueryHistoryEntry {
        connection_id: "fixture".into(),
        record: QueryHistoryRecord {
            id: id.into(),
            database: None,
            executed_at: "2026-11-29T00:00:00Z".into(),
            sql: "SELECT 1".into(),
            success: true,
            error_message: None,
        },
        schema: None,
        execution_time_ms: u64::MAX,
        rows_affected,
    };
    history.deliver(
        epoch,
        Ok(GlobalQueryHistoryPage {
            entries: vec![make_row("known", Some(u64::MAX)), make_row("unknown", None)],
            total: 2,
        }),
    );
    assert_eq!(history.vm.page.entries[0].execution_time_ms, u64::MAX);
    assert_eq!(history.vm.page.entries[0].rows_affected, Some(u64::MAX));
    assert_eq!(history.vm.page.entries[1].rows_affected, None);
}

#[test]
fn read_cannot_land_after_filter_change_or_modal_reopen() {
    let mut history = GlobalQueryHistoryState::default();
    history.vm.open = true;
    history.vm.loading = true;
    let stale = history.invalidate();
    let filtering = history.invalidate();
    history.deliver(stale, Err("stale".into()));
    assert!(history.vm.loading && history.vm.error.is_none());
    history.vm = GlobalHistoryVm {
        open: true,
        loading: true,
        ..Default::default()
    };
    let reopened = history.invalidate();
    history.deliver(filtering, Err("previous dialog".into()));
    assert!(history.vm.loading && history.vm.error.is_none());
    history.deliver(
        reopened,
        Ok(GlobalQueryHistoryPage {
            entries: vec![],
            total: 0,
        }),
    );
    assert!(!history.vm.loading && history.vm.error.is_none());
}

#[test]
fn selection_and_export_borrow_visible_history_in_original_order() {
    use crate::components::history::history_filter_bar::HistoryStatus;
    let mut h = GlobalQueryHistoryState::default();
    h.vm.open = true;
    h.vm.loading = true;
    let mut page = preview_page(&[("a", "recent"), ("b", "failed"), ("a", "older")]);
    page.entries[1].record.success = false;
    page.entries[1].record.sql = "  SELECT '失败'; \r\n".into();
    page.entries[1].record.error_message = Some("fixture".into());
    page.entries[1].rows_affected = None;
    page.entries[2].record.database = Some(String::new());
    page.entries[2].record.sql = "SELECT 2 ;;\n".into();
    h.deliver(h.epoch, Ok(page));
    h.vm.selected.push("failed".into());
    h.vm.query.status = HistoryStatus::Success;
    h.toggle_visible(Some("failed".into()));
    assert_eq!(h.vm.selected, ["failed"], "a hidden row cannot be toggled");
    h.toggle_visible(None);
    assert_eq!(h.vm.selected, ["failed", "recent", "older"]);
    assert_eq!(
        h.export_snapshot(),
        Some((
            2,
            "-- 2026-11-29T00:00:00Z · main · 7ms · ok, 1 rows\nSELECT 'recent';\n\n-- 2026-11-29T00:00:00Z · default · 7ms · ok, 1 rows\nSELECT 2 ;;\n".to_owned(),
        ))
    );
    h.toggle_visible(None);
    assert_eq!(h.vm.selected, ["failed"]);
    assert_eq!(h.export_snapshot(), None);
    h.vm.query.status = HistoryStatus::Failed;
    assert_eq!(
        h.export_snapshot(),
        Some((
            1,
            "-- 2026-11-29T00:00:00Z · main · 7ms · FAILED\n  SELECT '失败';\n".to_owned(),
        ))
    );
    assert_eq!(h.vm.page.entries[1].record.sql, "  SELECT '失败'; \r\n");
}
