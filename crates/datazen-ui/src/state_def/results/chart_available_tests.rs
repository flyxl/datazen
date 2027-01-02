use super::ChartState;
use crate::{
    components::chart::{chart_view::ChartPipeline, native_pipeline::NativeChartPipeline},
    data_grid::{DataGrid, FindQuery},
    support::chart_field_inference::{
        ChartColumn, ChartResult, ChartValue, InferredFieldType, infer_all_fields,
        is_chartable_columns, is_chartable_result,
    },
};
use datazen_ui_api::TablePage;
use std::cell::Cell;

fn grid(names: &[&str], types: &[&str], rows: Vec<Vec<String>>, nulls: Vec<Vec<bool>>) -> DataGrid {
    let mut grid = DataGrid::new();
    grid.load_page_owned(TablePage::read_only_query_result(
        names.iter().map(|name| (*name).to_owned()).collect(),
        rows,
    ));
    grid.set_query_column_types(types.iter().map(|ty| (*ty).to_owned()).collect());
    grid.set_result_nulls(nulls);
    grid
}

fn previous(grid: &DataGrid) -> bool {
    if grid.total_rows() == 0 {
        return false;
    }
    let statement = ChartState::statement(grid, 50);
    let pipeline = NativeChartPipeline::new(&statement);
    pipeline
        .infer_fields(&statement)
        .iter()
        .any(|field| field.inferred_type == InferredFieldType::Numeric)
}

#[test]
fn query_chartability_retains_declared_and_sample_classification() {
    for (data_type, samples, nulls, expected) in [
        ("INTEGER", vec!["not numeric"], vec![true], true),
        ("interval", vec!["not numeric"], vec![false], true),
        ("BOOLEAN int", vec!["1"], vec![false], false),
        ("runtime", vec!["1"], vec![false], false),
        ("TEXT", vec![" 3 ", "0"], vec![false, false], true),
        ("text", vec!["Infinity", "1e999"], vec![false, false], true),
        ("text", vec!["infinity"], vec![false], false),
        ("text", vec!["NaN"], vec![false], false),
        ("text", vec!["0x10"], vec![false], false),
        ("text", vec!["2024-13-99"], vec![false], false),
        ("text", vec!["Jan 1, 2020"], vec![false], false),
        ("text", vec!["1", "2"], vec![true, true], false),
        ("text", vec!["not numeric", "2"], vec![true, false], true),
        ("", vec!["2"], vec![false], true),
        ("integer", Vec::new(), Vec::new(), false),
    ] {
        let grid = grid(
            &["value"],
            &[data_type],
            samples.into_iter().map(|s| vec![s.to_owned()]).collect(),
            nulls.into_iter().map(|flag| vec![flag]).collect(),
        );
        assert_eq!(previous(&grid), expected, "old oracle: {data_type}");
        assert_eq!(ChartState::available(&grid), expected, "{data_type}");
    }
}

#[test]
fn query_chartability_preserves_unfiltered_sample_cap_and_missing_values() {
    let mut rows = (0..50).map(|i| vec![i.to_string()]).collect::<Vec<_>>();
    rows.push(vec!["excluded nonnumeric".into()]);
    let mut capped = grid(&["alias"], &["text"], rows, Vec::new());
    assert!(previous(&capped) && ChartState::available(&capped));
    capped.set_result_row_filter(&FindQuery {
        needle: "excluded nonnumeric".into(),
        ..Default::default()
    });
    assert_eq!(capped.result_row_filter(), Some(&[50usize][..]));
    assert_eq!(capped.rows, 1);
    assert!(
        previous(&capped) && ChartState::available(&capped),
        "the chart still reads unfiltered captured rows, not the filtered grid view"
    );
    let mut rows = (0..50)
        .map(|_| vec!["nonnumeric".into()])
        .collect::<Vec<Vec<String>>>();
    rows.push(vec!["42".into()]);
    let later_numeric = grid(&["value"], &["text"], rows, Vec::new());
    assert!(!previous(&later_numeric) && !ChartState::available(&later_numeric));

    let missing = grid(
        &["alias"],
        &["text"],
        vec![vec!["2".into()], vec![]],
        Vec::new(),
    );
    assert!(!previous(&missing) && !ChartState::available(&missing));
    let null_missing = grid(
        &["alias"],
        &["text"],
        vec![vec!["2".into()], vec![]],
        vec![vec![false], vec![true]],
    );
    assert!(previous(&null_missing) && ChartState::available(&null_missing));
    let mismatched_types = grid(
        &["alias"],
        &["boolean", "integer"],
        vec![vec!["2".into()]],
        Vec::new(),
    );
    assert!(previous(&mismatched_types) && ChartState::available(&mismatched_types));
    let no_columns = grid(&[], &[], vec![vec![]], Vec::new());
    assert!(!previous(&no_columns) && !ChartState::available(&no_columns));
}

#[test]
fn chartability_does_not_sample_declared_or_later_columns_and_keeps_rich_results() {
    let calls = Cell::new(0);
    let value = |_, _| {
        calls.set(calls.get() + 1);
        ChartValue::Null
    };
    assert!(is_chartable_columns(
        ["boolean", "runtime", "integer", "text"].into_iter(),
        200,
        value
    ));
    assert_eq!(
        calls.get(),
        0,
        "known types and later columns need no sample reads"
    );
    assert!(!is_chartable_columns(["integer"].into_iter(), 0, value));
    assert_eq!(calls.get(), 0);
    assert!(is_chartable_columns(
        ["text", "text"].into_iter(),
        200,
        |row, column| {
            assert!(row < 50 && column == 0);
            calls.set(calls.get() + 1);
            ChartValue::String("2".into())
        }
    ));
    assert_eq!(calls.get(), 50);

    let samples = [
        ChartValue::Null,
        ChartValue::Number(f64::NAN),
        ChartValue::Number(f64::INFINITY),
        ChartValue::Bool(true),
        ChartValue::Array(vec![ChartValue::Number(2.0)]),
        ChartValue::Object,
        ChartValue::String("1e999".into()),
        ChartValue::String("2025-01-01".into()),
    ];
    for data_type in ["text", "integer", "BoOl_int", "datetime", ""] {
        for first in &samples {
            for second in &samples {
                let result = ChartResult {
                    columns: vec![ChartColumn {
                        name: "value".into(),
                        data_type: data_type.into(),
                    }],
                    rows: vec![vec![first.clone()], vec![second.clone()]],
                };
                let old = infer_all_fields(&result)
                    .iter()
                    .any(|field| field.inferred_type == InferredFieldType::Numeric);
                assert_eq!(
                    is_chartable_result(&result),
                    old,
                    "{data_type}, {first:?}, {second:?}"
                );
            }
        }
    }
}
