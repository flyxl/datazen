use super::ClipboardFormat as SerializeFormat;
use super::*;
use serde_json::{json, Value};

fn rows(values: &[&[&str]]) -> Vec<Vec<Value>> {
    values
        .iter()
        .map(|row| {
            row.iter()
                .map(|value| Value::String((*value).to_owned()))
                .collect()
        })
        .collect()
}

#[test]
fn escape_helpers_cover_csv_html_and_markdown() {
    assert_eq!(escape_csv_field(&Value::Null), "");
    assert_eq!(escape_csv_field(&json!("a,b")), "\"a,b\"");
    assert_eq!(escape_csv_field(&json!("say \"hi\"")), "\"say \"\"hi\"\"\"");
    assert_eq!(escape_csv_field(&json!(7)), "7");
    assert_eq!(escape_markdown_field(&json!("a|b\nc")), "a\\|b<br>c");
    assert_eq!(escape_markdown_field(&json!("a\\b")), "a\\\\b");
    assert_eq!(escape_html_cell_text("a&b<c>d"), "a&amp;b&lt;c&gt;d");
    assert_eq!(escape_markdown_cell_text_value("a\r\nb\rc"), "a<br>b<br>c");
}

#[test]
fn delimited_serialization_uses_one_kernel_with_header_defaults() {
    let data = rows(&[&["a", "b\tc"], &["d", "e"]]);
    let tsv = serialize_clipboard_cells(
        &data,
        &SerializeCellsOptions::new(ClipboardFormat::Tsv, vec!["h1".to_owned(), "h2".to_owned()]),
    );
    assert_eq!(tsv, "a\t\"b\tc\"\nd\te");
    let csv = serialize_clipboard_cells(
        &data,
        &SerializeCellsOptions::new(ClipboardFormat::Csv, vec!["h1".to_owned(), "h2".to_owned()]),
    );
    assert_eq!(csv, "h1,h2\na,b\tc\nd,e");
    let plain = serialize_clipboard_cells(
        &data,
        &SerializeCellsOptions::new(ClipboardFormat::Plain, vec!["h1".to_owned()]),
    );
    assert_eq!(plain, "a\nd");
}

#[test]
fn json_serialization_supports_arrays_objects_and_indent() {
    let data = vec![vec![json!(1), Value::String("a".to_owned())]];
    let names = vec!["id".to_owned(), "name".to_owned()];
    let mut options = SerializeCellsOptions::new(ClipboardFormat::Json, names.clone());
    assert_eq!(serialize_clipboard_cells(&data, &options), "[[1,\"a\"]]");
    options.json_objects = true;
    assert_eq!(
        serialize_clipboard_cells(&data, &options),
        "[{\"id\":1,\"name\":\"a\"}]"
    );
    options.json_indent = 2;
    assert!(serialize_clipboard_cells(&data, &options).contains('\n'));
}

#[test]
fn html_and_markdown_serialization_always_write_a_header() {
    let data = rows(&[&["x", "y"]]);
    let html = serialize_clipboard_cells(
        &data,
        &SerializeCellsOptions::new(ClipboardFormat::Html, vec!["h".to_owned()]),
    );
    assert!(html.contains("<thead><tr><th>h</th></tr></thead>"));
    assert!(html.contains("<td>x</td>"));
    let markdown = serialize_clipboard_cells(
        &data,
        &SerializeCellsOptions::new(ClipboardFormat::Markdown, vec!["h".to_owned()]),
    );
    assert_eq!(markdown, "| h |\n| --- |\n| x |");
}

#[test]
fn null_literal_and_include_header_are_honored() {
    let data = vec![vec![Value::Null, Value::String(String::new())]];
    let mut options =
        SerializeCellsOptions::new(ClipboardFormat::Csv, vec!["a".to_owned(), "b".to_owned()]);
    options.null_literal = "NULL".to_owned();
    options.include_header = Some(false);
    assert_eq!(serialize_clipboard_cells(&data, &options), "NULL,");
}

#[test]
fn serializers_quote_and_shape_values() {
    let rows = vec![
        vec![Value::String("a\tb".to_owned()), Value::Null],
        vec![Value::String("x\"y".to_owned()), Value::Number(2.into())],
    ];
    assert_eq!(
        serialize_data_table_rows_as_tsv(&rows),
        "\"a\tb\"\t\n\"x\"\"y\"\t2"
    );
    let names = vec!["c1".to_owned(), "c2".to_owned()];
    assert_eq!(
        serialize_data_table_rows_as_csv(&names, &rows),
        "c1,c2\na\tb,\n\"x\"\"y\",2"
    );
    assert_eq!(
        serialize_data_table_rows_as_json(&names, &rows),
        serde_json::to_string_pretty(&json!([
            {"c1": "a\tb", "c2": null},
            {"c1": "x\"y", "c2": 2}
        ]))
        .unwrap()
    );
    assert_eq!(
        serialize_data_table_column_values(0, &rows),
        "\"a\tb\"\n\"x\"\"y\""
    );
    assert_eq!(serialize_data_table_column_values(-1, &rows), "");
}

#[test]
fn explicit_formats_escape_html_markdown_and_plain() {
    let rows = vec![vec![Value::String("a&b|c\nd".to_owned())]];
    let html = serialize_cells(&rows, SerializeFormat::Html, &["h".to_owned()], false);
    assert!(html.contains("<th>h</th>"));
    assert!(html.contains("<td>a&amp;b|c\nd</td>"));
    let markdown = serialize_cells(&rows, SerializeFormat::Markdown, &["h".to_owned()], false);
    assert!(markdown.contains("a&b\\|c<br>d"));
    let plain = serialize_cells(&rows, SerializeFormat::Plain, &[], false);
    assert_eq!(plain, "a&b|c\nd");
}
