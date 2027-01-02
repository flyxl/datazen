use super::*;

#[test]
fn numeric_text_uses_original_empty_nonfinite_and_signed_zero_coercion() {
    for (text, expected) in [
        ("", Some(0.0)),
        ("  \t\n", Some(0.0)),
        (" -0 ", Some(-0.0)),
        ("+3.25", Some(3.25)),
        ("2e3", Some(2000.0)),
        ("Infinity", Some(f64::INFINITY)),
        ("-inf", Some(f64::NEG_INFINITY)),
        ("NaN", None),
        ("not numeric", None),
    ] {
        assert_eq!(
            cell_to_number(Some(PlotCellRef::Text(text))).map(f64::to_bits),
            expected.map(f64::to_bits),
        );
    }
}

#[test]
fn count_and_distinct_keep_missing_null_nan_and_original_cell_equality() {
    let cells = [
        StatementCell::Null,
        StatementCell::Null,
        StatementCell::Text("x".into()),
        StatementCell::Text("x".into()),
        StatementCell::Number(f64::NAN),
        StatementCell::Number(f64::NAN),
        StatementCell::NonScalar,
        StatementCell::NonScalar,
        StatementCell::Bool(true),
        StatementCell::Bool(false),
        StatementCell::Number(-0.0),
        StatementCell::Number(0.0),
        StatementCell::Text("0".into()),
    ];
    let values = std::iter::once(None)
        .chain(cells.iter().map(|cell| Some(PlotCellRef::from(cell))))
        .collect::<Vec<_>>();
    assert_eq!(aggregate(values.iter().copied(), AggregationType::Count), Some(14.0));
    assert_eq!(aggregate(values.iter().copied(), AggregationType::DistinctCount), Some(9.0));
    assert_eq!(aggregate(std::iter::empty(), AggregationType::Count), Some(0.0));
    assert_eq!(aggregate(std::iter::empty(), AggregationType::DistinctCount), Some(0.0));
}

#[test]
fn streamed_numeric_reducers_preserve_original_floating_bits() {
    for nums in [
        vec![0.0, -0.0],
        vec![-0.0],
        vec![1e16, 1.0, -1e16],
        vec![f64::NAN],
        vec![f64::INFINITY, f64::NEG_INFINITY],
        vec![3.25, f64::NAN, -4.0],
    ] {
        let cells = nums
            .iter()
            .copied()
            .map(StatementCell::Number)
            .collect::<Vec<_>>();
        let values = std::iter::once(None)
            .chain(cells.iter().map(|cell| Some(PlotCellRef::from(cell))))
            .collect::<Vec<_>>();
        let sum: f64 = nums.iter().sum();
        for (aggregation, expected) in [
            (AggregationType::Sum, sum),
            (AggregationType::Avg, sum / nums.len() as f64),
            (
                AggregationType::Min,
                nums.iter().copied().fold(f64::INFINITY, f64::min),
            ),
            (
                AggregationType::Max,
                nums.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            ),
        ] {
            assert_eq!(
                aggregate(values.iter().copied(), aggregation).map(f64::to_bits),
                Some(expected.to_bits()),
                "{aggregation:?}: {nums:?}",
            );
        }
    }
    let cells = [StatementCell::Null, StatementCell::Text("bad".into())];
    let values = cells.iter().map(|cell| Some(PlotCellRef::from(cell))).collect::<Vec<_>>();
    for aggregation in [
        AggregationType::Sum,
        AggregationType::Avg,
        AggregationType::Min,
        AggregationType::Max,
    ] {
        assert_eq!(aggregate(values.iter().copied(), aggregation), None);
    }
}
