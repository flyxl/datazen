use super::*;

#[test]
fn never_edit_with_navigation_or_partial_offsets() {
    let edit = |range| Outcome::Edits {
        edits: vec![Edit {
            range,
            insert: "z".into(),
        }],
        following: None,
    };
    assert_eq!(
        edit(0..3).check(Operation::Next, "猫", 0..3),
        Err(Error::InvalidReply)
    );
    assert_eq!(
        edit(0..1).check(Operation::ReplaceAll, "猫", 0..0),
        Err(Error::InvalidReply)
    );
    assert_eq!(
        edit(0..3).check(Operation::ReplaceNext, "猫", 0..0),
        Err(Error::InvalidReply)
    );
    assert!(edit(0..3).check(Operation::ReplaceNext, "猫", 0..3).is_ok());
}

#[test]
fn select_all_and_replace_all_have_different_budgets() {
    let doc = "a".repeat(MAX_EDITS + 1);
    let edits = |count| Outcome::Edits {
        edits: (0..count)
            .map(|i| Edit {
                range: i..i + 1,
                insert: String::new(),
            })
            .collect(),
        following: None,
    };
    assert_eq!(
        edits(MAX_EDITS).check(Operation::ReplaceAll, &doc, 0..0),
        Ok(())
    );
    assert_eq!(
        edits(MAX_EDITS + 1).check(Operation::ReplaceAll, &doc, 0..0),
        Err(Error::Limit)
    );
    assert_eq!(
        Outcome::Select((0..=MAX_RANGES).map(|i| i..i + 1).collect()).check(
            Operation::SelectAll,
            &doc,
            0..0
        ),
        Err(Error::Limit)
    );
}

#[test]
fn rejects_overlap_trailing_bad_range_and_oversized_insertion() {
    let edits = |r, text: String| Outcome::Edits {
        edits: vec![
            Edit {
                range: 0..1,
                insert: String::new(),
            },
            Edit {
                range: r,
                insert: text,
            },
        ],
        following: None,
    };
    for bad in [
        edits(0..1, "x".into()),
        edits(1..4, "".into()),
        edits(1..2, "\r".into()),
    ] {
        assert_eq!(
            bad.check(Operation::ReplaceAll, "ab", 0..0),
            Err(Error::InvalidReply)
        );
    }
    assert_eq!(
        edits(1..2, "x".repeat(MAX_OUTPUT + 1)).check(Operation::ReplaceAll, "ab", 0..0),
        Err(Error::Limit)
    );
}
