
use std::{borrow::Cow, collections::HashMap};

use crate::components::chart::chart_canvas::{
    AggregationType, ChartConfig, ChartDataPoint, ChartSort, ChartType, ChartValue,
};
use crate::components::chart::chart_view::{StatementCell, StatementResult, TransformResult};
use crate::components::chart::renderers::area_chart_renderer::{js_string, to_number};
use crate::components::chart::renderers::text_to_number;

const GROUP_KEY: &str = "__group__";
const INDEX_KEY: &str = "__index";
const NULL_CATEGORY: &str = "__null__";
const SERIES_SEPARATOR: &str = "·";

pub fn transform_data(result: &StatementResult, config: &ChartConfig) -> TransformResult {
    transform_rows(result.columns.iter().map(|col| col.name.as_str()), &result.rows, config)
}

pub(crate) fn transform_rows<'a>(
    columns: impl ExactSizeIterator<Item = &'a str>,
    rows: &[Vec<StatementCell>],
    config: &ChartConfig,
) -> TransformResult {
    transform_cells(
        columns,
        rows.len(),
        |row, column| rows[row].get(column).map(PlotCellRef::from),
        config,
    )
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PlotCellRef<'a> {
    Text(&'a str),
    Number(f64),
    Bool(bool),
    Null,
    NonScalar,
}

impl<'a> From<&'a StatementCell> for PlotCellRef<'a> {
    fn from(cell: &'a StatementCell) -> Self {
        match cell {
            StatementCell::Text(text) => Self::Text(text),
            StatementCell::Number(number) => Self::Number(*number),
            StatementCell::Bool(value) => Self::Bool(*value),
            StatementCell::Null => Self::Null,
            StatementCell::NonScalar => Self::NonScalar,
        }
    }
}

pub(crate) fn transform_cells<'a, 'r>(
    columns: impl ExactSizeIterator<Item = &'a str>,
    row_count: usize,
    cell: impl Fn(usize, usize) -> Option<PlotCellRef<'r>>,
    config: &ChartConfig,
) -> TransformResult {
    let mut index = HashMap::with_capacity(columns.len());
    index.extend(columns.enumerate().map(|(i, name)| (name, i)));

    let flat = if config.aggregation == AggregationType::None {
        transform_direct(row_count, &cell, &index, config)
    } else {
        transform_aggregated(row_count, &cell, &index, config)
    };

    if config.group_by.is_some() {
        pivot_by_group(&flat, config)
    } else {
        TransformResult {
            data: sort_data(flat, config),
            series_keys: config.y_axes.clone(),
        }
    }
}

fn cell_at<'a>(
    row: usize,
    cell: &impl Fn(usize, usize) -> Option<PlotCellRef<'a>>,
    index: &HashMap<&str, usize>,
    column: &str,
) -> Option<PlotCellRef<'a>> {
    index.get(column).and_then(|i| cell(row, *i))
}

fn cell_display(cell: Option<PlotCellRef<'_>>) -> String {
    match cell {
        Some(PlotCellRef::Text(s)) => s.to_owned(),
        Some(PlotCellRef::Number(n)) => js_string(n),
        Some(PlotCellRef::Bool(b)) => if b { "true" } else { "false" }.to_owned(),
        Some(PlotCellRef::Null) | None => String::new(),
        Some(PlotCellRef::NonScalar) => "[object Object]".to_owned(),
    }
}

fn cell_to_number(cell: Option<PlotCellRef<'_>>) -> Option<f64> {
    match cell {
        Some(PlotCellRef::Number(n)) => Some(n),
        Some(PlotCellRef::Text(s)) => text_to_number(s),
        _ => None,
    }
}

fn format_axis_value(cell: Option<PlotCellRef<'_>>) -> ChartValue {
    match cell {
        Some(PlotCellRef::Number(n)) => ChartValue::Number(n),
        other => ChartValue::Text(cell_display(other)),
    }
}

fn x_category(cell: Option<PlotCellRef<'_>>) -> String {
    match cell {
        Some(PlotCellRef::Null) | None => NULL_CATEGORY.to_owned(),
        Some(PlotCellRef::Text(s)) => s.to_owned(),
        Some(PlotCellRef::Number(n)) => js_string(n),
        Some(PlotCellRef::Bool(b)) => if b { "true" } else { "false" }.to_owned(),
        Some(PlotCellRef::NonScalar) => "[object Object]".to_owned(),
    }
}

fn transform_direct<'a>(
    row_count: usize,
    cell: &impl Fn(usize, usize) -> Option<PlotCellRef<'a>>,
    index: &HashMap<&str, usize>,
    config: &ChartConfig,
) -> Vec<ChartDataPoint> {
    (0..row_count)
        .map(|idx| {
            let mut point = ChartDataPoint::new();
            match &config.x_axis {
                Some(x_axis) => {
                    let x_val = cell_at(idx, cell, index, x_axis);
                    if matches!(x_val, Some(PlotCellRef::Null) | None)
                        && config.chart_type == ChartType::Scatter
                    {
                        point.insert(x_axis.clone(), ChartValue::Number(idx as f64));
                    } else {
                        point.insert(x_axis.clone(), format_axis_value(x_val));
                    }
                }
                None => {
                    point.insert(INDEX_KEY, ChartValue::Number(idx as f64));
                }
            }
            for y in &config.y_axes {
                point.insert(
                    y.clone(),
                    cell_to_number(cell_at(idx, cell, index, y))
                        .map(ChartValue::Number)
                        .unwrap_or(ChartValue::Null),
                );
            }
            if let Some(group) = &config.group_by {
                point.insert(
                    GROUP_KEY,
                    ChartValue::Text(cell_display(cell_at(idx, cell, index, group))),
                );
            }
            point
        })
        .collect()
}

fn transform_aggregated<'a>(
    row_count: usize,
    cell: &impl Fn(usize, usize) -> Option<PlotCellRef<'a>>,
    index: &HashMap<&str, usize>,
    config: &ChartConfig,
) -> Vec<ChartDataPoint> {
    let Some(x_axis) = config.x_axis.clone() else {
        return Vec::new();
    };

    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    let composite = config.group_by.clone();
    for row_index in 0..row_count {
        let x_val = x_category(cell_at(row_index, cell, index, &x_axis));
        let key = match &composite {
            Some(group) => {
                let g_val = x_category(cell_at(row_index, cell, index, group));
                format!("{x_val}\0{g_val}")
            }
            None => x_val,
        };
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push(row_index);
    }

    order
        .into_iter()
        .map(|key| {
            let (x_val, g_val) = match &composite {
                Some(_) => match key.split_once('\0') {
                    Some((x, g)) => (x.to_owned(), g.to_owned()),
                    None => (key.clone(), String::new()),
                },
                None => (key.clone(), String::new()),
            };
            let mut point = ChartDataPoint::new();
            point.insert(x_axis.clone(), ChartValue::Text(x_val));
            if composite.is_some() {
                point.insert(GROUP_KEY, ChartValue::Text(g_val));
            }
            let members = groups.remove(&key).expect("every ordered key has a group");
            for y in &config.y_axes {
                let values = members
                    .iter()
                    .map(|row_index| cell_at(*row_index, cell, index, y));
                point.insert(
                    y.clone(),
                    aggregate(values, config.aggregation)
                        .map(ChartValue::Number)
                        .unwrap_or(ChartValue::Null),
                );
            }
            point
        })
        .collect()
}

fn pivot_by_group(flat: &[ChartDataPoint], config: &ChartConfig) -> TransformResult {
    let x_key = config
        .x_axis
        .clone()
        .unwrap_or_else(|| INDEX_KEY.to_owned());

    let mut group_values: Vec<String> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for point in flat {
        let g_val = value_display(point.get(GROUP_KEY)).into_owned();
        if seen.insert(g_val.clone()) {
            group_values.push(g_val);
        }
    }

    let series_key = |g_val: &str, y: &str| {
        if config.y_axes.len() > 1 {
            format!("{g_val}{SERIES_SEPARATOR}{y}")
        } else {
            g_val.to_owned()
        }
    };

    let mut pivot_order: Vec<String> = Vec::new();
    let mut pivot: HashMap<String, ChartDataPoint> = HashMap::new();
    for point in flat {
        let x_val = value_display(point.get(&x_key)).into_owned();
        if !pivot.contains_key(&x_val) {
            let mut row = ChartDataPoint::new();
            if let Some(x) = point.get(&x_key) {
                row.insert(x_key.clone(), x.clone());
            }
            pivot.insert(x_val.clone(), row);
            pivot_order.push(x_val.clone());
        }
        let row = pivot.get_mut(&x_val).expect("the row was just inserted");
        let g_val = value_display(point.get(GROUP_KEY));
        for y in &config.y_axes {
            let key = series_key(&g_val, y);
            let value = point.get(y).cloned().unwrap_or(ChartValue::Null);
            row.insert(key, value);
        }
    }

    let series_keys: Vec<String> = group_values
        .iter()
        .flat_map(|g_val| {
            config
                .y_axes
                .iter()
                .map(|y| series_key(g_val, y))
                .collect::<Vec<_>>()
        })
        .collect();

    let data: Vec<ChartDataPoint> = pivot_order
        .into_iter()
        .map(|x_val| pivot.remove(&x_val).expect("every ordered key has a row"))
        .collect();
    TransformResult {
        data: sort_data(data, config),
        series_keys,
    }
}

fn value_display(value: Option<&ChartValue>) -> Cow<'_, str> {
    match value {
        Some(ChartValue::Text(s)) => Cow::Borrowed(s),
        Some(ChartValue::Number(n)) => Cow::Owned(js_string(*n)),
        Some(ChartValue::Null) | None => Cow::Borrowed(""),
    }
}

fn aggregate<'a>(
    values: impl ExactSizeIterator<Item = Option<PlotCellRef<'a>>>,
    aggregation: AggregationType,
) -> Option<f64> {
    match aggregation {
        AggregationType::Count => return Some(values.len() as f64),
        AggregationType::DistinctCount => {
            let mut distinct = Vec::new();
            for value in values.flatten() {
                if !distinct.contains(&value) {
                    distinct.push(value);
                }
            }
            return Some(distinct.len() as f64);
        }
        _ => {}
    }
    let mut nums = values.filter_map(cell_to_number);
    let first = nums.next()?;
    let nums = std::iter::once(first).chain(nums);
    match aggregation {
        AggregationType::Sum => Some(nums.sum()),
        AggregationType::Avg => {
            let mut len = 0usize;
            let sum: f64 = nums.inspect(|_| len += 1).sum();
            Some(sum / len as f64)
        }
        AggregationType::Min => Some(nums.fold(f64::INFINITY, f64::min)),
        AggregationType::Max => Some(nums.fold(f64::NEG_INFINITY, f64::max)),
        AggregationType::None | AggregationType::Count | AggregationType::DistinctCount => None,
    }
}

fn sort_data(data: Vec<ChartDataPoint>, config: &ChartConfig) -> Vec<ChartDataPoint> {
    if config.sort_by == ChartSort::None {
        return data;
    }
    let x_key = config.x_axis.as_deref().unwrap_or(INDEX_KEY);
    let Some(y_key) = config.y_axes.first() else {
        return data;
    };

    let compare_x = |a: &ChartDataPoint, b: &ChartDataPoint| {
        value_display(a.get(x_key)).cmp(&value_display(b.get(x_key)))
    };
    let y_of = |point: &ChartDataPoint| {
        to_number(point.get(y_key).unwrap_or(&ChartValue::Null)).unwrap_or(0.0)
    };

    let mut data = data;
    match config.sort_by {
        ChartSort::XAsc => data.sort_by(compare_x),
        ChartSort::XDesc => data.sort_by(|a, b| compare_x(b, a)),
        ChartSort::YAsc => data.sort_by(|a, b| {
            y_of(a)
                .partial_cmp(&y_of(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
        ChartSort::YDesc => data.sort_by(|a, b| {
            y_of(b)
                .partial_cmp(&y_of(a))
                .unwrap_or(std::cmp::Ordering::Equal)
        }),
        ChartSort::None => {}
    }
    data
}

#[cfg(test)]
mod transform_tests {
    use super::*;
    use crate::components::chart::chart_canvas::ChartType;
    use crate::components::chart::chart_view::{ColumnInfo, StatementCell};

    fn result(columns: &[&str], rows: Vec<Vec<StatementCell>>) -> StatementResult {
        StatementResult {
            columns: columns
                .iter()
                .map(|name| ColumnInfo {
                    name: (*name).to_owned(),
                    data_type: String::new(),
                })
                .collect(),
            rows,
        }
    }

    fn num(n: f64) -> StatementCell {
        StatementCell::Number(n)
    }
    fn text(s: &str) -> StatementCell {
        StatementCell::Text(s.to_owned())
    }

    fn config(x: Option<&str>, ys: &[&str], aggregation: AggregationType) -> ChartConfig {
        ChartConfig {
            x_axis: x.map(str::to_owned),
            y_axes: ys.iter().map(|s| (*s).to_owned()).collect(),
            aggregation,
            ..ChartConfig::default()
        }
    }

    fn x_of(point: &ChartDataPoint) -> String {
        point
            .get("x")
            .map(|v| value_display(Some(v)))
            .unwrap_or_default()
            .into_owned()
    }

    #[test]
    fn direct_transform_maps_x_and_ys() {
        let res = result(
            &["x", "y"],
            vec![vec![text("a"), num(1.0)], vec![text("b"), num(2.5)]],
        );
        let cfg = config(Some("x"), &["y"], AggregationType::None);
        let out = transform_data(&res, &cfg);
        assert_eq!(out.series_keys, vec!["y".to_owned()]);
        assert_eq!(out.data.len(), 2);
        assert_eq!(x_of(&out.data[0]), "a");
        assert_eq!(out.data[0].get("y"), Some(&ChartValue::Number(1.0)));
        assert_eq!(out.data[1].get("y"), Some(&ChartValue::Number(2.5)));
    }

    #[test]
    fn no_x_axis_uses_the_index_key() {
        let res = result(&["y"], vec![vec![num(3.0)], vec![num(4.0)]]);
        let cfg = config(None, &["y"], AggregationType::None);
        let out = transform_data(&res, &cfg);
        assert_eq!(out.data[0].get("__index"), Some(&ChartValue::Number(0.0)));
        assert_eq!(out.data[1].get("__index"), Some(&ChartValue::Number(1.0)));
    }

    #[test]
    fn scatter_null_x_becomes_the_row_index() {
        let res = result(
            &["x", "y"],
            vec![
                vec![StatementCell::Null, num(1.0)],
                vec![text("b"), num(2.0)],
            ],
        );
        let mut cfg = config(Some("x"), &["y"], AggregationType::None);
        cfg.chart_type = ChartType::Scatter;
        let out = transform_data(&res, &cfg);
        assert_eq!(out.data[0].get("x"), Some(&ChartValue::Number(0.0)));
        assert_eq!(out.data[1].get("x"), Some(&ChartValue::Text("b".into())));

        let mut cfg = config(Some("x"), &["y"], AggregationType::None);
        cfg.chart_type = ChartType::Bar;
        let out = transform_data(&res, &cfg);
        assert_eq!(out.data[0].get("x"), Some(&ChartValue::Text(String::new())));
    }

    #[test]
    fn aggregation_groups_by_x_in_first_appearance_order() {
        let res = result(
            &["x", "y"],
            vec![
                vec![text("b"), num(1.0)],
                vec![text("a"), num(2.0)],
                vec![text("b"), num(3.0)],
            ],
        );
        let cfg = config(Some("x"), &["y"], AggregationType::Sum);
        let out = transform_data(&res, &cfg);
        assert_eq!(out.series_keys, vec!["y".to_owned()]);
        assert_eq!(
            out.data.iter().map(x_of).collect::<Vec<_>>(),
            vec!["b".to_owned(), "a".to_owned()],
            "insertion order, not sorted"
        );
        assert_eq!(out.data[0].get("y"), Some(&ChartValue::Number(4.0)));
        assert_eq!(out.data[1].get("y"), Some(&ChartValue::Number(2.0)));
    }

    #[test]
    fn null_x_groups_under_the_literal_category() {
        let res = result(
            &["x", "y"],
            vec![
                vec![StatementCell::Null, num(1.0)],
                vec![StatementCell::Null, num(2.0)],
            ],
        );
        let cfg = config(Some("x"), &["y"], AggregationType::Count);
        let out = transform_data(&res, &cfg);
        assert_eq!(x_of(&out.data[0]), "__null__");
        assert_eq!(out.data[0].get("y"), Some(&ChartValue::Number(2.0)));
    }

    #[test]
    fn aggregate_reducers_match_the_react_table() {
        let agg = |vals: Vec<StatementCell>, aggregation: AggregationType| {
            aggregate(vals.iter().map(|cell| Some(PlotCellRef::from(cell))), aggregation)
        };
        let nums = vec![num(1.0), num(3.0), num(2.0)];
        assert_eq!(agg(nums.clone(), AggregationType::Sum), Some(6.0));
        assert_eq!(agg(nums.clone(), AggregationType::Avg), Some(2.0));
        assert_eq!(agg(nums.clone(), AggregationType::Min), Some(1.0));
        assert_eq!(agg(nums.clone(), AggregationType::Max), Some(3.0));
        assert_eq!(agg(nums.clone(), AggregationType::Count), Some(3.0));
        let with_nulls = vec![num(1.0), StatementCell::Null, text("x")];
        assert_eq!(agg(with_nulls.clone(), AggregationType::Count), Some(3.0));
        assert_eq!(agg(with_nulls.clone(), AggregationType::Sum), Some(1.0));
        let distinct = vec![text("a"), text("a"), text("b")];
        assert_eq!(
            agg(distinct.clone(), AggregationType::DistinctCount),
            Some(2.0)
        );
        let distinct_nums = vec![num(1.0), num(1.0), num(2.0)];
        assert_eq!(
            agg(distinct_nums.clone(), AggregationType::DistinctCount),
            Some(2.0)
        );
        let empty = vec![StatementCell::Null, text("x")];
        assert_eq!(agg(empty.clone(), AggregationType::Sum), None);
        assert_eq!(agg(empty.clone(), AggregationType::Min), None);
        assert_eq!(agg(nums.clone(), AggregationType::None), None);
    }

    #[test]
    fn group_by_pivots_one_series_per_group() {
        let res = result(
            &["x", "y", "g"],
            vec![
                vec![text("a"), num(1.0), text("g1")],
                vec![text("a"), num(2.0), text("g2")],
                vec![text("b"), num(3.0), text("g1")],
            ],
        );
        let mut cfg = config(Some("x"), &["y"], AggregationType::None);
        cfg.group_by = Some("g".to_owned());
        let out = transform_data(&res, &cfg);
        assert_eq!(out.series_keys, vec!["g1".to_owned(), "g2".to_owned()]);
        assert_eq!(out.data.len(), 2);
        assert_eq!(x_of(&out.data[0]), "a");
        assert_eq!(out.data[0].get("g1"), Some(&ChartValue::Number(1.0)));
        assert_eq!(out.data[0].get("g2"), Some(&ChartValue::Number(2.0)));
        assert_eq!(out.data[1].get("g1"), Some(&ChartValue::Number(3.0)));
        assert_eq!(out.data[1].get("g2"), None);
    }

    #[test]
    fn two_y_axes_compose_the_series_key() {
        let res = result(
            &["x", "y1", "y2", "g"],
            vec![
                vec![text("a"), num(1.0), num(10.0), text("g1")],
                vec![text("a"), num(2.0), num(20.0), text("g2")],
            ],
        );
        let mut cfg = config(Some("x"), &["y1", "y2"], AggregationType::None);
        cfg.group_by = Some("g".to_owned());
        let out = transform_data(&res, &cfg);
        assert_eq!(
            out.series_keys,
            vec![
                "g1·y1".to_owned(),
                "g1·y2".to_owned(),
                "g2·y1".to_owned(),
                "g2·y2".to_owned()
            ]
        );
        assert_eq!(out.data[0].get("g1·y1"), Some(&ChartValue::Number(1.0)));
        assert_eq!(out.data[0].get("g2·y2"), Some(&ChartValue::Number(20.0)));
    }

    #[test]
    fn aggregated_group_by_pivots_composite_categories() {
        let res = result(
            &["x", "y", "g"],
            vec![
                vec![text("a"), num(1.0), text("g1")],
                vec![text("a"), num(2.0), text("g1")],
                vec![text("a"), num(3.0), text("g2")],
                vec![text("b"), num(4.0), text("g1")],
            ],
        );
        let mut cfg = config(Some("x"), &["y"], AggregationType::Sum);
        cfg.group_by = Some("g".to_owned());
        let out = transform_data(&res, &cfg);
        assert_eq!(out.data.len(), 2);
        assert_eq!(out.data[0].get("g1"), Some(&ChartValue::Number(3.0)));
        assert_eq!(out.data[0].get("g2"), Some(&ChartValue::Number(3.0)));
        assert_eq!(out.data[1].get("g1"), Some(&ChartValue::Number(4.0)));
        assert_eq!(out.data[1].get("g2"), None);
    }

    #[test]
    fn sorts_match_the_react_comparators() {
        let res = result(
            &["x", "y"],
            vec![
                vec![text("c"), num(3.0)],
                vec![text("a"), num(1.0)],
                vec![text("b"), num(2.0)],
            ],
        );
        let mut cfg = config(Some("x"), &["y"], AggregationType::None);
        cfg.sort_by = ChartSort::XAsc;
        let out = transform_data(&res, &cfg);
        assert_eq!(
            out.data.iter().map(x_of).collect::<Vec<_>>(),
            vec!["a", "b", "c"]
        );
        cfg.sort_by = ChartSort::XDesc;
        let out = transform_data(&res, &cfg);
        assert_eq!(
            out.data.iter().map(x_of).collect::<Vec<_>>(),
            vec!["c", "b", "a"]
        );
        cfg.sort_by = ChartSort::YDesc;
        let out = transform_data(&res, &cfg);
        assert_eq!(
            out.data
                .iter()
                .map(|p| p
                    .get("y")
                    .map(|v| value_display(Some(v)))
                    .unwrap_or_default())
                .collect::<Vec<_>>(),
            vec!["3", "2", "1"]
        );
        cfg.sort_by = ChartSort::YAsc;
        let out = transform_data(&res, &cfg);
        assert_eq!(
            out.data
                .iter()
                .map(|p| p
                    .get("y")
                    .map(|v| value_display(Some(v)))
                    .unwrap_or_default())
                .collect::<Vec<_>>(),
            vec!["1", "2", "3"]
        );
    }

    #[test]
    fn numeric_strings_coerce_and_fail_like_js() {
        let res = result(
            &["x", "y"],
            vec![
                vec![text("a"), text("2")],
                vec![text("b"), text("abc")],
                vec![text("c"), StatementCell::Null],
                vec![text("d"), StatementCell::Bool(true)],
            ],
        );
        let cfg = config(Some("x"), &["y"], AggregationType::Sum);
        let out = transform_data(&res, &cfg);
        assert_eq!(out.data.len(), 4);
        assert_eq!(out.data[0].get("y"), Some(&ChartValue::Number(2.0)));
        assert_eq!(out.data[1].get("y"), Some(&ChartValue::Null));
    }
}

#[cfg(test)]
mod aggregate_tests;

#[cfg(test)]
mod sort_tests;
