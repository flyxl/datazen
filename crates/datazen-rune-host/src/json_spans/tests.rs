use super::*;

#[test]
fn validated_spans_preserve_unknown_numeric_lexemes_and_nested_escaped_bytes() {
    let input = br#" [
      {"key": [1.2300e+3, {"escaped":"line\n\u0061\"[{}]"}], "unknown":12345678901234567890},
       "value\u0061",
       -0.000
    ] "#;
    let _: serde_json::Value = serde_json::from_slice(input).unwrap();
    let mut scan = SpanReader::new(input, || "invalid fixture");
    scan.take(b'[').unwrap();
    let start = scan.value().unwrap();
    assert_eq!(
        scan.slice(start),
        br#"{"key": [1.2300e+3, {"escaped":"line\n\u0061\"[{}]"}], "unknown":12345678901234567890}"#
    );
    scan.take(b',').unwrap();
    let escaped = scan.string().unwrap();
    assert_eq!(scan.slice(escaped), br#""value\u0061""#);
    scan.take(b',').unwrap();
    let number = scan.value().unwrap();
    assert_eq!(scan.slice(number), b"-0.000");
    scan.take(b']').unwrap();
    assert_eq!(scan.peek(), None);
    assert_eq!(scan.offset(), input.len());
    assert_eq!(scan.take(b','), Err("invalid fixture"));
}
