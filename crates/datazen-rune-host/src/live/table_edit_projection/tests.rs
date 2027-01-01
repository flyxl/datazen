use super::{pending_changes, BinaryCellOriginal, Cell, RowEdit};
use datazen_ui_api::BinaryCellEdit;
use std::sync::Arc;

#[test]
fn staged_row_projection_preserves_order_and_distinguishes_unknown_and_null() {
    let edit = RowEdit {
        index: 10,
        identity: vec![("id".into(), "42".into())],
        changes: vec![
            ("title".into(), Some("before".into()), Some("雪".into())),
            ("comment".into(), None, Some(String::new())),
        ],
        delete_originals: None,
        binary_changes: vec![
            BinaryCellEdit {
                column: "previous_null".into(),
                original: BinaryCellOriginal::Null,
                replacement: Arc::from([0, 255]),
            },
            BinaryCellEdit {
                column: "previous_unknown".into(),
                original: BinaryCellOriginal::Unavailable,
                replacement: Arc::from([255, 0]),
            },
        ],
    };
    let text_address = edit.changes[0].2.as_ref().unwrap().as_ptr();
    let mut edits = pending_changes(vec![edit]).unwrap();
    let actual = edits.pop().unwrap();
    assert_eq!(
        actual.changed_columns,
        ["title", "comment", "previous_null", "previous_unknown"]
    );
    assert_eq!(actual.row_identity["id"], Some(Cell::String("42".into())));
    assert_eq!(
        actual.original_values["title"],
        Some(Cell::String("before".into()))
    );
    assert_eq!(actual.original_values["comment"], None);
    assert_eq!(actual.original_values["previous_null"], None);
    assert!(!actual.original_values.contains_key("previous_unknown"));
    assert_eq!(
        actual.current_values["comment"],
        Some(Cell::String(String::new()))
    );
    assert_eq!(
        actual.current_values["previous_null"],
        Some(Cell::Bytes(vec![0, 255]))
    );
    assert_eq!(
        actual.current_values["previous_unknown"],
        Some(Cell::Bytes(vec![255, 0]))
    );
    let Some(Cell::String(title)) = &actual.current_values["title"] else {
        panic!("lost the actual text edit");
    };
    assert_eq!(title, "雪");
    assert_eq!(
        title.as_ptr(),
        text_address,
        "move the staged string without re-allocating"
    );
    assert!(!actual.delete_marked);
}
