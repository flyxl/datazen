//! Contracts shared by native export dialogs and the provided-row formatter.
use std::io::{Cursor, Read};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use datazen_ui::platform::export_format::{
    format_rows_as_xlsx, format_rows_as_xlsx_bytes, ProvidedColumn,
};
use datazen_ui_api::native_batch_export::{BatchExportMode, DataFormat};
use datazen_ui_api::{
    format_extension, BatchExportDataFormat as ExportDataFormat, BatchExportMode as ExportMode,
};
use serde_json::json;

#[test]
fn the_dialog_keeps_its_own_scope_default_and_uses_the_formatter_wire_values() {
    assert_eq!(
        BatchExportMode::default(),
        BatchExportMode::DataAndStructure
    );
    assert_eq!(ExportMode::default(), ExportMode::DataOnly);
    assert_eq!(DataFormat::from_value("unknown"), DataFormat::Csv);
    for (value, extension) in [
        ("csv", "csv"),
        ("tsv", "tsv"),
        ("json", "json"),
        ("markdown", "md"),
        ("xlsx", "xlsx"),
        ("parquet", "parquet"),
        ("sql_insert", "sql"),
        ("sql_update", "sql"),
    ] {
        let format: ExportDataFormat = DataFormat::from_value(value);
        assert_eq!(format.as_str(), value);
        assert_eq!(format.value(), value);
        assert_eq!(format.file_extension(), extension);
        assert_eq!(format_extension(format), extension);
    }
}

#[test]
fn native_and_blob_exports_preserve_the_same_workbook_content() {
    let columns = ["id", "status"].map(|name| ProvidedColumn { name: name.into() });
    let rows = [vec![json!(7), json!("待发货")], vec![json!(9)]];
    let native = format_rows_as_xlsx_bytes(&columns, &rows).unwrap();
    let blob = format_rows_as_xlsx(&columns, &rows).unwrap();
    let decoded = STANDARD.decode(blob.data_base64).unwrap();
    // Creation times can differ. Compare the parts that hold cell values.
    for name in ["xl/sharedStrings.xml", "xl/worksheets/sheet1.xml"] {
        let extract = |bytes: &[u8]| {
            let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
            let mut content = String::new();
            zip.by_name(name)
                .unwrap()
                .read_to_string(&mut content)
                .unwrap();
            content
        };
        let content = extract(&native);
        assert_eq!(content, extract(&decoded));
        if name.ends_with("sharedStrings.xml") {
            assert!(content.contains("待发货"));
        } else {
            assert!(content.contains("<v>9</v>"));
        }
    }
}

#[test]
fn retained_exports_preserve_duplicate_aliases_and_empty_header_boundaries() {
    use datazen_ui::platform::export_format::format_rows_as_bytes;
    let columns = ["z", "a", "z"].map(|name| ProvidedColumn { name: name.into() });
    let encode = |rows: &[Vec<serde_json::Value>], format| {
        let bytes = format_rows_as_bytes("orders", &columns, rows, format, None, None).unwrap();
        String::from_utf8(bytes).unwrap()
    };
    assert_eq!(encode(&[], DataFormat::Csv), "z,a,z");
    assert_eq!(encode(&[], DataFormat::Tsv), "z\ta\tz");
    assert_eq!(
        encode(&[vec![json!(42), json!(true)]], DataFormat::Json),
        "[\n  {\n    \"z\": 42,\n    \"a\": true,\n    \"z\": null\n  }\n]"
    );
}
