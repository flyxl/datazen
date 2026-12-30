//! Native formatting worker provider. Only Rust algorithms and typed SQL
//! options cross this boundary; formatted SQL is never executed.

use datazen_sql_formatter::{Dialect, Indent, KeywordCase, LogicalOperatorNewline, Options};
use datazen_ui_api::{native_sql_format::NativeSqlFormatLanguage, SqlFormatRequest};

pub(crate) use datazen_sql_formatter::Error as NativeSqlFormatError;
pub(crate) mod worker;
pub mod workflow;
pub(crate) mod workflow_port;

const INPUT_LIMIT: usize = datazen_sql_formatter::MAX_INPUT_BYTES;
const OUTPUT_LIMIT: usize = datazen_sql_formatter::MAX_OUTPUT_BYTES;

pub(crate) fn supports_language(language: NativeSqlFormatLanguage) -> bool {
    Dialect::from_wire(language.wire()).is_some_and(datazen_sql_formatter::supports_dialect)
}

pub(crate) fn format_native_sql(
    sql: &str,
    request: &SqlFormatRequest,
) -> Result<String, NativeSqlFormatError> {
    use NativeSqlFormatError::InvalidOptions;

    if request.indent_style != "standard" {
        return Err(InvalidOptions);
    }
    let options = Options {
        dialect: Dialect::from_wire(&request.language).ok_or(InvalidOptions)?,
        keyword_case: match request.keyword_case.as_str() {
            "preserve" => KeywordCase::Preserve,
            "upper" => KeywordCase::Upper,
            "lower" => KeywordCase::Lower,
            _ => return Err(InvalidOptions),
        },
        indent: match (request.tab_width, request.use_tabs) {
            (1, true) => Indent::Tabs,
            (2 | 4, false) => Indent::Spaces(request.tab_width as u8),
            _ => return Err(InvalidOptions),
        },
        logical_operator_newline: match request.logical_operator_newline.as_str() {
            "before" => LogicalOperatorNewline::Before,
            "after" => LogicalOperatorNewline::After,
            _ => return Err(InvalidOptions),
        },
        lines_between_queries: u8::try_from(request.lines_between_queries)
            .map_err(|_| InvalidOptions)?,
    };
    datazen_sql_formatter::format(sql, &options)
}
