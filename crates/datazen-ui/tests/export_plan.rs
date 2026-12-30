//! Export wire names and filename extensions shared with the native dialogs.
use datazen_ui_api::{format_extension, BatchExportDataFormat as ExportDataFormat};

#[test]
fn export_data_format_wire_names_match_typescript() {
    assert_eq!(ExportDataFormat::Csv.as_str(), "csv");
    assert_eq!(ExportDataFormat::Tsv.as_str(), "tsv");
    assert_eq!(ExportDataFormat::Json.as_str(), "json");
    assert_eq!(ExportDataFormat::Markdown.as_str(), "markdown");
    assert_eq!(ExportDataFormat::SqlInsert.as_str(), "sql_insert");
    assert_eq!(ExportDataFormat::SqlUpdate.as_str(), "sql_update");
    assert_eq!(ExportDataFormat::Xlsx.as_str(), "xlsx");
    assert_eq!(ExportDataFormat::Parquet.as_str(), "parquet");
    assert_eq!(ExportDataFormat::Parquet.to_string(), "parquet");
}

#[test]
fn format_extension_matches_data_format() {
    assert_eq!(format_extension(ExportDataFormat::Csv), "csv");
    assert_eq!(format_extension(ExportDataFormat::Tsv), "tsv");
    assert_eq!(format_extension(ExportDataFormat::Json), "json");
    assert_eq!(format_extension(ExportDataFormat::Markdown), "md");
    assert_eq!(format_extension(ExportDataFormat::SqlInsert), "sql");
    assert_eq!(format_extension(ExportDataFormat::SqlUpdate), "sql");
    assert_eq!(format_extension(ExportDataFormat::Xlsx), "xlsx");
    assert_eq!(format_extension(ExportDataFormat::Parquet), "parquet");
}
