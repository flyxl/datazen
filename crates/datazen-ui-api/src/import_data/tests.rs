use serde_json::json;

use super::*;

fn csv_options() -> CsvParseOptions {
    CsvParseOptions::default()
}

#[test]
fn literals_and_format_detection_are_pinned() {
    assert_eq!(ImportFormat::Csv.as_str(), "csv");
    assert_eq!(ImportFormat::Json.as_str(), "json");
    assert_eq!(ImportFormat::Xlsx.as_str(), "xlsx");
    assert_eq!(
        ImportParseErrorKind::UnterminatedQuote.as_str(),
        "unterminated-quote"
    );
    assert_eq!(ImportParseErrorKind::InvalidJson.as_str(), "invalid-json");
    assert_eq!(ImportParseErrorKind::JsonShape.as_str(), "json-shape");
    assert_eq!(ImportParseErrorKind::EmptyFile.as_str(), "empty-file");
    assert_eq!(
        ImportParseErrorKind::UnsupportedSheet.as_str(),
        "unsupported-sheet"
    );
    assert_eq!(ImportEmptyFieldPolicy::Null.as_str(), "null");
    assert_eq!(ImportEmptyFieldPolicy::Empty.as_str(), "empty");
    assert_eq!(IMPORT_ENCODINGS.len(), 6);
    assert_eq!(detect_import_format("DATA.JSON"), Some(ImportFormat::Json));
    assert_eq!(detect_import_format("x.Csv"), Some(ImportFormat::Csv));
    assert_eq!(detect_import_format("a.xlsx"), Some(ImportFormat::Xlsx));
    assert_eq!(detect_import_format("a.txt"), None);
}

#[test]
fn delimiter_sniffing_ignores_quotes_and_stops_at_the_first_line() {
    assert_eq!(detect_csv_delimiter("a,b,c\n1;2;3"), ',');
    assert_eq!(detect_csv_delimiter("a\tb\n1,2"), '\t');
    assert_eq!(detect_csv_delimiter("a;b\n1,2"), ';');
    assert_eq!(detect_csv_delimiter("\"a,b\";c"), ';');
    assert_eq!(detect_csv_delimiter("plain"), ',');
}

#[test]
fn csv_parsing_uses_the_header_and_preserves_physical_lines() {
    let result = parse_csv_import("name,age\r\nalice,30\r\nbob,40", &csv_options()).unwrap();
    assert_eq!(result.columns, ["name", "age"]);
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.rows[0]["name"], json!("alice"));
    assert_eq!(result.rows[0]["age"], json!("30"));
    assert_eq!(result.row_origins, [2, 3]);
    assert!(result.diagnostics.is_empty());
}

#[test]
fn csv_quoted_newlines_and_crlf_are_field_content() {
    let result = parse_csv_import("name,note\nalice,\"a\r\nb\"\n", &csv_options()).unwrap();
    assert_eq!(result.rows[0]["note"], json!("a\nb"));
    assert_eq!(result.rows.len(), 1);
    assert_eq!(result.row_origins, [2]);
}

#[test]
fn csv_blank_lines_and_trailing_breaks_do_not_add_rows() {
    let result = parse_csv_import("a,b\n\n1,2\n   \n3,4\n", &csv_options()).unwrap();
    assert_eq!(result.rows.len(), 2);
    assert_eq!(result.row_origins, [3, 5]);
    assert_eq!(
        parse_csv_import("a,b\n", &csv_options())
            .unwrap()
            .rows
            .len(),
        0
    );
    assert!(parse_csv_import("", &csv_options())
        .unwrap()
        .columns
        .is_empty());
}

#[test]
fn csv_empty_field_policy_distinguishes_unquoted_empty_from_quoted() {
    let result = parse_csv_import("a,b\n,\"\"", &csv_options()).unwrap();
    assert!(result.rows[0]["a"].is_null());
    assert_eq!(result.rows[0]["b"], json!(""));
    let empty_policy = CsvParseOptions {
        empty_unquoted_as: ImportEmptyFieldPolicy::Empty,
        ..csv_options()
    };
    let result = parse_csv_import("a,b\n,", &empty_policy).unwrap();
    assert_eq!(result.rows[0]["a"], json!(""));
    assert_eq!(result.rows[0]["b"], json!(""));
}

#[test]
fn csv_missing_cells_use_the_policy_and_report_ragged_rows() {
    let result = parse_csv_import("a,b,c\n1", &csv_options()).unwrap();
    assert!(result.rows[0]["b"].is_null());
    assert!(result.rows[0]["c"].is_null());
    assert_eq!(
        result.diagnostics,
        vec![ImportDiagnostic::RaggedRow {
            line: 2,
            expected: 3,
            got: 1
        }]
    );
}

#[test]
fn csv_duplicate_columns_are_diagnosed_without_renaming() {
    let result = parse_csv_import("Name,name\n1,2", &csv_options()).unwrap();
    assert_eq!(result.columns, ["Name", "name"]);
    assert_eq!(
        result.diagnostics,
        vec![ImportDiagnostic::DuplicateColumn {
            column: "name".to_owned()
        }]
    );
    let no_header = CsvParseOptions {
        first_row_is_header: false,
        ..csv_options()
    };
    assert_eq!(
        parse_csv_import("a;b", &no_header).unwrap().columns,
        ["column_1", "column_2"]
    );
}

#[test]
fn csv_unterminated_quote_and_bad_options_are_fatal() {
    let error = parse_csv_import("a,b\n1,\"oops", &csv_options()).unwrap_err();
    assert_eq!(error.kind, ImportParseErrorKind::UnterminatedQuote);
    assert_eq!(error.line, Some(2));

    let bad_quote = CsvParseOptions {
        quote_char: "''".to_owned(),
        ..csv_options()
    };
    let error = parse_csv_import("a,b", &bad_quote).unwrap_err();
    assert_eq!(error.kind, ImportParseErrorKind::UnterminatedQuote);
    assert_eq!(error.message, "quoteChar must be a single character");

    let bad_delim = CsvParseOptions {
        delimiter: "||".to_owned(),
        ..csv_options()
    };
    let error = parse_csv_import("a,b", &bad_delim).unwrap_err();
    assert_eq!(error.kind, ImportParseErrorKind::EmptyFile);
    assert_eq!(error.message, "delimiter must be a single character");
}
