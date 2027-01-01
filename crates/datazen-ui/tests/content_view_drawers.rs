//! Remaining pure reference contracts for the old Drawer logic.
//! Actual workspace composition now exercises the host's real Detail/AI/KV
//! owners (`content_view.rs`, and SQLite/Redis E2E journeys), not a fake view.
//! AI context contracts now run against the actual mounted panel and
//! ownership/provenance projection (`ai_chat_panel_section_audit.rs`,
//! `ai_chat_state/snapshot_tests.rs`, `data_grid/model/ai_preview/tests.rs`).
use datazen_ui::views::content_view_drawers::{logic, PanelKind};
use serde_json::json;
use std::collections::HashMap;

fn result(id: i64) -> logic::StatementResult {
    logic::StatementResult {
        columns: vec![logic::ColumnMeta {
            name: "id".to_owned(),
            data_type: "INTEGER".to_owned(),
        }],
        rows: vec![vec![json!(id)]],
        source: Some(logic::ResultSource {
            writable_mapping_verified: false,
        }),
        has_runtime_binding: true,
    }
}

#[test]
fn the_reference_detail_resolver_uses_the_focused_pane_not_the_default() {
    let mut panes = HashMap::new();
    let exec = |id| logic::QueryExec {
        results: vec![result(id)],
        active_result_idx: 0,
        result_detail_row_index: Some(0),
        ..Default::default()
    };
    panes.insert(
        "panel-query-1".to_owned(),
        exec(1),
    );
    panes.insert(
        logic::pane_key("panel-query-1", "b"),
        exec(42),
    );
    let selected = logic::resolve_active_exec("panel-query-1", Some("b"), &panes).unwrap();
    let shown =
        &selected.active_result().unwrap().rows[selected.result_detail_row_index.unwrap()][0];
    assert_eq!(shown, &json!(42));
    assert_ne!(shown, &json!(1));
    assert!(logic::resolve_active_exec("panel-query-1", None, &panes).is_some());
    assert_eq!(logic::resolve_focused_pane_id(None), logic::DEFAULT_PANE_ID);
    assert_eq!(logic::pane_key("p", "main"), "p");
    assert_eq!(logic::pane_key("p", "b"), "p::b");
}

#[test]
fn unjudged_result_is_read_only_with_unknown_origin() {
    let result = result(1);
    let verdict = logic::unjudged();
    assert!(!logic::query_result_editable(
        PanelKind::Query,
        Some(&result),
        &verdict
    ));
    let reason =
        logic::query_read_only_reason(PanelKind::Query, Some(&result), &verdict, Some(0)).unwrap();
    assert_eq!(reason, logic::ReadOnlyReason::UnknownOrigin);
    assert_eq!(reason.message_key(), "query.gridReadOnly.unknownOrigin");
}

#[test]
fn a_refusing_verdict_keeps_its_reason_and_blocks_the_write() {
    let verdict = logic::ServerEditability {
        writable: false,
        reason: Some(logic::ReadOnlyReason::MultiTable),
        ..Default::default()
    };
    // A session-read-only refusal outranks even a verified mapping.
    let session_read_only = logic::ServerEditability {
        writable: false,
        reason: Some(logic::ReadOnlyReason::SessionReadOnly),
        ..Default::default()
    };
    assert!(!logic::resolve_result_write_back(true, &session_read_only));
    // With the mapping unverified (the default), the multi-table verdict is
    // what refuses the write-back.
    let refusing = result(1);
    assert_eq!(
        logic::query_read_only_reason(PanelKind::Query, Some(&refusing), &verdict, Some(0),),
        Some(logic::ReadOnlyReason::MultiTable)
    );
    assert!(!logic::query_result_editable(
        PanelKind::Query,
        Some(&refusing),
        &verdict
    ));

    // A verified mapping on a writable verdict opens the write-back.
    let mut granted = logic::ServerEditability {
        writable: true,
        ..Default::default()
    };
    granted.identity_columns.push("id".to_owned());
    let mut verified = result(1);
    verified.source = Some(logic::ResultSource {
        writable_mapping_verified: true,
    });
    assert!(logic::query_result_editable(
        PanelKind::Query,
        Some(&verified),
        &granted
    ));
    assert_eq!(
        logic::query_read_only_reason(PanelKind::Query, Some(&verified), &granted, Some(0)),
        None
    );
}

#[test]
fn a_null_key_or_duplicate_identity_blocks_an_otherwise_writable_row() {
    let columns = vec![logic::ColumnMeta {
        name: "id".to_owned(),
        data_type: "INTEGER".to_owned(),
    }];
    let identities = vec!["id".to_owned()];
    let null_row = vec![json!(null)];
    assert_eq!(
        logic::resolve_row_addressability(&identities, &[null_row], &columns, 0),
        Some(logic::ReadOnlyReason::KeyValueNull)
    );
    let dupes = [vec![json!(1)], vec![json!(1)]];
    assert_eq!(
        logic::resolve_row_addressability(&identities, &dupes, &columns, 0),
        Some(logic::ReadOnlyReason::DuplicateIdentity)
    );
    assert_eq!(
        logic::resolve_row_addressability(&identities, &dupes, &columns, 5),
        Some(logic::ReadOnlyReason::RowNotFound)
    );
    // No identity columns: the narrow path re-verifies, so no refusal.
    assert_eq!(
        logic::resolve_row_addressability(&[], &dupes, &columns, 0),
        None
    );
}

#[test]
fn a_missing_exec_must_show_no_row() {
    let mut panes = HashMap::new();
    panes.insert(
        "panel-query-1".to_owned(),
        logic::QueryExec {
            results: vec![result(1)],
            result_detail_row_index: Some(0),
            ..Default::default()
        },
    );
    assert!(
        logic::resolve_active_exec("panel-query-1", Some("b"), &panes)
            .and_then(logic::QueryExec::active_result)
            .is_none()
    );
}

#[test]
fn a_missing_identity_column_is_row_not_found() {
    let columns = vec![logic::ColumnMeta {
        name: "other".to_owned(),
        data_type: "INTEGER".to_owned(),
    }];
    let identities = vec!["id".to_owned()];
    let rows = [vec![json!(1)]];
    assert_eq!(
        logic::resolve_row_addressability(&identities, &rows, &columns, 0),
        Some(logic::ReadOnlyReason::RowNotFound)
    );
}
