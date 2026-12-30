//! T151: series overlap dashes — port of
//! `packages/frontend/src/lib/chart/seriesOverlap.ts` (88 lines).
//!
//! A pure function for the chart view: when two series of a multi-series
//! chart run so close that their lines would be indistinguishable (the max
//! absolute difference across all points under 5% of the overall Y range),
//! the overlapping ones get stroke dash patterns so they stay readable;
//! everything else stays solid.
//!
//! ## Deliberate deviations from the React source
//!
//! * The data point is the inference slice's [`ChartValue`] bag keyed by
//!   series name, and `Number(pt[key])` becomes [`js_number`]: JS's `Number`
//!   coercion for the value subset a query result carries (null → 0, booleans
//!   → 0/1, numeric strings → the number, blanks → 0; anything else is NaN
//!   and skipped, exactly React's `Number.isFinite` filter).
//! * The dash pattern strings are the SVG `stroke-dasharray` forms React
//!   hands to recharts, verbatim (`STROKE_DASH_PATTERNS` in
//!   `lib/chart/colors.ts`); the caller maps them to its renderer's dash
//!   shape. `None` is the pattern's own first entry — the solid line.
//! * The map answers every series key (React initializes every key to
//!   `undefined`), so a missing key is a lookup miss, not a "solid" default
//!   that could mask a wiring gap.

use std::collections::HashMap;

use crate::support::chart_field_inference::ChartValue;

/// React's `STROKE_DASH_PATTERNS` (`lib/chart/colors.ts`), in order.
pub const STROKE_DASH_PATTERNS: [Option<&str>; 6] = [
    None,            // solid
    Some("8 4"),     // dashed
    Some("2 4"),     // dotted
    Some("8 4 2 4"), // dash-dot
    Some("12 4"),    // long dash
    Some("4 4"),     // short dash
];

/// React's `OVERLAP_RATIO`: two series overlap when their max absolute
/// difference across all points is under 5% of the overall Y range — the
/// lines would be nearly indistinguishable.
const OVERLAP_RATIO: f64 = 0.05;

/// One chart data point: series key → cell value (React's `ChartDataPoint`,
/// a `[key: string]: string | number | null` bag).
pub type ChartSeriesPoint = HashMap<String, ChartValue>;

/// JS's `Number(value)` for the value subset a chart point carries:
/// `None` is the NaN outcome (React's non-finite filter skips it).
pub fn js_number(value: &ChartValue) -> Option<f64> {
    match value {
        ChartValue::Null => Some(0.0),
        ChartValue::Bool(true) => Some(1.0),
        ChartValue::Bool(false) => Some(0.0),
        ChartValue::Number(v) if v.is_finite() => Some(*v),
        ChartValue::String(text) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Some(0.0) // JS: Number('') === 0
            } else {
                trimmed.parse::<f64>().ok()
            }
        }
        // JS: Number([]) === 0, Number([7]) === 7 — the array/object arms
        // never reach a chart point on this wire; treat them as NaN rather
        // than guess at the JS coercion.
        _ => None,
    }
}

/// `buildOverlapDashMap(data, yAxes)`: every series key → its dash pattern,
/// `None` for solid. Only series that overlap too closely with another get
/// a pattern; when every value is identical (zero range) all series dash so
/// they stay distinguishable.
pub fn build_overlap_dash_map(
    data: &[ChartSeriesPoint],
    y_axes: &[String],
) -> HashMap<String, Option<&'static str>> {
    dash_map(data, y_axes, &STROKE_DASH_PATTERNS, |row, key| {
        row.get(key).and_then(js_number)
    })
}

/// Assign patterns in axis order. Each caller supplies its numeric coercion
/// and stroke representation, while the overlap rule stays the same.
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

    // Constant series all overlap. The first matching series stays solid.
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

        // No data at all, three keys: still all solid, and every key is
        // present (the lookup contract).
        let map = build_overlap_dash_map(&[], &["a".to_owned(), "b".to_owned(), "c".to_owned()]);
        assert_eq!(map.len(), 3);
        assert!(map.values().all(|v| v.is_none()));
    }

    #[test]
    fn identical_series_dash_in_order() {
        // Zero range: every series dashes, first stays solid.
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
        // Range 0..100, threshold 5: a/b differ by 1 (overlap), c rides at 90.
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
        // Diff 1 except one point at diff 40 (range 100, threshold 5).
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
        // "abc" is NaN for both series: the scan sees only the numeric pair.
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
        // a/b: one numeric pair, diff 2 over a range from 0..50 (c pulls the
        // max): threshold 2.5 — 2 stays under, so they overlap.
        let map = build_overlap_dash_map(&data, &["a".to_owned(), "b".to_owned(), "c".to_owned()]);
        assert_eq!(map.get("b"), Some(&Some("8 4")));
    }
}
