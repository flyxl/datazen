use super::*;
use crate::components::chart::chart_view::{ColumnInfo, StatementCell};
use crate::ui::prelude::kit;
use datazen_ui_api::{dashboard_types::WidgetRunStatus, AggregationType, ChartSortBy, ChartType};
use rune::{Cx, Env, Runtime};
use serde_json::json;

fn report(names: &[&str], rows: Vec<Vec<Value>>) -> WidgetRun {
    WidgetRun {
        id: "run".into(),
        dashboard_id: "board".into(),
        widget_id: "tile".into(),
        workflow_id: "definition".into(),
        started_at: "2027-01-01T10:00:00Z".into(),
        finished_at: "2027-01-01T10:00:01Z".into(),
        status: WidgetRunStatus::Ok,
        error: None,
        row_count: rows.len().try_into().unwrap(),
        columns: names.iter().map(|name| (*name).into()).collect(),
        rows,
        alert_fired: None,
        alert_value: None,
    }
}

fn config() -> ChartConfig {
    ChartConfig {
        chart_type: ChartType::Bar,
        x_axis: Some("label".into()),
        y_axes: vec!["amount".into()],
        ..ChartConfig::default()
    }
}

fn plot_cell(value: &Value) -> StatementCell {
    match value {
        Value::Null => StatementCell::Null,
        Value::String(text) => StatementCell::Text(text.clone()),
        Value::Number(value) => value.as_f64().map_or(StatementCell::Null, StatementCell::Number),
        Value::Bool(value) => StatementCell::Bool(*value),
        Value::Array(_) | Value::Object(_) => StatementCell::NonScalar,
    }
}

fn baseline(run: &WidgetRun, config: &ChartConfig) -> TransformResult {
    transform_data(
        &StatementResult {
            columns: run
                .columns
                .iter()
                .map(|name| ColumnInfo {
                    name: name.clone(),
                    data_type: String::new(),
                })
                .collect(),
            rows: run
                .rows
                .iter()
                .take(MAX_CHART_ROWS)
                .map(|row| row.iter().map(plot_cell).collect())
                .collect(),
        },
        config,
    )
}

fn old_selected_matrix(columns: &[&str], rows: &[Vec<Value>], config: &ChartConfig) -> TransformResult {
    let axes: std::collections::HashSet<_> = config
        .x_axis
        .iter()
        .chain(&config.y_axes)
        .chain(&config.group_by)
        .map(String::as_str)
        .collect();
    let ordinals: Vec<_> = columns
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, name)| axes.contains(name))
        .collect();
    let rows: Vec<_> = rows
        .iter()
        .take(MAX_CHART_ROWS)
        .map(|row| ordinals.iter()
            .map_while(|(index, _)| row.get(*index))
            .map(plot_cell)
            .collect())
        .collect();
    crate::components::chart::transform::transform_rows(
        ordinals.iter().map(|(_, name)| *name), &rows, config,
    )
}

fn assert_plot_bits(old: &TransformResult, new: &TransformResult, config: &ChartConfig) {
    assert_eq!(old.series_keys, new.series_keys);
    assert_eq!(old.data.len(), new.data.len());
    let keys = std::iter::once(config.x_axis.as_deref().unwrap_or("__index"))
        .chain(old.series_keys.iter().map(String::as_str))
        .collect::<std::collections::HashSet<_>>();
    for (expected, actual) in old.data.iter().zip(&new.data) {
        assert_eq!(expected.len(), actual.len());
        for key in &keys {
            match (expected.get(key), actual.get(key)) {
                (Some(ChartValue::Number(a)), Some(ChartValue::Number(b))) => {
                    assert_eq!(a.to_bits(), b.to_bits(), "{key}: {config:?}");
                }
                (a, b) => assert_eq!(a, b, "{key}: {config:?}"),
            }
        }
        assert_eq!(
            keys.iter().filter(|key| expected.get(key).is_some()).count(),
            expected.len(),
        );
    }
}

#[test]
fn borrowed_report_plot_matches_selected_matrix_bits_for_all_chart_configurations() {
    let names = ["label", "unused", "amount", "group", "amount", "other"];
    let rows = vec![
        vec![json!("a"), json!({"unused": 1}), json!(i64::MAX), json!("组"), json!(9007199254740993i64), json!("-0")],
        vec![json!("a"), json!(false), json!(i64::MIN), json!("组"), Value::Null, json!("Infinity")],
        vec![json!("a"), json!([]), json!(1), json!("组")], // missing last duplicate amount
        vec![Value::Null, json!(2), json!(3), json!("x"), json!(-0.0), json!("NaN")],
        vec![json!("b"), json!(2), json!(3), json!("x"), json!(true), json!({"nested": [null, 2]})],
        vec![json!("a\0b"), Value::Null, json!(3), json!(false), json!([1, 2]), json!(5)],
        vec![json!({"nested": true}), json!(0), Value::Null, json!(""), json!(" 3.25 "), Value::Null],
        vec![],
    ];
    let unchanged = rows.clone();
    for kind in ChartType::ALL {
        for aggregation in [AggregationType::None, AggregationType::Sum, AggregationType::Avg,
            AggregationType::Count, AggregationType::Min, AggregationType::Max, AggregationType::DistinctCount] {
            for sort in [ChartSortBy::None, ChartSortBy::XAsc, ChartSortBy::XDesc,
                ChartSortBy::YAsc, ChartSortBy::YDesc] {
                for grouping in [None, Some("group")] {
                    for x in [None, Some("label"), Some("missing")] {
                        let config = ChartConfig {
                            chart_type: kind, aggregation, sort_by: sort,
                            group_by: grouping.map(str::to_owned),
                            x_axis: x.map(str::to_owned),
                            y_axes: vec!["amount".into(), "other".into()],
                            time_domain: Some((1.0, 2.0)), time_ticks: Some(vec![-0.0, 2.0]),
                            ..ChartConfig::default()
                        };
                        let old = old_selected_matrix(&names, &rows, &config);
                        let new = transform_report_rows(names.iter().copied(), &rows, &config);
                        assert_plot_bits(&old, &new, &config);
                    }
                }
            }
        }
    }
    assert_eq!(rows, unchanged);
    let capped = (0..=MAX_CHART_ROWS)
        .map(|index| vec![json!(format!("label-{index}")), json!(index)])
        .collect::<Vec<_>>();
    let mut config = config();
    config.time_ticks = Some(vec![]);
    let old = old_selected_matrix(&["label", "amount"], &capped, &config);
    let new = transform_report_rows(["label", "amount"].into_iter(), &capped, &config);
    assert_plot_bits(&old, &new, &config);
    assert_eq!(new.data.len(), MAX_CHART_ROWS);
    assert_eq!(new.data.last().unwrap().get("amount"), Some(&ChartValue::Number(999.0)));
    assert_eq!(config.time_ticks, Some(vec![]));
}

#[test]
fn recorded_plot_matches_legacy_projection_with_sparse_cells_and_unused_payload() {
    let run = report(
        &["label", "unused", "amount", "group"],
        vec![
            vec![json!("a"), json!({"unused": 1}), Value::Null, json!("X")],
            vec![json!("a"), json!({"unused": 3})],
            vec![json!("b"), json!([1, 2, 3]), json!("3.5"), json!("X")],
            vec![json!("c"), json!(false), json!(2), json!("Y")],
            vec![json!("c"), json!(3), json!(2), json!("Y")],
        ],
    );
    let source_rows = run.rows.as_ptr();
    for grouping in [false, true] {
        for aggregation in [
            AggregationType::DistinctCount,
            AggregationType::None,
            AggregationType::Sum,
        ] {
            let mut config = config();
            config.aggregation = aggregation;
            config.sort_by = ChartSortBy::YDesc;
            config.group_by = grouping.then(|| "group".into());
            let projected =
                packed_report_plot(run.columns.iter().map(String::as_str), &run.rows, &config)
                    .unwrap();
            assert_eq!(projected, baseline(&run, &config));
            if !grouping && aggregation == AggregationType::DistinctCount {
                let row = projected
                    .data
                    .iter()
                    .find(|row| row.get("label") == Some(&ChartValue::Text("a".into())))
                    .unwrap();
                assert_eq!(
                    row.get("amount"),
                    Some(&ChartValue::Number(1.0)),
                    "explicit null counts once; the absent cell is still absent"
                );
            }
        }
    }
    assert_eq!(run.rows.as_ptr(), source_rows);
    assert_eq!(run.rows[1].len(), 2);
}

#[test]
fn recorded_plot_keeps_the_real_states_and_never_chooses_a_replacement_axis() {
    for names in [&["label"][..], &["label", "amount", "amount"][..]] {
        let run = report(names, vec![]);
        assert_eq!(
            packed_report_plot(run.columns.iter().map(String::as_str), &run.rows, &config()),
            Err(ChartEmptyReason::NoConfig)
        );
    }
    let empty = report(&["label", "amount"], vec![]);
    assert_eq!(
        packed_report_plot(
            empty.columns.iter().map(String::as_str),
            &empty.rows,
            &config()
        ),
        Ok(TransformResult::default())
    );
    let non_numeric = report(
        &["label", "amount"],
        vec![vec![json!("a"), json!({"a": 1})]],
    );
    assert_eq!(
        packed_report_plot(
            non_numeric.columns.iter().map(String::as_str),
            &non_numeric.rows,
            &config()
        ),
        Err(ChartEmptyReason::NoNumericField)
    );
}

#[test]
fn mounted_recorded_table_preserves_exact_json_glyphs_and_reports_truncation() {
    fn render(run: &WidgetRun, _: &mut Cx<WidgetRun>) -> El {
        super::super::retained_table::widget_run_table(run, &kit(false))
    }
    let mut run = report(
        &["quantity", "caption", "missing", "ratio"],
        vec![vec![
            json!(i64::MAX),
            json!("标签一"),
            Value::Null,
            json!(-0.0),
        ]],
    );
    run.row_count = 2048;
    let bytes = run.rows.as_ptr();
    let mut rt = Runtime::new(run, render, (960.0, 420.0), Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(0.0);
    let elements = rt.elements();
    for (ordinal, expected) in ["9223372036854775807", "标签一", "NULL", "-0.0"]
        .into_iter()
        .enumerate()
    {
        let key = format!("dashboard-exact-cell-0-{ordinal}");
        let cell = elements
            .iter()
            .find(|el| el.key.as_deref() == Some(&key))
            .unwrap();
        assert_eq!(cell.text.as_deref(), Some(expected));
    }
    assert_eq!(rt.state.rows.as_ptr(), bytes);
    assert!(rt.find("dashboard-exact-truncated").is_some());
    assert!(elements
        .iter()
        .all(|el| !matches!(el.text.as_deref(), Some("INTEGER" | "DOUBLE" | "TEXT"))));
}

#[test]
fn mounted_recorded_chart_uses_the_saved_binding_without_altering_the_capture() {
    type Chart = (WidgetRun, Option<ChartConfig>);
    fn render((run, config): &Chart, _: &mut Cx<Chart>) -> El {
        widget_run_chart(run, config.as_ref(), false)
    }
    let run = report(&["label", "amount"], vec![vec![json!("a"), json!(7)]]);
    let captured_rows = run.rows.as_ptr();
    let mut rt = Runtime::new(
        (run, Some(config())),
        render,
        (960.0, 420.0),
        Env::new(false, 1.0),
    );
    rt.frame(0.0);
    rt.frame(0.0);
    assert!(rt.find("dashboard-recorded-chart").is_some());
    assert!(rt.find("chart-empty-state").is_none());
    rt.update(|state, _| state.1 = None);
    rt.frame(0.0);
    rt.settle_all();
    assert!(rt.find("chart-empty-state-text").is_some());
    assert!(rt.elements().iter().any(|element| {
        element.key.as_deref() == Some("chart-empty-state-text")
            && element.text.as_deref()
                == Some(crate::i18n::t(ChartEmptyReason::NoConfig.message_key()))
    }));
    assert_eq!(rt.state.0.rows.as_ptr(), captured_rows);
    assert_eq!(rt.state.0.rows, [vec![json!("a"), json!(7)]]);
}
