use super::*;

fn fixture(series: Vec<Option<Cell>>) -> Page {
    let mut page = Page {
        columns: vec!["label".into(), "total".into()],
        has_metadata: true,
        ..Page::default()
    };
    for (index, value) in series.into_iter().enumerate() {
        page.push_row(
            vec![Some(Cell::String(format!("group-{index}"))), value],
            true,
        );
    }
    page
}

#[test]
fn chart_series_accepts_only_typed_exact_whole_values_on_a_complete_small_page() {
    let positive = || fixture(vec![Some(Cell::Integer(0)), Some(Cell::Float(2.0))]);
    assert!(positive().has_chartable_values());
    assert!(fixture(vec![Some(Cell::Integer(i64::from(u32::MAX))); 12]).has_chartable_values());
    for invalid in [
        None,
        Some(Cell::String("2".into())),
        Some(Cell::Integer(-2)),
        Some(Cell::Float(2.5)),
        Some(Cell::Float(f64::INFINITY)),
        Some(Cell::Integer(i64::from(u32::MAX) + 1)),
    ] {
        assert!(!fixture(vec![Some(Cell::Integer(1)), invalid]).has_chartable_values());
    }
    assert!(!fixture(vec![]).has_chartable_values());
    assert!(!fixture(vec![Some(Cell::Integer(1)); 13]).has_chartable_values());
    let mut truncated = positive();
    truncated.truncated = true;
    assert!(!truncated.has_chartable_values());
    let mut no_metadata = positive();
    no_metadata.has_metadata = false;
    assert!(!no_metadata.has_chartable_values());
    let mut wrong_shape = positive();
    wrong_shape.rows[0].pop();
    assert!(!wrong_shape.has_chartable_values());
}

#[test]
fn never_auto_chart_the_renderers_first_numeric_column_if_it_is_typed_text() {
    let mut page = Page {
        columns: vec!["uncertain".into(), "total".into()],
        has_metadata: true,
        ..Page::default()
    };
    page.push_row(
        vec![Some(Cell::String("42".into())), Some(Cell::Integer(2))],
        true,
    );
    assert!(
        !page.has_chartable_values(),
        "the manual renderer chooses column 0"
    );
}
