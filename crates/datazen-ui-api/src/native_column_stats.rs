//! Aggregate SQL shared by the port and the column statistics lifecycle.

/// The table half of a stats target: identity + the quoting style.
pub struct ColumnStatsTable<'a> {
    /// The connection's database type (identity; the registry seam
    /// resolves the quote char below).
    pub database_type: &'a str,
    /// PG-family schema qualifier; `None` routes via the database only.
    pub schema: Option<&'a str>,
    pub table_name: &'a str,
    /// The registry-resolved quote char (`escapeIdent`'s `quoteChar`).
    pub quote_char: char,
}

/// Base type names whose `AVG(col)` is defined in every supported
/// dialect, sorted for the binary search. The numeric families aggregate
/// everywhere; `AVG(text)` does not exist in PostgreSQL and would fail
/// the whole single statement — one non-aggregable column must not cost
/// the other five values.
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

/// `isAveragableType`: whether `AVG(col)` is worth asking for. Unknown
/// types err on the side of *not* averaging (a text column shows five
/// honest values instead of six). The base name — lower-cased, width
/// suffix cut — decides, but the first word decides too: `double
/// precision` (PG) and `int unsigned` (MySQL) are numeric families
/// written in two words.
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

/// `escapeIdent` (lib/databaseTypes.ts, the registry seam's quoting
/// half): double the delimiter inside, wrap in it; the `none` style
/// passes through.
fn escape_ident(name: &str, quote_char: char) -> String {
    match quote_char {
        '`' => format!("`{}`", name.replace('`', "``")),
        '"' => format!("\"{}\"", name.replace('"', "\"\"")),
        '[' => format!("[{}]", name.replace(']', "]]")),
        _ => name.to_owned(),
    }
}

/// `qualifiedTable`: quote `schema.table` for the dialect — the same
/// walk the SQL templates use.
fn qualified_table(table: &ColumnStatsTable<'_>) -> String {
    [table.schema, Some(table.table_name)]
        .into_iter()
        .flatten()
        .map(|segment| escape_ident(segment, table.quote_char))
        .collect::<Vec<_>>()
        .join(".")
}

/// The stable projection order the row parser expects.
const AVGLESS_ALIASES: [&str; 5] = [
    "row_count",
    "non_null_count",
    "distinct_count",
    "min_value",
    "max_value",
];

/// `buildColumnStatsSql`: the single-statement aggregate for one column
/// — one round trip, computed server-side. Aliases stay unquoted
/// snake_case (valid bare identifiers everywhere; the row is parsed by
/// position).
pub fn build_column_stats_sql(
    table: &ColumnStatsTable<'_>,
    column: &str,
    include_avg: bool,
) -> String {
    // A qualified column also prevents SQLite from treating a missing
    // double-quoted identifier as a string if the table schema changes.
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

/// An aggregate row and whether the database column supports averaging.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeColumnStats {
    pub row: Vec<serde_json::Value>,
    pub include_avg: bool,
}
