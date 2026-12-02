//! Native parsing with bounded source dimensions and workbook expansion.
use std::{
    collections::{BTreeMap, HashSet},
    fmt,
    io::Cursor,
};

use calamine::{DataRef, Reader, Xlsx};
use datazen_ui_api::{
    dedupe_columns, parse_csv_import_bounded, CsvParseOptions, ImportParseResult,
};
use serde::{
    de::{MapAccess, Visitor},
    Deserialize,
};
use serde_json::{Map, Value};

const MAX_ROWS: usize = 25_000;
const MAX_COLUMNS: usize = 128;
const MAX_CELLS: usize = 600_000;
const MAX_XLSX_EXPANDED: u64 = 32 * 1024 * 1024;
const DIMENSIONS: &str = "The import has too many rows or columns.";
const XLSX_ERROR: &str = "Could not read the XLSX workbook.";

pub(super) struct Source {
    pub parsed: ImportParseResult,
    pub sheets: Vec<String>,
    pub chosen_sheet: Option<String>,
}

impl Source {
    fn text(parsed: ImportParseResult) -> Self {
        Self {
            parsed,
            sheets: Vec::new(),
            chosen_sheet: None,
        }
    }
}

fn check(rows: usize, columns: usize) -> Result<(), String> {
    if rows > MAX_ROWS || columns > MAX_COLUMNS || rows.saturating_mul(columns) > MAX_CELLS {
        Err(DIMENSIONS.into())
    } else {
        Ok(())
    }
}

pub(super) fn decode(bytes: &[u8], encoding: &str) -> Result<String, String> {
    if !datazen_ui_api::is_supported_encoding(encoding) {
        return Err("The selected encoding is not supported.".into());
    }
    let decoder = encoding_rs::Encoding::for_label(encoding.as_bytes())
        .ok_or("The selected encoding is not supported.")?;
    decoder
        .decode_without_bom_handling_and_without_replacement(bytes)
        .map(|text| text.trim_start_matches('\u{feff}').to_owned())
        .ok_or_else(|| "The file does not match the selected encoding.".into())
}

pub(super) fn csv(text: &str, options: &CsvParseOptions) -> Result<Source, String> {
    parse_csv_import_bounded(text, options, MAX_ROWS, MAX_COLUMNS, MAX_CELLS)
        .map(Source::text)
        .map_err(|error| error.message)
}

struct OrderedObject(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for OrderedObject {
    fn deserialize<D: serde::Deserializer<'de>>(decoder: D) -> Result<Self, D::Error> {
        struct ObjectVisitor;
        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = OrderedObject;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<OrderedObject, M::Error> {
                let mut fields = Vec::new();
                while let Some((key, value)) = map.next_entry()? {
                    fields.push((key, value));
                }
                Ok(OrderedObject(fields))
            }
        }
        decoder.deserialize_map(ObjectVisitor)
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum JsonSource {
    Many(Vec<OrderedObject>),
    One(OrderedObject),
}

pub(super) fn json(text: &str) -> Result<Source, String> {
    let items = match serde_json::from_str(text) {
        Ok(JsonSource::Many(items)) => items,
        Ok(JsonSource::One(item)) => vec![item],
        Err(_) => return Err("Choose a JSON object or an array of objects.".into()),
    };
    let mut columns = Vec::new();
    let mut seen = HashSet::new();
    for item in &items {
        for (key, _) in &item.0 {
            if seen.insert(key) {
                columns.push(key.clone());
            }
        }
        check(items.len(), columns.len())?;
    }
    let mut diagnostics = Vec::new();
    let source_columns = dedupe_columns(columns.clone(), &mut diagnostics);
    let rows = items
        .iter()
        .map(|item| {
            let fields: BTreeMap<_, _> = item.0.iter().map(|(key, value)| (key, value)).collect();
            columns
                .iter()
                .zip(&source_columns)
                .map(|(key, label)| {
                    (
                        label.clone(),
                        fields
                            .get(key)
                            .map_or(Value::Null, |value| (*value).clone()),
                    )
                })
                .collect()
        })
        .collect();
    Ok(Source::text(ImportParseResult {
        columns: source_columns,
        rows,
        row_origins: vec![0; items.len()],
        diagnostics,
    }))
}

pub(super) fn xlsx(bytes: &[u8], sheet: Option<&str>) -> Result<Source, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| XLSX_ERROR)?;
    let mut remaining = MAX_XLSX_EXPANDED;
    for idx in 0..archive.len() {
        use std::io::Read;
        let entry = archive.by_index(idx).map_err(|_| XLSX_ERROR)?;
        let actual = std::io::copy(&mut entry.take(remaining + 1), &mut std::io::sink())
            .map_err(|_| XLSX_ERROR)?;
        remaining = remaining
            .checked_sub(actual)
            .ok_or("The expanded workbook exceeds the import limit.")?;
    }
    let mut excel = Xlsx::new(Cursor::new(bytes)).map_err(|_| XLSX_ERROR)?;
    let sheets = excel.sheet_names();
    let chosen = sheet
        .or_else(|| sheets.first().map(String::as_str))
        .filter(|name| sheets.iter().any(|sheet| sheet == name))
        .ok_or("The workbook does not contain the selected worksheet.")?
        .to_owned();
    let mut reader = excel
        .worksheet_cells_reader(&chosen)
        .map_err(|_| XLSX_ERROR)?;
    // Sparse input avoids allocating a rectangular range from worksheet metadata.
    let mut sparse: BTreeMap<u32, BTreeMap<u32, Value>> = BTreeMap::new();
    let (mut left, mut right) = (u32::MAX, 0);
    while let Some(cell) = reader.next_cell().map_err(|_| XLSX_ERROR)? {
        let value = xlsx_value(cell.get_value());
        if value.is_null() {
            continue;
        }
        let (row, column) = cell.get_position();
        left = left.min(column);
        right = right.max(column);
        sparse.entry(row).or_default().insert(column, value);
        check(
            sparse.len().saturating_sub(1),
            right.saturating_sub(left).saturating_add(1) as usize,
        )?;
    }
    let mut parsed = ImportParseResult::default();
    if let Some((_, header)) = sparse.pop_first() {
        if !sparse.is_empty() {
            let mut used = HashSet::new();
            let mut labels = Vec::new();
            for column in left..=right {
                let label = header
                    .get(&column)
                    .map(|value| {
                        value
                            .as_str()
                            .map_or_else(|| value.to_string(), str::to_owned)
                    })
                    .unwrap_or_else(|| "__EMPTY".into());
                let mut unique = label.clone();
                let mut suffix = 1;
                while !used.insert(unique.clone()) {
                    unique = format!("{label}_{suffix}");
                    suffix += 1;
                }
                labels.push(unique);
            }
            parsed.columns = dedupe_columns(labels, &mut parsed.diagnostics);
            for (_, mut values) in sparse {
                let record: Map<String, Value> = (left..=right)
                    .zip(&parsed.columns)
                    .map(|(column, name)| {
                        (name.clone(), values.remove(&column).unwrap_or(Value::Null))
                    })
                    .collect();
                parsed.rows.push(record);
                parsed.row_origins.push(0);
            }
        }
    }
    Ok(Source {
        parsed,
        sheets,
        chosen_sheet: Some(chosen),
    })
}

fn xlsx_value(value: &DataRef<'_>) -> Value {
    match value {
        DataRef::Int(value) => Value::from(*value),
        DataRef::Float(value) => xlsx_number(*value),
        DataRef::Bool(value) => Value::from(*value),
        DataRef::DateTime(value) => xlsx_number(value.as_f64()),
        DataRef::String(value) | DataRef::DateTimeIso(value) | DataRef::DurationIso(value) => {
            Value::from(value.clone())
        }
        DataRef::SharedString(value) => Value::from(*value),
        DataRef::Error(_) | DataRef::Empty => Value::Null,
    }
}

fn xlsx_number(number: f64) -> Value {
    if number.fract() == 0.0 && number >= i64::MIN as f64 && number < i64::MAX as f64 {
        Value::from(number as i64)
    } else {
        Value::from(number)
    }
}
