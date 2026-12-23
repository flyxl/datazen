//! Named integer projection presentation. No run/lease/selection controls.
use datazen_ui_api::{
    dashboard_types::{NativeWorkflowDashboardColumn, NativeWorkflowDashboardTable},
    native_dashboard_workflow_widget::{
        ProjectionDisplay, ProjectionPresentation, ProjectionTable,
    },
    ChartConfig, ChartType, NativeDashboardQueryChart,
};
use rune::{col, row, text, El};
use rune_kit::Kit;

use crate::i18n::t;

fn valid(table: &ProjectionTable) -> bool {
    !table.series.is_empty()
        && table
            .series
            .iter()
            .all(|series| series.values.len() == table.rows.len())
}

pub(super) fn output(table: &ProjectionTable, key: String, label: Option<&str>, k: &Kit) -> El {
    if !valid(table) {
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
    let minimums = names
        .iter()
        .map(|name| (name.len() as f32 * 8.0 + 24.0).max(112.0))
        .collect::<Vec<_>>();
    let required = minimums.iter().sum::<f32>() + 40.0;
    let width = available.max(required);
    let widths = minimums
        .into_iter()
        .map(|w| w + (width - required) / names.len() as f32)
        .collect::<Vec<_>>();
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
            text("#")
                .role("columnheader")
                .w(40.0)
                .px(8.0)
                .font(k.ty.text_xsmall)
                .color(k.c.text_muted),
        );
    for (index, (name, w)) in names.iter().zip(widths.iter()).enumerate() {
        header = header.child(
            col()
                .role("columnheader")
                .w(*w)
                .min_w(*w)
                .px(8.0)
                .child(
                    text((*name).to_owned())
                        .key(format!("projection-series-column-{index}"))
                        .font(k.ty.text_xsmall_medium)
                        .color(k.c.text_base)
                        .selectable(true)
                        .truncate(),
                )
                .child(text("integer").font(k.ty.text_xsmall).color(k.c.text_muted)),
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
                text((index + 1).to_string())
                    .role("rowheader")
                    .w(40.0)
                    .px(8.0)
                    .font(k.ty.text_xsmall)
                    .color(k.c.text_muted),
            );
        let cells =
            std::iter::once(Some(*primary)).chain(table.series.iter().map(|s| s.values[index]));
        for (column, (value, w)) in cells.zip(widths.iter()).enumerate() {
            let display = value.map_or_else(|| "NULL".to_owned(), |value| value.to_string());
            line = line.child(
                text(display)
                    .key(format!("projection-series-cell-{index}-{column}"))
                    .role("cell")
                    .w(*w)
                    .min_w(*w)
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
    if table.rows.is_empty() {
        grid = grid.child(
            text(t("dashboard.workflowProjectionOutputEmpty"))
                .role("status")
                .px(8.0)
                .color(k.c.text_muted),
        );
    }
    col()
        .key(key)
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .gap(4.0)
        .children(label.map(|label| text(label).font(k.ty.text_xsmall).color(k.c.text_muted)))
        .child(
            col()
                .key(viewport)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .min_w(0.0)
                .scroll_xy()
                .child(grid),
        )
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
    let container = col().key(key).w_full().min_h(0.0).min_w(0.0).grow(1.0);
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
            text(format!(
                "X: {}  ·  Y: {}",
                choice
                    .x_axis
                    .as_deref()
                    .unwrap_or_else(|| t("chart.autoIndex")),
                model.config.y_axes.join(", ")
            ))
            .font(k.ty.text_xsmall)
            .color(k.c.text_muted)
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
