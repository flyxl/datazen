
use std::collections::HashMap;

use crate::support::chart_field_inference::ChartValue;

pub const STROKE_DASH_PATTERNS: [Option<&str>; 6] = [
    None,
    Some("8 4"),
    Some("2 4"),
    Some("8 4 2 4"),
    Some("12 4"),
    Some("4 4"),
];

const OVERLAP_RATIO: f64 = 0.05;

pub type ChartSeriesPoint = HashMap<String, ChartValue>;

pub fn js_number(value: &ChartValue) -> Option<f64> {
    match value {
        ChartValue::Null => Some(0.0),
        ChartValue::Bool(true) => Some(1.0),
        ChartValue::Bool(false) => Some(0.0),
        ChartValue::Number(v) if v.is_finite() => Some(*v),
        ChartValue::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Some(0.0)
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        _ => None,
    }
}

pub fn build_overlap_dash_map(
    data: &[ChartSeriesPoint],
    y_axes: &[String],
) -> HashMap<String, Option<&'static str>> {
    dash_map(data, y_axes, &STROKE_DASH_PATTERNS, |row, key| {
        row.get(key).and_then(js_number)
    })
}

pub(crate) fn dash_map<Row, Pattern: Copy, Map>(
    data: &[Row],
    axes: &[String],
    patterns: &[Option<Pattern>; 6],
    value: impl Fn(&Row, &str) -> Option<f64>,
) -> Map
where
    Map: FromIterator<(String, Option<Pattern>)>,
{
    if axes.len() < 2 || data.is_empty() {
        return axes.iter().map(|key| (key.clone(), None)).collect();
    }

    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    for row in data {
        for key in axes {
            if let Some(v) = value(row, key) {
                min = min.min(v);
                max = max.max(v);
            }
        }
    }

    let range = max - min;
    let threshold = range * OVERLAP_RATIO;
    let mut overlapping = std::collections::HashSet::new();
    if range != 0.0 {
        for (i, a) in axes.iter().enumerate() {
            for b in &axes[i + 1..] {
                let separated = data.iter().any(|row| match (value(row, a), value(row, b)) {
                    (Some(left), Some(right)) => (left - right).abs() > threshold,
                    _ => false,
                });
                if !separated {
                    overlapping.insert(a);
                    overlapping.insert(b);
                }
            }
        }
    }

    let mut strokes = patterns.iter().copied().cycle();
    axes.iter()
        .map(|key| {
            let pattern = if range == 0.0 || overlapping.contains(key) {
                strokes.next().flatten()
            } else {
                None
            };
            (key.clone(), pattern)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn point(entries: &[(&str, ChartValue)]) -> ChartSeriesPoint {
        entries
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect()
    }

    fn num(v: f64) -> ChartValue {
        ChartValue::Number(v)
    }

    #[test]
    fn fewer_than_two_series_or_no_data_answer_all_solid() {
        let data = vec![point(&[("a", num(1.0))])];
        let map = build_overlap_dash_map(&data, &["a".to_owned()]);
        assert_eq!(map.get("a"), Some(&None));

        let map = build_overlap_dash_map(&[], &["a".to_owned(), "b".to_owned(), "c".to_owned()]);
        assert_eq!(map.len(), 3);
        assert!(map.values().all(|v| v.is_none()));
    }

    #[test]
    fn identical_series_dash_in_order() {
        let data = vec![point(&[("a", num(5.0)), ("b", num(5.0)), ("c", num(5.0))])];
        let map = build_overlap_dash_map(&data, &["a".to_owned(), "b".to_owned(), "c".to_owned()]);
        assert_eq!(map.get("a"), Some(&None));
        assert_eq!(map.get("b"), Some(&Some("8 4")));
        assert_eq!(map.get("c"), Some(&Some("2 4")));
    }

    #[test]
    fn widely_apart_series_stay_solid() {
        let data = vec![
            point(&[("a", num(0.0)), ("b", num(50.0))]),
            point(&[("a", num(1.0)), ("b", num(49.0))]),
        ];
        let map = build_overlap_dash_map(&data, &["a".to_owned(), "b".to_owned()]);
        assert_eq!(map.get("a"), Some(&None));
        assert_eq!(map.get("b"), Some(&None));
    }

    #[test]
    fn close_series_dash_while_a_third_stays_solid() {
        let data = vec![
            point(&[("a", num(0.0)), ("b", num(1.0)), ("c", num(90.0))]),
            point(&[("a", num(2.0)), ("b", num(3.0)), ("c", num(91.0))]),
        ];
        let map = build_overlap_dash_map(&data, &["a".to_owned(), "b".to_owned(), "c".to_owned()]);
        assert_eq!(
            map.get("a"),
            Some(&None),
            "the first overlapping series stays solid"
        );
        assert_eq!(map.get("b"), Some(&Some("8 4")));
        assert_eq!(map.get("c"), Some(&None), "the far series stays solid");
    }

    #[test]
    fn one_gap_over_the_threshold_breaks_the_overlap() {
        let data = vec![
            point(&[("a", num(0.0)), ("b", num(1.0))]),
            point(&[("a", num(0.0)), ("b", num(41.0))]),
            point(&[("a", num(0.0)), ("b", num(1.0))]),
        ];
        let map = build_overlap_dash_map(&data, &["a".to_owned(), "b".to_owned()]);
        assert_eq!(map.get("a"), Some(&None));
        assert_eq!(map.get("b"), Some(&None));
    }

    #[test]
    fn js_number_mirrors_the_js_coercion_for_the_point_values() {
        assert_eq!(js_number(&ChartValue::Null), Some(0.0));
        assert_eq!(js_number(&ChartValue::Bool(true)), Some(1.0));
        assert_eq!(js_number(&ChartValue::Bool(false)), Some(0.0));
        assert_eq!(js_number(&ChartValue::Number(2.5)), Some(2.5));
        assert_eq!(js_number(&ChartValue::String("42".into())), Some(42.0));
        assert_eq!(js_number(&ChartValue::String(" 7 ".into())), Some(7.0));
        assert_eq!(js_number(&ChartValue::String("".into())), Some(0.0));
        assert_eq!(js_number(&ChartValue::String("abc".into())), None);
        assert_eq!(js_number(&ChartValue::Object), None);
    }

    #[test]
    fn non_finite_cells_are_skipped_not_treated_as_zero_holes() {
        let data = vec![
            point(&[
                ("a", num(0.0)),
                ("b", num(1.0)),
                ("c", ChartValue::String("abc".into())),
            ]),
            point(&[
                ("a", ChartValue::String("x".into())),
                ("b", num(3.0)),
                ("c", num(50.0)),
            ]),
        ];
        let map = build_overlap_dash_map(&data, &["a".to_owned(), "b".to_owned(), "c".to_owned()]);
        assert_eq!(map.get("b"), Some(&Some("8 4")));
    }
}
