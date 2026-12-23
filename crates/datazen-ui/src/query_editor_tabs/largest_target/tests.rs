use super::*;

fn utf16(value: &str) -> Vec<u16> {
    value.encode_utf16().collect()
}

// These fixture positions and expected results were captured by invoking the
// pinned React resolveExecutionTarget with its actual extension-points scanner.
// For exact regeneration use that resolver on the document/offset below with
// selection " \u{00a0}\t" and both current_statement and largest_statement.
// Broad generated differential artifacts are not tracked in the product tree.
#[test]
fn pinned_react_target_and_range_cuts() {
    for (document, cursor, current, largest) in [
        (
            "SELECT 1; SELECT 123456;",
            0,
            ("SELECT 1;", Some(0), 2),
            ("SELECT 1;", Some(0), 2),
        ),
        (
            "SELECT 1; SELECT 123456;",
            9,
            ("SELECT 1;", Some(0), 2),
            ("SELECT 1;", Some(0), 2),
        ),
        (
            "SELECT 1; SELECT 123456;",
            24,
            ("SELECT 123456;", Some(1), 2),
            ("SELECT 123456;", Some(1), 2),
        ),
        (
            "SELECT 1;; SELECT 2;   ",
            8,
            ("SELECT 1;", Some(0), 2),
            ("SELECT 1;", Some(0), 2),
        ),
        (
            "SELECT 1;; SELECT 2;   ",
            9,
            ("SELECT 1;", Some(0), 2),
            ("SELECT 1;", Some(0), 2),
        ),
        (
            "SELECT 1;; SELECT 2;   ",
            10,
            ("SELECT 2;", Some(2), 2),
            ("SELECT 2;", Some(2), 2),
        ),
        (
            "SELECT 1;; SELECT 2;   ",
            23,
            ("SELECT 2;", Some(2), 2),
            ("SELECT 2;", Some(2), 2),
        ),
        (
            "-- first ;\nSELECT 1;\n/* gap ; */ SELECT 123456;\n-- trailing ;",
            0,
            ("-- first ;\nSELECT 1;", Some(0), 3),
            ("-- first ;\nSELECT 1;", Some(0), 3),
        ),
        (
            "-- first ;\nSELECT 1;\n/* gap ; */ SELECT 123456;\n-- trailing ;",
            19,
            ("-- first ;\nSELECT 1;", Some(0), 3),
            ("-- first ;\nSELECT 1;", Some(0), 3),
        ),
        (
            "-- first ;\nSELECT 1;\n/* gap ; */ SELECT 123456;\n-- trailing ;",
            31,
            ("/* gap ; */ SELECT 123456;", Some(1), 3),
            ("/* gap ; */ SELECT 123456;", Some(1), 3),
        ),
        (
            "-- first ;\nSELECT 1;\n/* gap ; */ SELECT 123456;\n-- trailing ;",
            60,
            ("-- first ;\nSELECT 1;", Some(0), 3),
            ("/* gap ; */ SELECT 123456;", Some(1), 3),
        ),
        (
            "SELECT 'a;b', [x;y], `b;c`; SELECT 'it''s;safe';",
            11,
            ("SELECT 'a;b', [x;y], `b;c`;", Some(0), 2),
            ("SELECT 'a;b', [x;y], `b;c`;", Some(0), 2),
        ),
        (
            "SELECT 'a;b', [x;y], `b;c`; SELECT 'it''s;safe';",
            35,
            ("SELECT 'it''s;safe';", Some(1), 2),
            ("SELECT 'it''s;safe';", Some(1), 2),
        ),
        (
            "SELECT '漢漢漢'; SELECT '😀😀';",
            8,
            ("SELECT '漢漢漢';", Some(0), 2),
            ("SELECT '漢漢漢';", Some(0), 2),
        ),
        (
            "SELECT '漢漢漢'; SELECT '😀😀';",
            14,
            ("SELECT '😀😀';", Some(1), 2),
            ("SELECT '😀😀';", Some(1), 2),
        ),
        (
            "SELECT '漢漢漢'; SELECT '😀😀';",
            26,
            ("SELECT '😀😀';", Some(1), 2),
            ("SELECT '😀😀';", Some(1), 2),
        ),
        (
            "\t SELECT 1;\r\n SELECT 123456;\n   ",
            0,
            ("SELECT 1;", Some(0), 2),
            ("SELECT 1;", Some(0), 2),
        ),
        (
            "\t SELECT 1;\r\n SELECT 123456;\n   ",
            11,
            ("SELECT 1;", Some(0), 2),
            ("SELECT 1;", Some(0), 2),
        ),
        (
            "\t SELECT 1;\r\n SELECT 123456;\n   ",
            32,
            ("SELECT 123456;", Some(1), 2),
            ("SELECT 123456;", Some(1), 2),
        ),
        (
            "SELECT 1; -- only ;\n; SELECT 2;",
            10,
            ("-- only ;\n;", Some(1), 3),
            ("-- only ;\n;", Some(1), 3),
        ),
        (
            "SELECT 1; -- only ;\n; SELECT 2;",
            21,
            ("-- only ;\n;", Some(1), 3),
            ("-- only ;\n;", Some(1), 3),
        ),
        (
            "SELECT 1; SELECT 'unterminated;",
            31,
            ("SELECT 'unterminated;", Some(1), 2),
            ("SELECT 'unterminated;", Some(1), 2),
        ),
        (
            "WITH a AS (SELECT 1), b AS (SELECT (2)) SELECT * FROM a; SELECT 😀;",
            6,
            (
                "WITH a AS (SELECT 1), b AS (SELECT (2)) SELECT * FROM a;",
                Some(0),
                2,
            ),
            (
                "WITH a AS (SELECT 1), b AS (SELECT (2)) SELECT * FROM a;",
                Some(0),
                2,
            ),
        ),
        (
            "WITH a AS (SELECT 1), b AS (SELECT (2)) SELECT * FROM a; SELECT 😀;",
            13,
            (
                "WITH a AS (SELECT 1), b AS (SELECT (2)) SELECT * FROM a;",
                Some(0),
                2,
            ),
            (
                "WITH a AS (SELECT 1), b AS (SELECT (2)) SELECT * FROM a;",
                Some(0),
                2,
            ),
        ),
        (
            "/* xx; */\nSELECT 'x;', \"semi;colon\"; -- \r\n# gone;\nSELECT [x;y], `j;k`;",
            13,
            ("/* xx; */\nSELECT 'x;', \"semi;colon\";", Some(0), 2),
            ("/* xx; */\nSELECT 'x;', \"semi;colon\";", Some(0), 2),
        ),
    ] {
        let document = utf16(document);
        let selection = utf16(" \u{00a0}\t");
        for (strategy, expected) in [(Strategy::Current, current), (Strategy::Largest, largest)] {
            let actual = resolve_source(&document, cursor, &selection, strategy).unwrap();
            assert_eq!(
                (
                    String::from_utf16(actual.sql).unwrap(),
                    actual.chosen,
                    actual.count
                ),
                (expected.0.to_owned(), expected.1, expected.2)
            );
        }
    }
}

#[test]
fn unsafe_to_represent_ranges_do_not_produce_a_target() {
    let trigger = utf16("CREATE TRIGGER t AFTER INSERT ON r BEGIN SELECT 1; END; SELECT 2;");
    assert_eq!(
        resolve_source(&trigger, 0, &[], Strategy::Largest),
        Err(Refusal::DegradedRanges)
    );
    let unsupported = utf16("START TRANſACTION;");
    assert_eq!(
        resolve_source(&unsupported, 0, &[], Strategy::Largest),
        Err(Refusal::UnsupportedMetadata)
    );
    let astral = utf16("SELECT '😀';");
    assert_eq!(
        resolve_source(&astral, 9, &[], Strategy::Largest),
        Err(Refusal::InvalidCaret)
    );
}

#[test]
fn identity_uses_exact_positions_and_complete_independent_framing() {
    // Model the transport with fixed independently attested framing spans.
    // This is not a linked-driver test; that has its own package target.
    let source = "SELECT 1; SELECT 1;";
    let attested = utf16(source);
    let spans = base_ranges(&attested).unwrap();
    let frame = |sql: &str| match sql {
        "SELECT 1; SELECT 1;" => Ok(vec![0..8, 9..18]),
        "SELECT 1" => Ok(vec![0..8]),
        _ => Err(()),
    };
    let one = verified_identity(source, &attested, &spans[0], frame).unwrap();
    let two = verified_identity(source, &attested, &spans[1], frame).unwrap();
    assert_eq!((one.payload, two.payload), (0..8, 10..18));
    assert_eq!((one.separator, two.separator), (Some(8), Some(18)));
    let incorrect = |_: &str| Ok(vec![0..18]);
    assert_eq!(
        verified_identity(source, &attested, &spans[1], incorrect),
        Err(IdentityError::Mismatch)
    );
    assert_eq!(
        verified_identity("SELECT 0; SELECT 1;", &attested, &spans[1], frame),
        Err(IdentityError::Stale)
    );
}

#[test]
fn a_nonblank_selection_remains_an_explicit_target() {
    let document = utf16("SELECT 1; SELECT 2;");
    let selection = utf16(" \u{feff}SELECT 99 \t");
    let actual = resolve_source(&document, 1, &selection, Strategy::Largest).unwrap();
    assert_eq!(String::from_utf16(actual.sql).unwrap(), "SELECT 99");
    assert_eq!(actual.chosen, None);
    assert_eq!(actual.count, 1);
    assert!(actual.selection);
}
