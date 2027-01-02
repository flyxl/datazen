use super::*;
use datazen_ui_api::{
    AiPreviewCell, ConnectionProfile, NativeQueryArtifact, NativeQueryDatabase,
    QueryExecutionStats, TablePage,
};

fn owned_result() -> (crate::AppState, u32, NativeQueryDatabase) {
    let mut state = crate::AppState::without_demo_data();
    state.active = Section::Workspace;
    let editor = state.open_query_tab("Query").unwrap();
    let target = NativeQueryDatabase {
        connection_id: "fixture-connection".into(),
        database: "fixture-db".into(),
    };
    state.connection.desktop_connection = Some(target.connection_id.clone());
    state.connection.desktop_connections = Some(vec![ConnectionProfile {
        id: target.connection_id.clone(),
        name: "Disposable SQLite".into(),
        engine: "sqlite".into(),
        host: None,
    }]);
    state.query.query_database_targets.insert(editor, target.clone());
    state.query.active_editor.sql = SqlEditor::from_doc("SELECT id, note FROM fixture");
    let generation = state.next_query_generation();
    state.deliver_query_result(
        generation,
        TablePage::read_only_query_result(
            vec!["id".into(), "note".into()],
            vec![vec!["001".into(), "".into()], vec!["002".into(), "".into()]],
        ),
    );
    state
        .query.active_editor.results
        .grid
        .as_mut()
        .unwrap()
        .set_result_nulls(vec![vec![false, true], vec![false, false]]);
    let result = state.query.active_editor.results.selected_mut().unwrap();
    result.owner_editor_tab = Some(editor);
    result.owner_target = Some(target.clone());
    result.executed_sql = "SELECT id, note FROM fixture".into();
    result.execution_stats = Some(QueryExecutionStats {
        affected_rows: None,
        elapsed_ms: 17,
        truncated_to: None,
        native_chart_ready: false,
    });
    result.artifact = Some(NativeQueryArtifact {
        execution_id: "fixture-run".into(),
        artifact_id: "fixture-artifact".into(),
        statement_index: 0,
        columns: vec!["id".into(), "note".into()],
        row_count: 2,
        writable_keys: Vec::new(),
    });
    (state, editor, target)
}

#[test]
fn only_the_same_live_editor_and_target_supply_completed_preview_metadata() {
    let (mut state, editor, target) = owned_result();
    assert!(state.selected_native_result_owner().is_some());
    let preview = state.ai_chat_snapshot().unwrap().result_preview.unwrap();
    assert_eq!(preview.row_count, Some(2));
    assert_eq!(preview.elapsed_ms, Some(17));
    assert_eq!(
        preview.rows,
        vec![
            vec![AiPreviewCell::String("001".into()), AiPreviewCell::Null],
            vec![
                AiPreviewCell::String("002".into()),
                AiPreviewCell::String(String::new())
            ]
        ]
    );
    state.query.active_editor.sql = SqlEditor::from_doc("  \n  ");
    let blank = state.ai_chat_snapshot().unwrap();
    assert!(blank.editor_sql.is_none() && blank.selection.is_none());
    assert_eq!(blank.result_preview.as_ref(), Some(&preview));
    state.query.active_editor.sql = SqlEditor::from_doc("SELECT id, note FROM fixture");

    state.query.query_database_targets.insert(
        editor,
        NativeQueryDatabase {
            database: "other-db".into(),
            ..target.clone()
        },
    );
    assert!(state.ai_chat_snapshot().unwrap().result_preview.is_none());
    state.query.query_database_targets.insert(editor, target);
    assert!(state.ai_chat_snapshot().unwrap().result_preview.is_some());
    state.query.active_editor.results.selected_mut().unwrap().owner_editor_tab = Some(editor + 1);
    assert!(state.ai_chat_snapshot().unwrap().result_preview.is_none());
    state.active = Section::Connections;
    assert!(state.ai_chat_snapshot().is_none());
}

#[test]
fn only_the_owned_terminal_failure_supplies_a_safe_error_and_no_stale_rows() {
    let (mut state, editor, target) = owned_result();
    let result = state.query.active_editor.results.selected_mut().unwrap();
    result.error_key = Some("query.nativeStatementRejected");
    result.error_message = Some("password=fixture-secret".into());
    let snapshot = state.ai_chat_snapshot().unwrap();
    assert_eq!(
        snapshot.last_error.as_deref(),
        Some(crate::i18n::t("query.nativeStatementRejected"))
    );
    assert!(!snapshot.last_error.unwrap().contains("fixture-secret"));
    assert!(snapshot.result_preview.is_none());
    state.query.query_database_targets.insert(
        editor,
        NativeQueryDatabase {
            database: "other-db".into(),
            ..target
        },
    );
    let snapshot = state.ai_chat_snapshot().unwrap();
    assert!(snapshot.last_error.is_none() && snapshot.result_preview.is_none());
}
