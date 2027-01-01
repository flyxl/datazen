use super::{cell_to_text, native_cell_presentation, table_cell_text, Cell};
use datazen_ui_api::{
    NativeCellCopyKind::{BinaryPreview, Null, Text, Unsupported},
    NATIVE_BINARY_PREVIEW_CELL_BYTES as CAP, NATIVE_BINARY_PREVIEW_PAGE_BYTES as PAGE,
    NATIVE_BINARY_PREVIEW_PAGE_CELLS as CELLS,
};

#[test]
fn only_finite_numeric_and_boolean_scalars_get_scalar_display_provenance() {
    let rows = vec![vec![
        Some(Cell::Integer(1)),
        Some(Cell::Bool(false)),
        Some(Cell::Float(1.25)),
        Some(Cell::Float(f64::NAN)),
        Some(Cell::String("1".into())),
        Some(Cell::Json(serde_json::json!(1))),
        Some(Cell::Json(serde_json::json!([1]))),
    ]];
    use datazen_ui_api::NativeCellCopyKind::Scalar;
    assert_eq!(
        native_cell_presentation(&rows, false)[0],
        [Scalar, Scalar, Scalar, Unsupported, Text, Scalar, Unsupported]
    );
}

#[test]
fn table_projection_preserves_scalars_without_confusing_json_and_binary() {
    use serde_json::json;
    let legacy_string = Some(Cell::Json(json!("literal")));
    assert_eq!(table_cell_text(legacy_string.as_ref()), "literal");
    assert_eq!(cell_to_text(legacy_string), "\"literal\""); // SQL result display unchanged
    let rows = vec![vec![
        Some(Cell::Json(json!([65, 67]))),
        Some(Cell::Bytes(vec![65, 67])),
        Some(Cell::Json(json!(null))),
        Some(Cell::Null),
        Some(Cell::Json(json!("literal"))),
    ]];
    let kinds = native_cell_presentation(&rows, true);
    assert_eq!(kinds[0][0], Unsupported);
    assert!(matches!(&kinds[0][1], BinaryPreview(bytes) if bytes.as_ref() == &[65, 67]));
    assert_eq!(&kinds[0][2..], &[Unsupported, Null, Text]);
    let display = rows[0].iter().map(|cell| table_cell_text(cell.as_ref())).collect::<Vec<_>>();
    assert_eq!(display, ["[65,67]", "AC", "", "", "literal"]);
    assert_eq!(table_cell_text(Some(&Cell::Json(json!(42.0)))), "42");
    assert_eq!(table_cell_text(Some(&Cell::Json(json!(u64::MAX)))), u64::MAX.to_string());
}

#[test]
fn bounded_page_preserves_only_exact_whole_operating_bytes() {
    let rows = vec![vec![
        Some(Cell::Bytes(vec![0x00, 0x80, 0xff])),
        Some(Cell::Bytes(Vec::new())),
        Some(Cell::Null),
        Some(Cell::String("[0,128,255]".into())),
        None,
        Some(Cell::Json(serde_json::json!([0, 128, 255]))),
        Some(Cell::Bytes(vec![0; CAP + 1])),
    ]];
    let kinds = native_cell_presentation(&rows, true);
    assert!(matches!(&kinds[0][0], BinaryPreview(v) if v.as_ref() == &[0, 128, 255]));
    assert!(matches!(&kinds[0][1], BinaryPreview(v) if v.is_empty()));
    assert_eq!(
        &kinds[0][2..],
        &[Null, Text, Unsupported, Unsupported, Unsupported]
    );
    let disabled = native_cell_presentation(&rows, false);
    assert_eq!(&disabled[0][..4], &[Unsupported, Unsupported, Null, Text]);

    let full = vec![vec![Some(Cell::Bytes(vec![3; CAP])); PAGE / CAP + 1]];
    let kinds = native_cell_presentation(&full, true);
    assert_eq!(
        kinds[0]
            .iter()
            .filter(|k| matches!(k, BinaryPreview(_)))
            .count(),
        PAGE / CAP
    );
    assert_eq!(kinds[0].last(), Some(&Unsupported));
    let many = vec![vec![Some(Cell::Bytes(vec![])); CELLS + 1]];
    let kinds = native_cell_presentation(&many, true);
    assert_eq!(
        kinds[0]
            .iter()
            .filter(|k| matches!(k, BinaryPreview(_)))
            .count(),
        CELLS
    );
    assert_eq!(kinds[0].last(), Some(&Unsupported));
}

#[test]
fn retained_cell_text_borrows_without_changing_the_legacy_projection() {
    use serde_json::json;
    let timestamp = "2025-02-03T04:05:06.123456789+02:00";
    let raw = [
        None,
        Some(Cell::Null),
        Some(Cell::String(String::new())),
        Some(Cell::Json(json!(null))),
        Some(Cell::Json(json!("literal雪"))),
        Some(Cell::Json(json!([65, 67]))),
        Some(Cell::Bytes(vec![65, 67])),
        Some(Cell::Bytes(vec![0, 255])),
        Some(Cell::Integer(i64::MIN)),
        Some(Cell::Json(json!(u64::MAX))),
        Some(Cell::Float(-0.0)),
        Some(Cell::Float(0.125)),
        Some(Cell::Bool(false)),
        Some(Cell::Timestamp(timestamp.into())),
        Some(Cell::Json(
            json!({"date":timestamp, "nested":[1, null, "雪"]}),
        )),
    ];
    let snapshot = raw.clone();
    let previous: Vec<_> = raw.iter().cloned().map(cell_to_text).collect();
    let borrowed: Vec<_> = raw
        .iter()
        .map(|cell| super::cell_text(cell.as_ref()))
        .collect();
    assert_eq!(borrowed, previous);
    assert_eq!(
        &borrowed[..8],
        ["", "", "", "null", "\"literal雪\"", "[65,67]", "AC", "\0�"]
    );
    assert_eq!(borrowed[8], i64::MIN.to_string());
    assert_eq!(borrowed[9], u64::MAX.to_string());
    assert_eq!(borrowed[13], timestamp);
    assert_eq!(raw, snapshot);
}
