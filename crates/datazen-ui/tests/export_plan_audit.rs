use datazen_ui_api::{format_extension, BatchExportDataFormat as ExportDataFormat};

#[test]
fn audit_format_extension_matches_ts_for_every_format() {
    for (format, ext) in [
        (ExportDataFormat::Csv, "csv"),
        (ExportDataFormat::Tsv, "tsv"),
        (ExportDataFormat::Json, "json"),
        (ExportDataFormat::Markdown, "md"),
        (ExportDataFormat::SqlInsert, "sql"),
        (ExportDataFormat::SqlUpdate, "sql"),
        (ExportDataFormat::Xlsx, "xlsx"),
        (ExportDataFormat::Parquet, "parquet"),
    ] {
        assert_eq!(format_extension(format), ext);
    }
}
