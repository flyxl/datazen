//! T220 audit: the formatEditorDocument edit calculation, verified
//! against the React source re-read line by line and
//! `format/__tests__/formatEditorDocument.test.ts` (the
//! selection-scope group in full). The formatter itself runs in the
//! host worker; these tests pin what the editor does with its
//! completed output.
//!
//! Tester-written: every expectation below is re-derived from the React
//! files.

use datazen_ui::components::sql_editor::format_editor_document::{
    format_editor_output, FormatEdit,
};

/// React test: formats only the selection and leaves surrounding code
/// byte-identical.
#[test]
fn selection_formats_only_the_selection() {
    let before = "SELECT 1;\n";
    let target = "select  id,name   from users";
    let after = "\nSELECT 3;";
    let doc = format!("{before}{target}{after}");
    let from = before.len();
    let to = from + target.len();

    let edit = format_editor_output(
        &doc,
        from,
        to,
        to,
        "Select id,name from users".to_owned(),
        usize::MAX,
    )
    .expect("the selection formats");

    assert_eq!(edit.from, from);
    assert_eq!(edit.to, to);
    assert_eq!(edit.insert, "Select id,name from users");
    // The surrounding halves are untouched by construction (the edit
    // covers exactly the selection).
    let replaced = format!("{}{}{}", &doc[..edit.from], edit.insert, &doc[edit.to..]);
    assert!(replaced.starts_with(before));
    assert!(replaced.ends_with(after));
}

/// React test: keeps the formatted block selected so it can be re-run
/// immediately.
#[test]
fn the_formatted_block_stays_selected() {
    let target = "select  id,name   from users";
    let edit = format_editor_output(
        target,
        0,
        target.len(),
        target.len(),
        "Select id,name from users".to_owned(),
        usize::MAX,
    )
    .expect("it formats");
    // selection.empty === false: anchor != head, spanning the block.
    assert_eq!(edit.anchor, 0);
    assert_eq!(edit.head, edit.insert.len());
    assert_ne!(edit.anchor, edit.head);
    // The selected text is the whole (new) document.
    assert_eq!(edit.insert.len(), edit.head - edit.anchor);
}

/// React test: preserves the leading indentation of an indented
/// selection (the block keeps sitting at the user's depth).
#[test]
fn an_indented_selection_keeps_its_indent() {
    let doc = "  select  1";
    let edit = format_editor_output(
        doc,
        2,
        doc.len(),
        doc.len(),
        "select  1\nsecond".to_owned(),
        usize::MAX,
    )
    .expect("it formats");
    // The first line keeps the (out-of-selection) line prefix; the
    // second line gains the block's own indent.
    assert_eq!(edit.insert, "select  1\n  second");
    let replaced = format!("{}{}{}", &doc[..edit.from], edit.insert, &doc[edit.to..]);
    assert!(
        replaced.starts_with("  "),
        "the document keeps its leading indent"
    );
}

/// A mid-line selection owns no indent: nothing is re-indented.
#[test]
fn a_mid_line_selection_owns_no_indent() {
    let doc = "aaaa bbbb";
    let edit = format_editor_output(doc, 5, 9, 9, "<bbbb>".to_owned(), usize::MAX)
        .expect("it formats");
    assert_eq!(
        edit,
        FormatEdit {
            from: 5,
            to: 9,
            insert: "<bbbb>".to_owned(),
            anchor: 5,
            head: 11
        }
    );
}

/// React test: formats the whole document when there is no selection
/// (the cursor lands at the statement anchor, an empty selection).
#[test]
fn the_whole_document_formats_without_a_selection() {
    let edit = format_editor_output(
        "select  id,name   from users",
        0,
        0,
        5,
        "Select id,name from users".to_owned(),
        usize::MAX,
    )
    .expect("it formats");
    assert_eq!(edit.from, 0);
    assert_eq!(edit.insert, "Select id,name from users");
    // A single statement: the anchor is its content start, and the
    // selection is empty (anchor == head).
    assert_eq!(edit.anchor, 0);
    assert_eq!(edit.head, edit.anchor);
}

/// React test: anchors the cursor to the same statement after a
/// whole-document format — the cursor stays inside the third statement
/// rather than at a stale absolute offset.
#[test]
fn the_cursor_anchors_to_its_statement() {
    let doc = "select 1;\nselect 2;\nselect  3   from t;";
    let cursor = doc.rfind("from").expect("the cursor sits in the third");
    let formatted = "SELECT 1;\nSELECT 2;\nSELECT\n  3\nFROM\n  t;";
    let edit = format_editor_output(doc, cursor, cursor, cursor, formatted.to_owned(), usize::MAX)
        .expect("it formats");
    let third = formatted.rfind("SELECT").expect("the third statement");
    assert!(
        edit.head >= third,
        "the anchor lands in the third statement"
    );
    assert!(edit.head < formatted.len());
    // And it is the statement's CONTENT start (after the leading
    // newline of its line, not the newline itself).
    assert_eq!(edit.head, third);
}

/// The statement-count-changes fallback: a clamped raw offset when the
/// ordinal no longer exists in the formatted text.
#[test]
fn the_statement_fallback_clamps() {
    let doc = "select 1;\nselect 2;\nselect  3   from t;";
    let cursor = doc.rfind("from").expect("in the third");
    let edit = format_editor_output(
        doc,
        cursor,
        cursor,
        cursor,
        // The formatter collapses to ONE statement: ordinal 2 is gone.
        "SELECT 1;".to_owned(),
        usize::MAX,
    )
    .expect("it formats");
    // min(cursor, formatted.len()) — the cursor was past the short
    // result, so it clamps to the end.
    assert_eq!(edit.head, "SELECT 1;".len());
}

/// React test: a no-op when the formatted text equals the original —
/// the whole-document and the selection branches both guard.
#[test]
fn unchanged_formats_are_no_ops() {
    let nothing = format_editor_output(
        "SELECT 1",
        0,
        0,
        0,
        "SELECT 1".to_owned(),
        usize::MAX,
    );
    assert!(nothing.is_none());
    // A whitespace-only selection formatting to itself is nothing either.
    let selection = format_editor_output("a   b", 1, 4, 4, "   ".to_owned(), usize::MAX);
    assert!(selection.is_none());
}

/// The output bound: an oversized formatted result is refused (the
/// editor's async job and the workflow step both carry a byte budget).
#[test]
fn an_oversized_result_is_refused() {
    let big = "x".repeat(9);
    let edit = format_editor_output("select 1", 0, 0, 0, big, 8);
    assert!(edit.is_none());
}

fn anchor_for_format(original: &str, formatted: &str, cursor: usize) -> usize {
    let edit = format_editor_output(
        original,
        cursor,
        cursor,
        cursor,
        formatted.to_owned(),
        usize::MAX,
    )
    .unwrap();
    assert_eq!((edit.from, edit.to), (0, original.len()));
    assert_eq!(edit.insert, formatted);
    assert_eq!(edit.anchor, edit.head);
    assert!(formatted.is_char_boundary(edit.anchor));
    edit.anchor
}

#[test]
fn remapping_ignores_lexical_semicolons_and_counts_delimiter_only_ordinals() {
    let original = "-- old;\nselect [x]];名字], $$💜; else$$, (1;2);;\n    SELECT final;";
    let formatted = "-- new;\nSELECT [x]];名字], $$💜; else$$, (1;2);\n    ;\n \tSELECT FINAL;";
    let expected = formatted.find("SELECT FINAL").unwrap();
    // The blank separator is a physical ordinal with no valid content;
    // neither its semicolon nor semicolons inside lexical regions grab caret.
    for offset in [
        original.find("final").unwrap(),
        original.rfind('\n').unwrap() + 2,
    ] {
        assert_eq!(anchor_for_format(original, formatted, offset), expected);
    }

    let original = "select 'x;''y', \"a;\"\"b\", `c;d`;\n# with query;\nselect 2;";
    let formatted = "    SELECT 'x;''y', \"a;\"\"b\", `c;d`;\n /* new comment */ SELECT 2;";
    assert_eq!(
        anchor_for_format(original, formatted, original.find('#').unwrap()),
        formatted.find("/* new comment */").unwrap(),
    );
}

#[test]
fn remapping_selects_preceding_neighbor_for_leading_whitespace_only() {
    let original = "select 1;\n   -- keep this line;\n   select 2;";
    let formatted = "    SELECT 1;\n\n -- new note\nSELECT 2;";
    assert_eq!(
        anchor_for_format(original, formatted, original.find("   --").unwrap() + 1),
        formatted.find("SELECT 1").unwrap(),
    );
    assert_eq!(
        anchor_for_format(original, formatted, original.find("--").unwrap() + 3),
        formatted.find("-- new note").unwrap(),
    );

    // React locates the source in valid content, but the formatted lookup
    // uses all ranges: ordinal 1 is this semicolon-only span's content start.
    assert_eq!(
        anchor_for_format("select 1; select 2;", "SELECT 1;\n  ;\nSELECT 3;", 13),
        "SELECT 1;\n  ".len(),
    );
}

#[test]
fn pure_comment_fallback_maps_utf16_without_splitting_native_utf8() {
    let original = "--🚲 pure comment\n";
    let formatted = "'🥹🦋';";
    // The caret after the bicycle is 4 UTF-16 units from the start. Target
    // position 4 is between the butterfly's surrogates; floor to its start.
    assert_eq!(
        anchor_for_format(original, formatted, "--🚲".len()),
        formatted.find('🦋').unwrap(),
    );
    assert_eq!(anchor_for_format(original, formatted, original.len()), 0);
    let original = "SELECT 1;\n-- 尾注释;\n";
    assert_eq!(
        anchor_for_format(original, formatted, original.find('尾').unwrap()),
        formatted.len(),
    );
}

#[test]
fn raw_delimiter_and_routine_hints_degrade_the_document_to_one_span() {
    for source in [
        "  DELIMITER $$\nSELECT 1; SELECT 2$$\n  SELECT 3;",
        "\tCREATE\u{a0}OR\u{2003}REPLACE\u{b}FUNCTION f() BEGIN SELECT 2; SELECT 3; END;",
        "SELECT 'delimiter'; SELECT 2; SELECT 3;",
    ] {
        let formatted = "  SELECT A;\n  SELECT B;\nSELECT C;";
        let cursor = source.rfind("SELECT").unwrap();
        assert_eq!(anchor_for_format(source, formatted, cursor), 2);
    }
    let original = "SELECT 0;\nCREATE FUNCTION_ordinary;\nSELECT 3;";
    let formatted = "SELECT A;\nSELECT B;\n SELECT C;";
    assert_eq!(
        anchor_for_format(original, formatted, original.rfind("SELECT").unwrap()),
        formatted.find("SELECT C").unwrap(),
    );
}

#[test]
fn invalid_native_selection_bounds_are_rejected() {
    let doc = "select '🚲';";
    let mid_scalar = doc.find('🚲').unwrap() + 1;
    for (from, to) in [
        (mid_scalar, doc.len()),
        (0, mid_scalar),
        (doc.len(), 0),
        (0, doc.len() + 1),
    ] {
        assert!(format_editor_output(doc, from, to, to, String::new(), usize::MAX).is_none());
    }
}
