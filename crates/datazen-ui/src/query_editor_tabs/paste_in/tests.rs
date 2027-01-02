use super::*;

#[test]
fn only_exact_selection_or_immediate_in_suffix_can_apply() {
    let selected = 5..7;
    let make = |range: Range<usize>| PasteInEdit {
        caret: range.start + "IN (2)".len(),
        range,
        insertion: "IN (2)".to_owned(),
    };
    assert!(valid_envelope("name XX", &selected, &make(5..7)));
    assert!(!valid_envelope("name XX", &selected, &make(4..7)));
    assert!(valid_envelope("x NOT IN  ", &(10..10), &make(6..10)));
    assert!(!valid_envelope("x NOT IN  ", &(10..10), &make(2..10)));
    assert!(!valid_envelope("login", &(5..5), &make(0..5)));
    assert!(!valid_envelope("login", &(5..5), &make(3..5)));
}

#[test]
fn one_actual_model_edit_undo_redo_preserves_original_reversed_selection() {
    let original = "-- 草稿\nWHERE label REPLACE_ME";
    let mut editor = crate::sql_editor::SqlEditor::from_doc(original);
    let start = original.find("REPLACE_ME").unwrap();
    editor.set_main_selection(original.len(), start);
    let selection = editor.selection().clone();
    let insertion = "IN ('a,b', 9007199254740993, NULL)".to_owned();
    let expected = format!("{}{insertion}", &original[..start]);
    let caret = start + insertion.len();
    assert!(editor.apply_query_paste_in(PasteInEdit {
        range: start..original.len(),
        insertion,
        caret
    }));
    assert_eq!(editor.doc(), expected);
    assert_eq!(editor.main_head(), caret);
    assert!(editor.undo());
    assert_eq!(editor.doc(), original);
    assert_eq!(editor.selection(), &selection);
    assert!(editor.redo());
    assert_eq!(editor.doc(), expected);
    assert_eq!(editor.main_head(), caret);
    assert!(editor.undo());
    assert!(
        !editor.undo(),
        "the special action must contribute exactly one undo entry"
    );
}
