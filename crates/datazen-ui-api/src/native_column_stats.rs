
pub struct ColumnStatsTable<'a> {
    pub database_type: &'a str,
    pub schema: Option<&'a str>,
    pub table_name: &'a str,
    pub quote_char: char,
}

pub const AVERAGABLE_TYPES: &[&str] = &[
    "bigint",
    "bigserial",
    "decimal",
    "double",
    "float",
    "float4",
    "float8",
    "int",
    "int2",
    "int4",
    "int8",
    "integer",
    "mediumint",
    "money",
    "number",
    "numeric",
    "real",
    "serial",
    "smallint",
    "smallserial",
    "tinyint",
];

fn is_averagable_base(base: &str) -> bool {
    AVERAGABLE_TYPES.binary_search(&base).is_ok()
}

pub fn is_averagable_type(data_type: Option<&str>) -> bool {
    let Some(data_type) = data_type else {
        return false;
    };
    let base = data_type.trim().to_lowercase();
    let base = base.split('(').next().unwrap_or_default().trim();
    if is_averagable_base(base) {
        return true;
    }
    base.split_whitespace()
        .next()
        .is_some_and(is_averagable_base)
}

fn escape_ident(name: &str, quote_char: char) -> String {
    match quote_char {
        '`' => format!("`{}`", name.replace('`', "``")),
        '"' => format!("\"{}\"", name.replace('"', "\"\"")),
        '[' => format!("[{}]", name.replace(']', "]]")),
        _ => name.to_owned(),
    }
}

fn qualified_table(table: &ColumnStatsTable<'_>) -> String {
    [table.schema, Some(table.table_name)]
        .into_iter()
        .flatten()
        .map(|segment| escape_ident(segment, table.quote_char))
        .collect::<Vec<_>>()
        .join(".")
}

const AVGLESS_ALIASES: [&str; 5] = [
    "row_count",
    "non_null_count",
    "distinct_count",
    "min_value",
    "max_value",
];

pub fn build_column_stats_sql(
    table: &ColumnStatsTable<'_>,
    column: &str,
    include_avg: bool,
) -> String {
    let quoted_column = format!(
        "{}.{}",
        escape_ident(table.table_name, table.quote_char),
        escape_ident(column, table.quote_char)
    );
    let mut selectors = vec![
        format!("COUNT(*) AS {}", AVGLESS_ALIASES[0]),
        format!("COUNT({quoted_column}) AS {}", AVGLESS_ALIASES[1]),
        format!("COUNT(DISTINCT {quoted_column}) AS {}", AVGLESS_ALIASES[2]),
        format!("MIN({quoted_column}) AS {}", AVGLESS_ALIASES[3]),
        format!("MAX({quoted_column}) AS {}", AVGLESS_ALIASES[4]),
    ];
    if include_avg {
        selectors.push(format!("AVG({quoted_column}) AS avg_value"));
    }
    format!(
        "SELECT {} FROM {}",
        selectors.join(", "),
        qualified_table(table)
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct NativeColumnStats {
    pub row: Vec<serde_json::Value>,
    pub include_avg: bool,
}
