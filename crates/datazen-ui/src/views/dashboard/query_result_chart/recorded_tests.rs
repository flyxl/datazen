use super::*;
use crate::components::chart::chart_view::ColumnInfo;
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

// The old transform path receives all columns and an owned StatementResult.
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
    // A host delivery changes state through Runtime::update, dirtying the view.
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
