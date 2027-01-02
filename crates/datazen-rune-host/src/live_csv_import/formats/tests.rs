use super::*;
use datazen_ui_api::ImportDiagnostic;
use serde_json::json as value;
use std::io::Write;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

#[test]
fn strict_decoding_checks_the_existing_allowlist_and_real_encoding() {
    assert_eq!(decode("\u{feff}A🚀".as_bytes(), "utf-8").unwrap(), "A🚀");
    assert_eq!(decode(&[0xc4, 0xe3, 0xba, 0xc3], "gbk").unwrap(), "你好");
    assert_eq!(
        decode(&[0xff], "utf-8").unwrap_err(),
        "The file does not match the selected encoding."
    );
    assert_eq!(
        decode(b"text", "weird").unwrap_err(),
        "The selected encoding is not supported."
    );
}

#[test]
fn actual_json_preserves_first_seen_columns_missing_values_and_typed_rows() {
    let source = json(r#"[{"z":1},{"b":2,"z":3}]"#).unwrap();
    assert_eq!(source.parsed.columns, ["z", "b"]);
    assert_eq!(source.parsed.rows[0]["z"], value!(1));
    assert_eq!(source.parsed.rows[0]["b"], Value::Null);
    assert_eq!(source.parsed.rows[1]["z"], value!(3));
    assert_eq!(source.parsed.rows[1]["b"], value!(2));
    assert_eq!(source.parsed.row_origins, [0, 0]);
    assert!(source.parsed.diagnostics.is_empty());
    assert!(source.sheets.is_empty());
    assert!(source.chosen_sheet.is_none());
    let single = json(r#"{"only":true,"z":1,"z":2,"note":"O'Reilly"}"#).unwrap();
    assert_eq!(single.parsed.columns, ["only", "z", "note"]);
    assert_eq!(single.parsed.rows[0]["only"], value!(true));
    assert_eq!(single.parsed.rows[0]["z"], value!(2));
    assert_eq!(single.parsed.rows[0]["note"], value!("O'Reilly"));
    assert_eq!(single.parsed.row_origins, [0]);
    assert_eq!(json("[]").unwrap().parsed, ImportParseResult::default());
}

#[test]
fn actual_json_rejects_bad_shapes_and_all_three_dimension_caps() {
    for invalid in ["[", "\"", "42", "null", r#"[{"id":1},2]"#] {
        assert_eq!(
            json(invalid).err().as_deref(),
            Some("Choose a JSON object or an array of objects."),
            "{invalid}"
        );
    }
    fn object(columns: usize) -> String {
        format!(
            "{{{}}}",
            (0..columns)
                .map(|column| format!(r#""c{column}":1"#))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
    let too_many_rows = format!("[{}{{}}]", "{},".repeat(MAX_ROWS));
    let too_many_columns = object(MAX_COLUMNS + 1);
    let too_many_cells = format!("[{}{}]", "{}, ".repeat(MAX_CELLS / 100), object(100));
    for invalid in [too_many_rows, too_many_columns, too_many_cells] {
        assert_eq!(json(&invalid).err().as_deref(), Some(DIMENSIONS));
    }
}

#[test]
fn actual_csv_preserves_quotes_nulls_diagnostics_and_source_lines() {
    let options = CsvParseOptions::default();
    let source = csv(
        "id,note,empty,nullable\n1,O'Reilly,\"\",\n2,\"a,b\",x,y\n",
        &options,
    )
    .unwrap();
    assert_eq!(source.parsed.columns, ["id", "note", "empty", "nullable"]);
    assert_eq!(source.parsed.rows[0]["note"], value!("O'Reilly"));
    assert_eq!(source.parsed.rows[0]["empty"], value!(""));
    assert_eq!(source.parsed.rows[0]["nullable"], Value::Null);
    assert_eq!(source.parsed.rows[1]["note"], value!("a,b"));
    assert_eq!(source.parsed.row_origins, [2, 3]);
    assert!(source.parsed.diagnostics.is_empty());

    let duplicate = csv("id,ID,note\n1,2\n", &options).unwrap().parsed;
    assert_eq!(duplicate.columns, ["id", "ID", "note"]);
    assert_eq!(duplicate.rows[0]["note"], Value::Null);
    assert_eq!(
        duplicate.diagnostics,
        [
            ImportDiagnostic::DuplicateColumn {
                column: "ID".into()
            },
            ImportDiagnostic::RaggedRow {
                line: 2,
                expected: 3,
                got: 2
            },
        ]
    );
    assert!(csv("id\n\"unterminated", &options)
        .err()
        .unwrap()
        .starts_with("Unterminated quoted field"));
    let too_many_rows = format!("id\n{}", "1\n".repeat(MAX_ROWS + 1));
    let too_many_columns = format!("{}last\n", "x,".repeat(MAX_COLUMNS));
    for invalid in [too_many_rows, too_many_columns] {
        assert_eq!(csv(&invalid, &options).err().as_deref(), Some(DIMENSIONS));
    }
    assert_eq!(
        csv("", &options).unwrap().parsed,
        ImportParseResult::default()
    );
}

fn zip_options() -> SimpleFileOptions {
    SimpleFileOptions::default().compression_method(CompressionMethod::Deflated)
}

fn workbook() -> Vec<u8> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let namespace = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
    let relations = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let package = "http://schemas.openxmlformats.org/package/2006/relationships";
    let mut book = format!(r#"<workbook xmlns="{namespace}" xmlns:r="{relations}"><sheets>"#);
    let mut links = format!(r#"<Relationships xmlns="{package}">"#);
    let header = r#"<row r="1"><c r="A1" t="inlineStr"><is><t>id</t></is></c><c r="B1" t="inlineStr"><is><t>note</t></is></c></row>"#;
    for (index, name) in [(1, "Headers"), (2, "Records")] {
        book.push_str(&format!(
            r#"<sheet name="{name}" sheetId="{index}" r:id="rId{index}"/>"#
        ));
        links.push_str(&format!(r#"<Relationship Id="rId{index}" Type="{relations}/worksheet" Target="worksheets/sheet{index}.xml"/>"#));
        let data = if index == 1 {
            ""
        } else {
            r#"<row r="2"><c r="A2"><v>31</v></c><c r="B2" t="inlineStr"><is><t>第二页</t></is></c></row>"#
        };
        archive
            .start_file(format!("xl/worksheets/sheet{index}.xml"), zip_options())
            .unwrap();
        write!(
            archive,
            r#"<worksheet xmlns="{namespace}"><sheetData>{header}{data}</sheetData></worksheet>"#
        )
        .unwrap();
    }
    for (name, xml) in [
        ("xl/workbook.xml", book + "</sheets></workbook>"),
        ("xl/_rels/workbook.xml.rels", links + "</Relationships>"),
        ("_rels/.rels", format!(r#"<Relationships xmlns="{package}"><Relationship Id="rId1" Type="{relations}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#)),
        ("[Content_Types].xml", r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/worksheets/sheet2.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>"#.into()),
    ] {
        archive.start_file(name, zip_options()).unwrap();
        archive.write_all(xml.as_bytes()).unwrap();
    }
    archive.finish().unwrap().into_inner()
}

#[test]
fn actual_xlsx_selects_real_worksheets_and_preserves_typed_values() {
    let bytes = workbook();
    let first = xlsx(&bytes, None).unwrap();
    assert_eq!(first.sheets, ["Headers", "Records"]);
    assert_eq!(first.chosen_sheet.as_deref(), Some("Headers"));
    assert_eq!(first.parsed, ImportParseResult::default());
    let selected = xlsx(&bytes, Some("Records")).unwrap();
    assert_eq!(selected.sheets, first.sheets);
    assert_eq!(selected.chosen_sheet.as_deref(), Some("Records"));
    assert_eq!(selected.parsed.columns, ["id", "note"]);
    assert_eq!(selected.parsed.rows[0]["id"], value!(31));
    assert_eq!(selected.parsed.rows[0]["note"], value!("第二页"));
    assert_eq!(selected.parsed.row_origins, [0]);
    assert!(selected.parsed.diagnostics.is_empty());
    assert_eq!(
        xlsx(&bytes, Some("Missing")).err().as_deref(),
        Some("The workbook does not contain the selected worksheet.")
    );
    assert_eq!(xlsx(b"not a zip", None).err().as_deref(), Some(XLSX_ERROR));
}

#[test]
fn actual_xlsx_rejects_expansion_before_workbook_parsing() {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    archive.start_file("oversize.xml", zip_options()).unwrap();
    let block = [b' '; 8192];
    for _ in 0..MAX_XLSX_EXPANDED / block.len() as u64 {
        archive.write_all(&block).unwrap();
    }
    archive.write_all(b" ").unwrap();
    let bytes = archive.finish().unwrap().into_inner();
    assert!(bytes.len() < 1024 * 1024);
    assert_eq!(
        xlsx(&bytes, None).err().as_deref(),
        Some("The expanded workbook exceeds the import limit.")
    );
}
