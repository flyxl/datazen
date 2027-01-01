use super::*;
#[test]
fn only_two_exact_spans_change_even_with_same_title_peer() {
    let s = r#"{"widgets":[{"id":"a","title":"same","updatedAt":"before"},{"id":"b","title":"same","future":{"n":1.00},"updatedAt":"before"}]}"#;
    let changed = patched(s.as_bytes(), 1, "b", "雪", "now").unwrap();
    assert_eq!(
        changed.get(),
        s.replace(r#""b","title":"same""#, r#""b","title":"雪""#)
            .replace(
                r#"1.00},"updatedAt":"before""#,
                r#"1.00},"updatedAt":"now""#
            )
    );
    assert_eq!(
        patched(s.as_bytes(), 1, "a", "oops", "now").unwrap_err(),
        Error::Stale
    );
}
