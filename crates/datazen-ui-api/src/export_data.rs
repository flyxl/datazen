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
mod tests {
    use super::*;

    #[test]
    fn format_alias_pins_all_eight_wire_literals() {
        let cases = [
            (ExportDataFormat::Csv, "csv"),
            (ExportDataFormat::Tsv, "tsv"),
            (ExportDataFormat::Json, "json"),
            (ExportDataFormat::Markdown, "markdown"),
            (ExportDataFormat::Xlsx, "xlsx"),
            (ExportDataFormat::Parquet, "parquet"),
            (ExportDataFormat::SqlInsert, "sql_insert"),
            (ExportDataFormat::SqlUpdate, "sql_update"),
        ];
        for (value, literal) in cases {
            assert_eq!(value.as_str(), literal);
            assert_eq!(value.to_string(), literal);
        }
    }

    #[test]
    fn scope_alias_pins_all_four_wire_literals_and_provided_split() {
        let cases = [
            (ExportDataScope::CurrentPage, "current_page", true),
            (ExportDataScope::Selected, "selected", true),
            (ExportDataScope::EntireTable, "entire_table", false),
            (ExportDataScope::FilteredTable, "filtered_table", false),
        ];
        for (value, literal, provided) in cases {
            assert_eq!(value.as_str(), literal);
            assert_eq!(value.is_provided(), provided);
        }
    }

    #[test]
    fn aliases_are_identical_to_the_canonical_definitions() {
        let format: ExportDataFormat = crate::BatchExportDataFormat::Csv;
        let scope: ExportDataScope = crate::ExportScope::CurrentPage;
        assert_eq!(format.as_str(), "csv");
        assert_eq!(scope.as_str(), "current_page");
        let _: crate::BatchExportDataFormat = format;
        let _: crate::ExportScope = scope;
    }

    #[test]
    fn crate_root_surface_is_reexported() {
        let _: Option<crate::ExportDataFormat> = None;
        let _: Option<crate::ExportDataScope> = None;
    }
    #[test]
    fn scope_literals_and_the_provided_split() {
        assert_eq!(ExportScope::CurrentPage.as_str(), "current_page");
        assert_eq!(ExportScope::Selected.as_str(), "selected");
        assert_eq!(ExportScope::EntireTable.as_str(), "entire_table");
        assert_eq!(ExportScope::FilteredTable.as_str(), "filtered_table");
        assert!(ExportScope::CurrentPage.is_provided());
        assert!(ExportScope::Selected.is_provided());
        assert!(!ExportScope::EntireTable.is_provided());
        assert!(!ExportScope::FilteredTable.is_provided());
    }

    #[test]
    fn dialog_scope_values_round_trip_and_unknown_values_use_the_current_page() {
        for scope in [
            ExportScope::CurrentPage,
            ExportScope::Selected,
            ExportScope::EntireTable,
            ExportScope::FilteredTable,
        ] {
            assert_eq!(ExportScope::from_value(scope.value()), scope);
            assert_eq!(scope.is_streaming(), !scope.is_provided());
        }
        assert_eq!(ExportScope::from_value("unknown"), ExportScope::CurrentPage);
    }
}
#[cfg(test)]
mod batch_contract_tests {
    #[test]
    fn crate_root_surface_is_reexported() {
        let _: Option<crate::BatchExportDataFormat> = None;
        let _: Option<crate::BatchExportMode> = None;
        let _: Option<crate::BatchExportOutputMode> = None;
    }
}
