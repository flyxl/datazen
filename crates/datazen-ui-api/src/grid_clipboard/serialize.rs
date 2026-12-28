use serde_json::Value;

use crate::data_table_context_menu::{
    cell_to_text, escape_delimited, escape_html_cell, escape_markdown_cell_text,
    row_to_named_record, table_width,
};

use super::types::{ClipboardFormat, SerializeCellsOptions};

pub fn escape_csv_field(value: &Value) -> String {
    escape_delimited(&cell_to_text(value, ""), ",")
}

pub fn escape_markdown_field(value: &Value) -> String {
    escape_markdown_cell_text(&cell_to_text(value, ""))
}

pub fn escape_html_cell_text(text: &str) -> String {
    escape_html_cell(text)
}

pub fn escape_markdown_cell_text_value(text: &str) -> String {
    escape_markdown_cell_text(text)
}

pub fn serialize_clipboard_cells(rows: &[Vec<Value>], options: &SerializeCellsOptions) -> String {
    options.serialize_with(rows, cell_to_text, row_to_named_record)
}

impl SerializeCellsOptions {
    /// Share format, quoting and header rules. The grid and context menu
    /// differ only in number display and how they name JSON fields.
    pub fn serialize_with(
        &self,
        rows: &[Vec<Value>],
        cell_to_text: fn(&Value, &str) -> String,
        row_to_named_record: fn(&[String], &[Value]) -> serde_json::Map<String, Value>,
    ) -> String {
        let null_literal = self.null_literal.as_str();
        if self.format == ClipboardFormat::Json {
            fn json<T: serde::Serialize + ?Sized>(rows: &T, indent: usize) -> String {
                if indent == 0 {
                    serde_json::to_string(rows)
                } else {
                    serde_json::to_string_pretty(rows)
                }
                .unwrap_or_else(|_| "[]".to_owned())
            }
            if !self.json_objects {
                return json(rows, self.json_indent);
            }
            let records: Vec<_> = rows
                .iter()
                .map(|row| row_to_named_record(&self.column_names, row))
                .collect();
            return json(&records, self.json_indent);
        }

        let width = table_width(rows, &self.column_names);
        let cells_of = |row: &[Value]| -> Vec<String> {
            (0..width)
                .map(|index| cell_to_text(row.get(index).unwrap_or(&Value::Null), null_literal))
                .collect()
        };

        if self.format == ClipboardFormat::Plain {
            let mut lines = Vec::new();
            if self.include_header == Some(true) && !self.column_names.is_empty() {
                lines.push(self.column_names.join("\t"));
            }
            for row in rows {
                lines.push(cells_of(row).join("\t"));
            }
            return lines.join("\n");
        }

        if self.format == ClipboardFormat::Html {
            let mut lines = vec!["<table>".to_owned()];
            if !self.column_names.is_empty() {
                let head: String = self
                    .column_names
                    .iter()
                    .map(|name| format!("<th>{}</th>", escape_html_cell(name)))
                    .collect();
                lines.push(format!("<thead><tr>{head}</tr></thead>"));
            }
            if !rows.is_empty() {
                lines.push("<tbody>".to_owned());
                for row in rows {
                    let cells: String = cells_of(row)
                        .iter()
                        .map(|cell| format!("<td>{}</td>", escape_html_cell(cell)))
                        .collect();
                    lines.push(format!("<tr>{cells}</tr>"));
                }
                lines.push("</tbody>".to_owned());
            }
            lines.push("</table>".to_owned());
            return lines.join("\n");
        }

        if self.format == ClipboardFormat::Markdown {
            let head: Vec<String> = if self.column_names.is_empty() {
                vec![String::new(); width]
            } else {
                self.column_names.clone()
            };
            let head_cells: Vec<String> = head
                .iter()
                .map(|name| escape_markdown_cell_text(name))
                .collect();
            let separator: Vec<&str> = head.iter().map(|_| "---").collect();
            let mut lines = vec![
                format!("| {} |", head_cells.join(" | ")),
                format!("| {} |", separator.join(" | ")),
            ];
            for row in rows {
                let cells: Vec<String> = cells_of(row)
                    .iter()
                    .map(|cell| escape_markdown_cell_text(cell))
                    .collect();
                lines.push(format!("| {} |", cells.join(" | ")));
            }
            return lines.join("\n");
        }

        let delimiter = if self.format == ClipboardFormat::Csv {
            ","
        } else {
            "\t"
        };
        let include_header = self
            .include_header
            .unwrap_or(self.format == ClipboardFormat::Csv);
        let mut lines = Vec::new();
        if include_header {
            let header: Vec<String> = (0..width)
                .map(|index| {
                    escape_delimited(
                        self.column_names.get(index).map_or("", String::as_str),
                        delimiter,
                    )
                })
                .collect();
            lines.push(header.join(delimiter));
        }
        for row in rows {
            let cells: Vec<String> = cells_of(row)
                .iter()
                .map(|cell| escape_delimited(cell, delimiter))
                .collect();
            lines.push(cells.join(delimiter));
        }
        lines.join("\n")
    }
}
