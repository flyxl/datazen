use serde_json::json;

use datazen_ui::components::data_table::column_stats_dialog::StatsValue;
use datazen_ui::hooks::use_column_stats::parse_column_stats_row;
use datazen_ui_api::native_column_stats::{
    build_column_stats_sql, is_averagable_type, ColumnStatsTable,
};

fn row(cells: &[serde_json::Value]) -> Vec<serde_json::Value> {
    cells.to_vec()
}

#[test]
fn the_sql_is_dialect_quoted_schema_qualified_and_positional() {
    let table = ColumnStatsTable {
        database_type: "postgresql",
        schema: Some("public"),
        table_name: "orders",
        quote_char: '"',
    };
    assert_eq!(
        build_column_stats_sql(&table, "price", true),
        "SELECT COUNT(*) AS row_count, COUNT(\"orders\".\"price\") AS non_null_count, \
         COUNT(DISTINCT \"orders\".\"price\") AS distinct_count, MIN(\"orders\".\"price\") AS min_value, \
         MAX(\"orders\".\"price\") AS max_value, AVG(\"orders\".\"price\") AS avg_value FROM \"public\".\"orders\""
    );
    let sql = build_column_stats_sql(&table, "note", false);
    assert!(!sql.contains("AVG"));
    assert!(sql.contains("COUNT(DISTINCT \"orders\".\"note\")"));
    let mysql = ColumnStatsTable {
        database_type: "mysql",
        schema: None,
        table_name: "or`ders",
        quote_char: '`',
    };
    assert!(build_column_stats_sql(&mysql, "co`l", false).contains("FROM `or``ders`"));
    assert!(build_column_stats_sql(&mysql, "co`l", false).contains("COUNT(`or``ders`.`co``l`)"));
    let mssql = ColumnStatsTable {
        database_type: "sqlserver",
        schema: Some("dbo"),
        table_name: "or]ders",
        quote_char: '[',
    };
    assert!(build_column_stats_sql(&mssql, "col", false).contains("FROM [dbo].[or]]ders]"));
    let none = ColumnStatsTable {
        database_type: "redis",
        schema: None,
        table_name: "orders",
        quote_char: '\0',
    };
    assert!(build_column_stats_sql(&none, "col", false).contains("FROM orders"));
}

#[test]
fn averagable_types_decide_by_base_and_first_word() {
    assert!(is_averagable_type(Some("numeric(10,2)")));
    assert!(is_averagable_type(Some("INTEGER")));
    assert!(is_averagable_type(Some("bigint")));
    assert!(is_averagable_type(Some("double precision")));
    assert!(is_averagable_type(Some("int unsigned")));
    assert!(is_averagable_type(Some("  float8  ")));
    assert!(!is_averagable_type(Some("text")));
    assert!(!is_averagable_type(Some("timestamp with time zone")));
    assert!(!is_averagable_type(Some("boolean")));
    assert!(!is_averagable_type(Some("")));
    assert!(!is_averagable_type(None));
}

#[test]
fn the_row_parser_is_positional_and_null_honest() {
    let cells = row(&[
        json!(1_000_000),
        json!(999_994),
        json!(7),
        json!("a"),
        json!("z"),
        json!(19.5),
    ]);
    let stats = parse_column_stats_row(Some(&cells), true);
    assert_eq!(stats.row_count, Some(1_000_000));
    assert_eq!(stats.non_null_count, Some(999_994));
    assert_eq!(stats.null_count, Some(6));
    assert_eq!(stats.distinct_count, Some(7));
    assert_eq!(stats.min, StatsValue::Text("a".to_owned()));
    assert_eq!(stats.max, StatsValue::Text("z".to_owned()));
    assert_eq!(stats.avg, StatsValue::Number(19.5));
    assert!(stats.supports_avg);

    let stats = parse_column_stats_row(Some(&cells), false);
    assert_eq!(stats.avg, StatsValue::Null);
    assert!(!stats.supports_avg);

    let stringy = row(&[
        json!("1000"),
        json!(" 994 "),
        json!("n/a"),
        json!(null),
        json!(null),
    ]);
    let stats = parse_column_stats_row(Some(&stringy), false);
    assert_eq!(stats.row_count, Some(1000));
    assert_eq!(stats.non_null_count, Some(994));
    assert_eq!(stats.null_count, Some(6));
    assert_eq!(stats.distinct_count, None, "'n/a' is not a count");
    assert_eq!(stats.min, StatsValue::Null);

    let short = row(&[json!(10), json!(10)]);
    let stats = parse_column_stats_row(Some(&short), false);
    assert_eq!(stats.row_count, Some(10));
    assert_eq!(stats.distinct_count, None);
    assert_eq!(stats.min, StatsValue::Null);

    let stats = parse_column_stats_row(None, false);
    assert_eq!(stats.row_count, None);
    assert_eq!(stats.null_count, None);
}
