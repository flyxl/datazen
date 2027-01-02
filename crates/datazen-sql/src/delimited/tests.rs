use super::{scan_delimited, scan_value_list, ValueListError};

const MAX_BYTES: usize = 1024 * 1024;
const MAX_VALUES: usize = 10_000;

fn list(input: &str) -> Result<Vec<String>, ValueListError> {
    scan_value_list(input, MAX_BYTES, MAX_VALUES)
}

#[test]
fn chosen_delimiter_is_quoted_and_apostrophe_is_data() {
    let input = "\"a,b\",9007199254740993,NULL,\"O'Brien\",\"say \"\"hi\"\"\"";
    assert_eq!(
        list(input).unwrap(),
        ["a,b", "9007199254740993", "NULL", "O'Brien", "say \"hi\""]
    );
    assert_eq!(list("O'Brien,42,x").unwrap(), ["O'Brien", "42", "x"]);
}

#[test]
fn priority_and_selected_plain_delimiters_match_simple_legacy_lists() {
    for (raw, expected) in [
        ("apple\r\nbanana\rcherry", vec!["apple", "banana", "cherry"]),
        (
            "\"hello world\"\n\"foo bar\"",
            vec!["hello world", "foo bar"],
        ),
        ("100,200,300", vec!["100", "200", "300"]),
        ("a,b\tc;d\t\"x\ty\"", vec!["a,b", "c;d", "x\ty"]),
        ("a;b,c", vec!["a;b", "c"]),
        ("\"a,b\";c", vec!["a,b", "c"]),
        ("a;\"b;c\"", vec!["a", "b;c"]),
        ("\n   x, y  , z \r\n", vec!["x", "y", "z"]),
        (" ,  \" a \"   , \"\" ,b,,b ", vec![" a ", "b", "b"]),
        ("\"a\r\nb\"\nc", vec!["a\nb", "c"]),
        ("\"a\tb\";c", vec!["a\tb", "c"]),
    ] {
        assert_eq!(list(raw).unwrap(), expected, "{raw:?}");
    }
}

#[test]
fn ambiguity_and_malformed_quote_and_nul_never_return_partial_values() {
    for (raw, expected) in [
        ("a,b\nc,d", ValueListError::MixedRecords),
        ("a\tb\nc\td", ValueListError::MixedRecords),
        ("a,\"b", ValueListError::MalformedQuote),
        ("\"a\"oops,b", ValueListError::MalformedQuote),
        ("a,b\0", ValueListError::InvalidText),
        ("\n  ,  , \"\" ", ValueListError::NoValues),
    ] {
        assert_eq!(list(raw), Err(expected), "{raw:?}");
    }
}

#[test]
fn exact_utf8_source_and_retained_field_limits() {
    let s = "表".repeat(MAX_BYTES / 3) + "x";
    assert_eq!(s.len(), MAX_BYTES);
    assert_eq!(list(&s).unwrap(), [s.as_str()]);
    assert_eq!(list(&(s + "x")), Err(ValueListError::TooLarge));
    let max = vec!["1"; MAX_VALUES].join(",");
    assert_eq!(list(&max).unwrap().len(), MAX_VALUES);
    assert_eq!(list(&(max + ",1")), Err(ValueListError::TooManyValues));
    assert_eq!(scan_value_list("1,,, ,\n,,", 64, 1).unwrap(), ["1"]);
    assert_eq!(
        scan_value_list("1", 1, 0),
        Err(ValueListError::TooManyValues)
    );
    assert_eq!(
        scan_value_list("\"1\"", 2, 1),
        Err(ValueListError::TooLarge)
    );
}

#[test]
fn import_policy_retains_its_distinct_row_and_empty_quote_semantics() {
    let scanned = scan_delimited("A,B\r\n  \"x\" ,\"\"\n\n\"a\r\nb\",n\r\n", ',', '"');
    assert_eq!(scanned.unterminated_quote_at_line, None);
    let rows: Vec<_> = scanned
        .records
        .into_iter()
        .map(|r| {
            (
                r.line,
                r.cells
                    .into_iter()
                    .map(|c| (c.value, c.quoted))
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (1, vec![("A".into(), false), ("B".into(), false)]),
            (2, vec![("  \"x\" ".into(), false), ("".into(), true)]),
            (4, vec![("a\nb".into(), true), ("n".into(), false)]),
        ]
    );
    let incomplete = scan_delimited("a,b\n\"c,d", ',', '"');
    assert_eq!(incomplete.records.len(), 1);
    assert_eq!(incomplete.unterminated_quote_at_line, Some(2));
}
