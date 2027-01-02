
use crate::components::connection::batch_export_dialog::DataFormat;
use crate::i18n::t;
pub use datazen_ui_api::ExportScope;

pub const ARRAY_EXPORT_FORMATS: [DataFormat; 8] = [
    DataFormat::Csv,
    DataFormat::Tsv,
    DataFormat::Json,
    DataFormat::Markdown,
    DataFormat::Xlsx,
    DataFormat::Parquet,
    DataFormat::SqlInsert,
    DataFormat::SqlUpdate,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportFormatOption {
    pub format: DataFormat,
    pub disabled: bool,
    pub disabled_reason_key: Option<&'static str>,
}

pub fn build_format_options(
    scope: ExportScope,
    is_desktop: bool,
    has_key_column: bool,
) -> Vec<ExportFormatOption> {
    ARRAY_EXPORT_FORMATS
        .into_iter()
        .map(|format| format_availability(format, scope.is_streaming(), is_desktop, has_key_column))
        .collect()
}

pub(crate) fn format_availability(
    format: DataFormat,
    streaming: bool,
    is_desktop: bool,
    has_key_column: bool,
) -> ExportFormatOption {
    let disabled_reason_key = match format {
        DataFormat::SqlUpdate if !has_key_column => Some("export.formatDisabledNoKey"),
        DataFormat::Parquet if !is_desktop || !streaming => {
            Some("export.formatDisabledParquetRustOnly")
        }
        _ if !is_desktop && streaming && format != DataFormat::Csv => {
            Some("export.formatDisabledWebSqlScope")
        }
        _ => None,
    };
    ExportFormatOption {
        format,
        disabled: disabled_reason_key.is_some(),
        disabled_reason_key,
    }
}

pub fn format_option<'a>(
    options: &'a [ExportFormatOption],
    format: DataFormat,
) -> Option<&'a ExportFormatOption> {
    options.iter().find(|o| o.format == format)
}

pub fn disabled_reason_keys(options: &[ExportFormatOption]) -> Vec<&'static str> {
    let mut keys: Vec<&'static str> = Vec::new();
    for option in options {
        if let (true, Some(key)) = (option.disabled, option.disabled_reason_key) {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }
    keys
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportScopeOption {
    pub scope: ExportScope,
    pub label: String,
    pub disabled: bool,
}

pub fn build_scope_options(
    row_count: usize,
    selected_count: usize,
    entire: Option<Option<u64>>,
    filtered: bool,
) -> Vec<ExportScopeOption> {
    let rows = t("common.rows");
    let mut options = vec![
        ExportScopeOption {
            scope: ExportScope::CurrentPage,
            label: format!("{} ({row_count} {rows})", t("export.currentPage"),),
            disabled: false,
        },
        ExportScopeOption {
            scope: ExportScope::Selected,
            label: format!("{} ({selected_count} {rows})", t("export.selectedRows")),
            disabled: selected_count == 0,
        },
    ];
    if filtered {
        options.push(ExportScopeOption {
            scope: ExportScope::FilteredTable,
            label: t("export.filteredTable").to_owned(),
            disabled: false,
        });
    }
    if let Some(total) = entire {
        options.push(ExportScopeOption {
            scope: ExportScope::EntireTable,
            label: match total {
                Some(total) => format!("{} ({total} {rows})", t("export.entireTable")),
                None => t("export.entireTable").to_owned(),
            },
            disabled: false,
        });
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(format: DataFormat, disabled: bool, key: Option<&'static str>) -> ExportFormatOption {
        ExportFormatOption {
            format,
            disabled,
            disabled_reason_key: key,
        }
    }

    #[test]
    fn the_format_vocabulary_keeps_the_react_array_order() {
        let values: Vec<&str> = ARRAY_EXPORT_FORMATS.iter().map(|f| f.value()).collect();
        assert_eq!(
            values,
            [
                "csv",
                "tsv",
                "json",
                "markdown",
                "xlsx",
                "parquet",
                "sql_insert",
                "sql_update"
            ]
        );
    }

    #[test]
    fn desktop_current_page_offers_every_format_but_parquet() {
        let options = build_format_options(ExportScope::CurrentPage, true, true);
        assert_eq!(options.len(), 8);
        for entry in &options {
            let expected = entry.format == DataFormat::Parquet;
            assert_eq!(entry.disabled, expected, "{:?}", entry.format);
            if expected {
                assert_eq!(
                    entry.disabled_reason_key,
                    Some("export.formatDisabledParquetRustOnly")
                );
            }
        }
        let streaming = build_format_options(ExportScope::EntireTable, true, true);
        assert!(streaming.iter().all(|o| !o.disabled));
        assert!(disabled_reason_keys(&streaming).is_empty());
    }

    #[test]
    fn sql_update_without_a_key_column_is_disabled_with_its_reason() {
        let options = build_format_options(ExportScope::CurrentPage, true, false);
        let sql_update = format_option(&options, DataFormat::SqlUpdate);
        assert_eq!(
            sql_update,
            Some(&option(
                DataFormat::SqlUpdate,
                true,
                Some("export.formatDisabledNoKey")
            ))
        );
        let web = build_format_options(ExportScope::EntireTable, false, false);
        let web_update = format_option(&web, DataFormat::SqlUpdate)
            .copied()
            .unwrap_or_else(|| ExportFormatOption {
                format: DataFormat::SqlUpdate,
                disabled: false,
                disabled_reason_key: None,
            });
        assert_eq!(
            web_update.disabled_reason_key,
            Some("export.formatDisabledNoKey")
        );
    }

    #[test]
    fn parquet_is_rust_only_and_greyed_off_the_desktop_streaming_scopes() {
        let streaming = build_format_options(ExportScope::EntireTable, true, true);
        assert_eq!(
            format_option(&streaming, DataFormat::Parquet).map(|o| o.disabled),
            Some(false)
        );
        let provided = build_format_options(ExportScope::CurrentPage, true, true);
        assert_eq!(
            format_option(&provided, DataFormat::Parquet).map(|o| o.disabled),
            Some(true)
        );
        let web = build_format_options(ExportScope::EntireTable, false, true);
        assert_eq!(
            format_option(&web, DataFormat::Parquet).map(|o| o.disabled_reason_key),
            Some(Some("export.formatDisabledParquetRustOnly"))
        );
    }

    #[test]
    fn web_streaming_scopes_serve_csv_only() {
        let options = build_format_options(ExportScope::FilteredTable, false, true);
        for entry in &options {
            let expected = entry.format == DataFormat::Csv;
            assert_eq!(entry.disabled, !expected, "{:?}", entry.format);
            if expected {
                continue;
            }
            let expected_reason = if entry.format == DataFormat::Parquet {
                "export.formatDisabledParquetRustOnly"
            } else {
                "export.formatDisabledWebSqlScope"
            };
            assert_eq!(entry.disabled_reason_key, Some(expected_reason));
        }
    }

    #[test]
    fn xlsx_is_never_disabled_except_on_web_streaming_scopes() {
        for scope in [ExportScope::CurrentPage, ExportScope::Selected] {
            for is_desktop in [true, false] {
                let options = build_format_options(scope, is_desktop, true);
                assert_eq!(
                    format_option(&options, DataFormat::Xlsx).map(|o| o.disabled),
                    Some(false)
                );
            }
        }
        for scope in [ExportScope::EntireTable, ExportScope::FilteredTable] {
            let options = build_format_options(scope, true, true);
            assert_eq!(
                format_option(&options, DataFormat::Xlsx).map(|o| o.disabled),
                Some(false)
            );
        }
        let web_streaming = build_format_options(ExportScope::EntireTable, false, true);
        assert_eq!(
            format_option(&web_streaming, DataFormat::Xlsx).map(|o| o.disabled_reason_key),
            Some(Some("export.formatDisabledWebSqlScope"))
        );
    }

    #[test]
    fn the_reasons_are_deduplicated_in_list_order() {
        let options = vec![
            option(DataFormat::Csv, false, None),
            option(
                DataFormat::Parquet,
                true,
                Some("export.formatDisabledParquetRustOnly"),
            ),
            option(
                DataFormat::SqlInsert,
                true,
                Some("export.formatDisabledWebSqlScope"),
            ),
            option(
                DataFormat::SqlUpdate,
                true,
                Some("export.formatDisabledParquetRustOnly"),
            ),
        ];
        assert_eq!(
            disabled_reason_keys(&options),
            vec![
                "export.formatDisabledParquetRustOnly",
                "export.formatDisabledWebSqlScope"
            ]
        );
    }

    #[test]
    fn scope_values_round_trip_through_the_wire_names() {
        for scope in [
            ExportScope::CurrentPage,
            ExportScope::Selected,
            ExportScope::EntireTable,
            ExportScope::FilteredTable,
        ] {
            assert_eq!(ExportScope::from_value(scope.value()), scope);
        }
        assert_eq!(ExportScope::from_value("nope"), ExportScope::CurrentPage);
    }

    #[test]
    fn the_page_scope_is_first_and_carries_its_live_count() {
        let options = build_scope_options(25, 3, None, false);
        assert_eq!(options.len(), 2);
        assert!(options[0].label.contains("25"));
        assert!(options[0].label.contains(t("export.currentPage")));
    }

    #[test]
    fn a_zero_selection_disables_the_selected_scope_but_keeps_it_listed() {
        let options = build_scope_options(25, 0, None, false);
        assert_eq!(options[1].scope, ExportScope::Selected);
        assert!(options[1].disabled);
        assert!(options[1].label.contains("0"));
    }

    #[test]
    fn the_filtered_and_entire_scopes_appear_only_when_offered() {
        let base = build_scope_options(10, 2, None, false);
        assert_eq!(
            base.iter().map(|o| o.scope).collect::<Vec<_>>(),
            vec![ExportScope::CurrentPage, ExportScope::Selected]
        );
        let both = build_scope_options(10, 2, Some(Some(1_000_000)), true);
        assert_eq!(
            both.iter().map(|o| o.scope).collect::<Vec<_>>(),
            vec![
                ExportScope::CurrentPage,
                ExportScope::Selected,
                ExportScope::FilteredTable,
                ExportScope::EntireTable
            ]
        );
        assert!(both[3].label.contains("1000000"));
        let unknown = build_scope_options(10, 2, Some(None), true);
        assert_eq!(unknown[3].label, t("export.entireTable"));
    }
}
