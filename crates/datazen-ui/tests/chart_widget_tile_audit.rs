//! Chart predicates and run conversions used by dashboard history.
use datazen_ui::components::chart::chart_canvas::{
    ChartConfig, ChartDataPoint, ChartType, ChartValue as CanvasValue,
};
use datazen_ui::support::chart_field_inference::ChartValue;
use datazen_ui::views::dashboard::chart_widget_tile::{
    has_renderable_chart, run_fields, widget_run_to_chart_result, ChartWidgetVm, TileViewMode,
    WidgetRunStatus, WidgetRunVm,
};

fn widget() -> ChartWidgetVm {
    ChartWidgetVm {
        id: "w1".to_owned(),
        title: "Sales Chart".to_owned(),
        view_mode: TileViewMode::Chart,
        chart_config: Some(ChartConfig {
            chart_type: ChartType::Bar,
            x_axis: Some("category".to_owned()),
            y_axes: vec!["amount".to_owned()],
            ..Default::default()
        }),
        enabled: true,
    }
}

fn ok_run() -> WidgetRunVm {
    WidgetRunVm {
        status: WidgetRunStatus::Ok,
        error: None,
        row_count: 2,
        columns: vec!["category".to_owned(), "amount".to_owned()],
        rows: vec![
            vec![
                ChartValue::String("Alpha".to_owned()),
                ChartValue::Number(100.0),
            ],
            vec![
                ChartValue::String("Beta".to_owned()),
                ChartValue::Number(200.0),
            ],
        ],
        alert_fired: false,
    }
}

/// The transform seam's delivery: two points shaped like the run above.
fn seam_points() -> Vec<ChartDataPoint> {
    vec![
        ChartDataPoint::new()
            .with("category", CanvasValue::Text("Alpha".to_owned()))
            .with("amount", CanvasValue::Number(100.0)),
        ChartDataPoint::new()
            .with("category", CanvasValue::Text("Beta".to_owned()))
            .with("amount", CanvasValue::Number(200.0)),
    ]
}

#[test]
fn has_renderable_chart_is_reacts_predicate() {
    let points = seam_points();
    let mut config = widget().chart_config.unwrap();
    assert!(
        has_renderable_chart(Some(points.as_slice()), &config),
        "data + one y axis renders"
    );
    assert!(
        !has_renderable_chart(None, &config),
        "React's chartData null renders nothing"
    );
    config.y_axes.clear();
    assert!(
        !has_renderable_chart(Some(points.as_slice()), &config),
        "no y axes renders nothing"
    );
    config.y_axes.push("amount".to_owned());
    assert!(
        !has_renderable_chart(Some(&[]), &config),
        "empty data renders nothing"
    );
}

#[test]
fn widget_run_to_chart_result_types_columns_unknown_and_passes_rows() {
    let result = widget_run_to_chart_result(&ok_run());
    assert_eq!(result.columns.len(), 2);
    assert_eq!(result.columns[0].name, "category");
    assert_eq!(result.columns[0].data_type, "unknown");
    assert_eq!(result.columns[1].name, "amount");
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.rows[0][0], ChartValue::String("Alpha".to_owned()));
    assert_eq!(result.rows[1][1], ChartValue::Number(200.0));
}

#[test]
fn run_fields_infers_the_runs_columns() {
    let fields = run_fields(&ok_run());
    assert_eq!(fields.len(), 2, "one field per run column");
    assert_eq!(fields[0].name, "category");
    assert_eq!(fields[1].name, "amount");
    // React's try/catch arm ([]) is unreachable here: an empty run has no
    // columns, hence no fields, which is the same observable outcome.
    let mut empty = ok_run();
    empty.columns.clear();
    empty.rows.clear();
    assert!(run_fields(&empty).is_empty());
}
