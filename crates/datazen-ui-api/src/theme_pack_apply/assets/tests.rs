use super::*;

#[test]
fn charts_json_keeps_only_nonempty_string_arrays() {
    let bytes = br##"{"series":["#f00","#0f0"],"bad":[1,2],"empty":[],"other":"x"}"##;
    let parsed = parse_charts_json(bytes).unwrap();
    assert_eq!(parsed["series"], ["#f00", "#0f0"]);
    assert!(!parsed.contains_key("bad"));
    assert!(!parsed.contains_key("empty"));
    assert!(!parsed.contains_key("other"));
}

#[test]
fn charts_json_rejects_empty_and_malformed_payloads() {
    assert_eq!(parse_charts_json(br#"{}"#), None);
    assert_eq!(parse_charts_json(br#"[]"#), None);
    assert_eq!(parse_charts_json(b"not json"), None);
    assert_eq!(parse_charts_json(&[0xff, 0xfe]), None);
}

#[test]
fn icon_probing_tries_extensions_in_order_and_skips_empty_files() {
    let result = probe_icon(
        |path| {
            if path == "icons/logo.webp" {
                Some(Vec::new())
            } else if path == "icons/logo.png" {
                Some(vec![1, 2, 3])
            } else {
                None
            }
        },
        "icons",
        "logo",
    );
    assert_eq!(result, Some(("icons/logo.png".to_owned(), vec![1, 2, 3])));

    let none = probe_icon(|_| None, "icons", "logo");
    assert_eq!(none, None);
}
