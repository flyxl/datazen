//! Export wire values shared by the grid, the export dialogs and the host.

wire_enum! {
    /// React `BatchExportOutputMode = 'single' | 'zip'`.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum BatchExportOutputMode {
        #[default]
        Single => "single",
        Zip => "zip",
    }
}

wire_enum! {
    /// React `BatchExportMode = 'data_only' | 'structure_only' | 'data_and_structure'`.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum BatchExportMode {
        #[default]
        DataOnly => "data_only",
        StructureOnly => "structure_only",
        DataAndStructure => "data_and_structure",
    }
}

wire_enum! {
    /// React `BatchExportDataFormat` — the eight wire spellings the Rust exporter
    /// accepts (`commands/file.ts::ExportDataFormat`).
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum BatchExportDataFormat {
        #[default]
        Csv => "csv",
        Tsv => "tsv",
        Json => "json",
        Markdown => "markdown",
        SqlInsert => "sql_insert",
        SqlUpdate => "sql_update",
        Xlsx => "xlsx",
        Parquet => "parquet",
    }
}

impl std::fmt::Display for BatchExportDataFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

wire_enum! {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum ExportScope {
        #[default]
        CurrentPage => "current_page",
        Selected => "selected",
        EntireTable => "entire_table",
        FilteredTable => "filtered_table",
    }
}

impl ExportScope {
    pub fn value(self) -> &'static str {
        self.as_str()
    }

    pub fn from_value(value: &str) -> Self {
        [Self::Selected, Self::EntireTable, Self::FilteredTable]
            .into_iter()
            .find(|scope| scope.as_str() == value)
            .unwrap_or_default()
    }

    pub fn is_streaming(self) -> bool {
        !self.is_provided()
    }

    pub fn is_provided(self) -> bool {
        matches!(self, Self::CurrentPage | Self::Selected)
    }
}

pub type ExportDataFormat = BatchExportDataFormat;
pub type ExportDataScope = ExportScope;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod batch_contract_tests;
