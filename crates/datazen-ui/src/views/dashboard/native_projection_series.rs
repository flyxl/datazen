//! Named integer projection presentation. No run/lease/selection controls.
use crate::ui::prelude::*;
use datazen_ui_api::{
    dashboard_types::{NativeWorkflowDashboardColumn, NativeWorkflowDashboardTable},
    native_dashboard_workflow_widget::{
        ProjectionDisplay, ProjectionPresentation, ProjectionTable,
    },
    ChartConfig, ChartType, NativeDashboardQueryChart,
};

fn valid(table: &ProjectionTable) -> bool {
    !table.series.is_empty()
        && table
            .series
            .iter()
            .all(|series| series.values.len() == table.rows.len())
}

pub(super) fn output(table: &ProjectionTable, key: String, label: Option<&str>, k: &Kit) -> El {
    let single = table.series.is_empty();
    if !single && !valid(table) {
        return text(t("dashboard.projectionSeriesUnavailable"))
            .key(key)
            .role("status")
            .color(k.c.text_muted);
    }
    let viewport = format!("{key}-viewport");
    let available = rune::memo::layout_with(&viewport, |rect| rect[2])
        .filter(|width| width.is_finite() && *width > 0.0)
        .unwrap_or(160.0);
    let names = std::iter::once(table.column.as_str())
        .chain(table.series.iter().map(|series| series.column.as_str()))
        .collect::<Vec<_>>();
    // A single value column flexes inside the scroll viewport. Named series
    // share surplus width equally after reserving their individual minima.
    let mut widths = names
        .iter()
        .map(|name| (name.len() as f32 * 8.0 + 24.0).max(112.0))
        .collect::<Vec<_>>();
    let width = if single {
        available
            .max(72.0 + table.column.len() as f32 * 8.0)
            .max(160.0)
    } else {
        let required = widths.iter().sum::<f32>() + 40.0;
        let extra = (available - required).max(0.0) / widths.len() as f32;
        for w in &mut widths {
            *w += extra;
        }
        available.max(required)
    };
    let size = |cell: El, w: f32| {
        if single {
            cell.flex_width()
        } else {
            cell.w(w).min_w(w)
        }
    };
    let mut header = row()
        .key("actual-projection-header")
        .role("row")
        .w_full()
        .h(38.0)
        .fill(k.c.layer_02)
        .border(1.0, k.c.border_base)
        .center_y()
        .sticky_top(0.0)
        .shrink()
        .child(
            k.muted_text("#", k.ty.text_xsmall)
                .role("columnheader")
                .w(40.0)
                .px(8.0),
        );
    for (index, (name, w)) in names.iter().zip(widths.iter()).enumerate() {
        header = header.child(
            size(col().role("columnheader"), *w)
                .px(8.0)
                .child(
                    typography::strong_caption(k, (*name).to_owned())
                        .key(if single {
                            "actual-projection-column".to_owned()
                        } else {
                            format!("projection-series-column-{index}")
                        })
                        .selectable(true)
                        .truncate(),
                )
                .child(typography::caption(k, "integer")),
        );
    }
    let mut grid = col()
        .key("actual-projection-table")
        .role("table")
        .w(width)
        .min_w(width)
        .border(1.0, k.c.border_base)
        .child(header);
    for (index, primary) in table.rows.iter().enumerate() {
        let stripe = if index % 2 == 0 {
            k.c.bg_base
        } else {
            k.c.layer_02
        };
        let mut line = row()
            .key(format!("projection-row-{index}"))
            .role("row")
            .w_full()
            .h(27.0)
            .shrink()
            .center_y()
            .fill(stripe)
            .child(
                k.muted_text((index + 1).to_string(), k.ty.text_xsmall)
                    .role("rowheader")
                    .w(40.0)
                    .px(8.0),
            );
        let cells =
            std::iter::once(Some(*primary)).chain(table.series.iter().map(|s| s.values[index]));
        for (column, (value, w)) in cells.zip(widths.iter()).enumerate() {
            let display = value.map_or_else(|| "NULL".to_owned(), |value| value.to_string());
            line = line.child(
                size(text(display), *w)
                    .key(if single {
                        format!("projection-value-{index}")
                    } else {
                        format!("projection-series-cell-{index}-{column}")
                    })
                    .role("cell")
                    .px(8.0)
                    .font(k.ty.text_xsmall)
                    .color(if value.is_some() {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    })
                    .selectable(true)
                    .truncate(),
            );
        }
        grid = grid.child(line);
    }
    grid.push_if(table.rows.is_empty(), || {
        text(t("dashboard.workflowProjectionOutputEmpty"))
            .role("status")
            .px(8.0)
            .color(k.c.text_muted)
    });
    layout::full_column(key)
        .flex_pane()
        .gap(4.0)
        .children(label.map(|label| typography::caption(k, label)))
        .child(layout::pane(viewport).min_w(0.0).scroll_xy().child(grid))
}

pub(super) fn fields(table: &ProjectionTable) -> Vec<String> {
    std::iter::once(table.column.clone())
        .chain(table.series.iter().map(|s| s.column.clone()))
        .collect()
}

pub(super) fn defaults(table: &ProjectionTable) -> ProjectionPresentation {
    ProjectionPresentation {
        display: ProjectionDisplay::Table,
        x_axis: (!table.series.is_empty()).then(|| table.column.clone()),
        y_axes: if table.series.is_empty() {
            vec![table.column.clone()]
        } else {
            table.series.iter().map(|s| s.column.clone()).collect()
        },
    }
}

fn configured_model(
    table: &ProjectionTable,
    choice: &ProjectionPresentation,
) -> Option<NativeDashboardQueryChart> {
    let fields = fields(table);
    if choice.y_axes.is_empty()
        || !table
            .series
            .iter()
            .all(|s| s.values.len() == table.rows.len())
        || choice
            .x_axis
            .as_ref()
            .is_some_and(|name| !fields.contains(name))
        || !choice.y_axes.iter().all(|name| fields.contains(name))
    {
        return None;
    }
    let cell = |row: usize, column: &str| {
        if column == table.column {
            Some(table.rows[row])
        } else {
            table
                .series
                .iter()
                .find(|s| s.column == column)
                .and_then(|s| s.values[row])
        }
    };
    // Use an internal abscissa key so X and Y may both use the primary
    // key (or any other selected field) without overwriting actual values.
    let mut x_key = String::from("__projection_x");
    while fields.contains(&x_key) {
        x_key.push('_');
    }
    let column = |name: &str, data_type: &str, nullable| NativeWorkflowDashboardColumn {
        name: name.to_owned(),
        data_type: data_type.into(),
        nullable,
    };
    let columns = std::iter::once(column(&x_key, "TEXT", false))
        .chain(
            choice
                .y_axes
                .iter()
                .map(|name| column(name, "INTEGER", true)),
        )
        .collect();
    let rows = (0..table.rows.len())
        .map(|row| {
            let x = match choice.x_axis.as_deref() {
                Some(name) => cell(row, name).map_or_else(|| "NULL".to_owned(), |v| v.to_string()),
                None => row.to_string(),
            };
            let mut values = vec![serde_json::Value::String(x)];
            for name in &choice.y_axes {
                let value = cell(row, name);
                if value.is_some_and(|v| ((v as f64) as i128) != i128::from(v)) {
                    return None;
                }
                values.push(value.map_or(serde_json::Value::Null, Into::into));
            }
            Some(values)
        })
        .collect::<Option<Vec<_>>>()?;
    Some(NativeDashboardQueryChart {
        preferred_display: choice.display,
        config: ChartConfig {
            chart_type: ChartType::Bar,
            x_axis: Some(x_key),
            y_axes: choice.y_axes.clone(),
            ..ChartConfig::default()
        },
        table: NativeWorkflowDashboardTable {
            columns,
            rows,
            truncated: false,
        },
        config_revision: None,
    })
}

#[cfg(test)]
fn chart_model(table: &ProjectionTable) -> Option<NativeDashboardQueryChart> {
    configured_model(table, &defaults(table))
}

pub(super) fn chart(
    table: &ProjectionTable,
    key: String,
    choice: &ProjectionPresentation,
    dark: bool,
    k: &Kit,
) -> El {
    let container = layout::full_column(key).flex_pane();
    let Some(model) = configured_model(table, choice) else {
        return container.child(
            text(t("dashboard.projectionSeriesChartUnavailable"))
                .role("status")
                .color(k.c.text_muted),
        );
    };
    let labels = row()
        .key("projection-series-axes")
        .role("status")
        .w_full()
        .child(
            typography::caption(
                k,
                format!(
                    "X: {}  ·  Y: {}",
                    choice
                        .x_axis
                        .as_deref()
                        .unwrap_or_else(|| t("chart.autoIndex")),
                    model.config.y_axes.join(", ")
                ),
            )
            .selectable(true)
            .truncate(),
        );
    container
        .child(labels)
        .child(super::query_result_chart::mount_retained(
            &model, dark, None,
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use datazen_ui_api::native_dashboard_workflow_widget::ProjectionNumericSeries;

    #[test]
    fn projection_table_preserves_keys_and_distinguishes_missing_values() {
        fn view(model: &ProjectionTable, _: &mut rune::Cx<ProjectionTable>) -> El {
            output(model, "projection".into(), None, crate::ui::kit::kit(false))
        }
        let mut model = ProjectionTable {
            column: "id".into(),
            rows: vec![1, 2],
            series: Vec::new(),
        };
        for named in [false, true] {
            if named {
                model.series.push(ProjectionNumericSeries {
                    column: "amount".into(),
                    values: vec![None, Some(0)],
                });
            }
            let mut rt = rune::Runtime::new(
                model.clone(),
                view,
                (480.0, 240.0),
                rune::Env::new(false, 1.0),
            );
            for _ in 0..4 {
                rt.frame(0.02);
            }
            let elements = rt.elements();
            let visible = |key: &str| {
                elements
                    .iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                    .and_then(|e| e.text.as_deref())
            };
            if named {
                assert_eq!(visible("projection-series-column-1"), Some("amount"));
                assert_eq!(visible("projection-series-cell-0-1"), Some("NULL"));
                assert_eq!(visible("projection-series-cell-1-1"), Some("0"));
            } else {
                assert_eq!(visible("actual-projection-column"), Some("id"));
                assert_eq!(visible("projection-value-0"), Some("1"));
                assert_eq!(visible("projection-value-1"), Some("2"));
            }
        }
    }

    #[test]
    fn named_projection_chart_keeps_exact_x_and_null_distinct_from_zero() {
        let mut projection = ProjectionTable {
            column: "id".into(),
            rows: vec![2, i64::MAX],
            series: vec![
                ProjectionNumericSeries {
                    column: "amount".into(),
                    values: vec![None, Some(-4)],
                },
                ProjectionNumericSeries {
                    column: "fee".into(),
                    values: vec![Some(0), Some(12)],
                },
            ],
        };
        let chart = chart_model(&projection).unwrap();
        assert_eq!(chart.config.x_axis.as_deref(), Some("__projection_x"));
        assert_eq!(chart.config.y_axes, vec!["amount", "fee"]);
        assert_eq!(
            chart.table.rows[0],
            vec![
                serde_json::json!("2"),
                serde_json::Value::Null,
                serde_json::json!(0)
            ]
        );
        assert_eq!(
            chart.table.rows[1][0],
            serde_json::json!(i64::MAX.to_string())
        );
        assert_eq!(chart.table.rows[1][1], serde_json::json!(-4));
        let mut choice = defaults(&projection);
        choice.x_axis = None;
        choice.y_axes = vec!["amount".into(), "fee".into()];
        assert_eq!(
            configured_model(&projection, &choice).unwrap().table.rows[1][0],
            serde_json::json!("1")
        );
        choice.x_axis = Some("id".into());
        choice.y_axes = vec!["id".into(), "fee".into()];
        let mut chartable_ids = projection.clone();
        chartable_ids.rows = vec![2, 3];
        assert_eq!(
            configured_model(&chartable_ids, &choice)
                .unwrap()
                .table
                .rows[0],
            vec![
                serde_json::json!("2"),
                serde_json::json!(2),
                serde_json::json!(0)
            ]
        );
        projection.series[0].values[0] = Some(i64::MAX);
        assert!(
            chart_model(&projection).is_none(),
            "do not round actual values onto chart"
        );
        projection.series[0].values.pop();
        assert!(
            chart_model(&projection).is_none(),
            "do not synthesize missing cells"
        );
    }
}
