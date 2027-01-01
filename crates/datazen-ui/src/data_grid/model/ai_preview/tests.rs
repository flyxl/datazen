use super::*;
use datazen_ui_api::TablePage;

fn grid(columns: &[&str], rows: &[&[&str]]) -> DataGrid {
    let mut grid = DataGrid::new();
    grid.load_page_owned(TablePage::read_only_query_result(
        columns.iter().map(|value| (*value).to_owned()).collect(),
        rows.iter()
            .map(|row| row.iter().map(|cell| (*cell).to_owned()).collect())
            .collect(),
    ));
    grid
}

#[test]
fn explicit_null_empty_and_legacy_strings_keep_distinct_provenance_and_ordinal() {
    let mut grid = grid(
        &[
            "hidden", "same", "same", "nil", "blank", "text", "bool", "json", "long",
        ],
        &[
            &[
                "excluded",
                "first",
                "second",
                "",
                "",
                "007",
                "true",
                "[1]",
                &"x".repeat(600),
            ],
            &["other", "no", "no", "no", "no", "no", "no", "no", "no"],
        ],
    );
    grid.set_result_nulls(vec![
        vec![false, false, false, true, false, false, false, false, false],
        vec![false; 9],
    ]);
    grid.displayed = Some((1..9).collect());
    grid.result_rows = Some(vec![0]);
    grid.rows = 1;
    let preview = grid.ai_chat_preview_head(20, 5, 500).unwrap();
    assert_eq!(
        preview.columns,
        ["same", "same", "nil", "blank", "text", "bool", "json", "long"]
    );
    assert_eq!(
        preview.rows,
        vec![vec![
            AiPreviewCell::String("first".into()),
            AiPreviewCell::String("second".into()),
            AiPreviewCell::Null,
            AiPreviewCell::String("".into()),
            AiPreviewCell::String("007".into()),
            AiPreviewCell::String("true".into()),
            AiPreviewCell::String("[1]".into()),
            AiPreviewCell::String("x".repeat(500)),
        ]]
    );
}

#[test]
fn missing_cell_or_missing_empty_null_evidence_never_manufactures_a_preview_row() {
    for mut grid in [
        grid(&["a", "b"], &[&["known"]]),
        grid(&["a", "b"], &[&["known", ""]]),
    ] {
        let preview = grid.ai_chat_preview_head(20, 5, 500).unwrap();
        assert_eq!(preview.columns, ["a", "b"]);
        assert!(preview.rows.is_empty());
        grid.set_result_nulls(vec![vec![false, true]]);
        // An actual missing source cell is still missing despite a claimed mask.
        if !grid.source_complete {
            assert!(grid
                .ai_chat_preview_head(20, 5, 500)
                .unwrap()
                .rows
                .is_empty());
        }
    }
    assert!(DataGrid::new().ai_chat_preview_head(20, 5, 500).is_none());
}

#[test]
fn row_count_requires_exact_complete_artifact_or_observed_zero() {
    let grid = grid(&["alias"], &[&["one"], &["two"]]);
    let mut artifact = NativeQueryArtifact {
        execution_id: "fixture-run".into(),
        artifact_id: "fixture-artifact".into(),
        statement_index: 0,
        columns: vec!["alias".into()],
        row_count: 2,
        writable_keys: Vec::new(),
    };
    let stats = QueryExecutionStats {
        affected_rows: None,
        elapsed_ms: 7,
        truncated_to: None,
        native_chart_ready: false,
    };
    assert_eq!(
        grid.ai_chat_complete_count(Some(&artifact), Some(stats)),
        Some(2)
    );
    assert_eq!(grid.ai_chat_complete_count(None, Some(stats)), None);
    artifact.row_count = 3;
    assert_eq!(
        grid.ai_chat_complete_count(Some(&artifact), Some(stats)),
        None
    );
    artifact.row_count = 2;
    artifact.columns = vec!["different".into()];
    assert_eq!(
        grid.ai_chat_complete_count(Some(&artifact), Some(stats)),
        None
    );
    let truncated = QueryExecutionStats {
        truncated_to: Some(1),
        ..stats
    };
    assert_eq!(
        grid.ai_chat_complete_count(Some(&artifact), Some(truncated)),
        None
    );
    let empty = self::grid(&["alias"], &[]);
    assert_eq!(empty.ai_chat_complete_count(None, Some(stats)), Some(0));
    assert_eq!(empty.ai_chat_complete_count(None, None), None);
    assert_eq!(empty.ai_chat_complete_count(None, Some(truncated)), None);
}
