use super::DataGrid;

impl DataGrid {
    /// The React column sizing rule from useColumnResize, including the
    /// header controls' reserved space and a sample of at most 20 rows.
    pub(crate) fn size_query_columns(&mut self) {
        let widths = self
            .columns
            .iter()
            .enumerate()
            .map(|(index, name)| {
                let ty = self
                    .query_column_type(index as u32)
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                let type_width: f32 = if ty.contains("bool") {
                    80.0
                } else if ty.contains("serial")
                    || ty.contains("bigint")
                    || matches!(ty.as_str(), "integer" | "int4" | "int2" | "smallint")
                {
                    90.0
                } else if ["numeric", "decimal", "float", "double", "real"]
                    .iter()
                    .any(|part| ty.contains(part))
                {
                    100.0
                } else if ty.contains("date") || ty.contains("timestamp") {
                    180.0
                } else if ty.contains("json") {
                    260.0
                } else {
                    150.0
                };
                let header = name.encode_utf16().count() as f32 * 6.5 + 56.0;
                let samples = self
                    .source
                    .iter()
                    .flatten()
                    .take(20)
                    .filter_map(|row| row.get(index))
                    .map(|value| value.encode_utf16().count())
                    .max()
                    .unwrap_or(0);
                let data = samples as f32 * 7.5 + 24.0;
                type_width.max(header).max(data).min(400.0).round() as u32
            })
            .collect();
        self.set_column_widths(widths);
    }
}
