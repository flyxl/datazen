#[cfg(test)]
mod tests;

use crate::{
    format_table_identifier, generate_table_sql, DatabaseRegistry, GeneratedSqlType, TableSchema,
};

pub struct GenerateFallbackOptions<'a> {
    pub schema_prefix: Option<&'a str>,
    pub table_name: &'a str,
    pub table_ref_label: Option<&'a str>,
    pub registry: &'a DatabaseRegistry,
}

fn fallback_quote<'a>(database_type: &str, registry: &'a DatabaseRegistry) -> &'a str {
    registry
        .get(database_type)
        .map(|meta| meta.quote_char.as_str())
        .unwrap_or("\"")
}

pub fn generate_table_sql_with_fallbacks(
    table_schema: Option<&TableSchema>,
    sql_type: GeneratedSqlType,
    database_type: &str,
    opts: &GenerateFallbackOptions<'_>,
) -> String {
    let quote = fallback_quote(database_type, opts.registry);
    if let Some(schema) = table_schema {
        if !schema.columns.is_empty() {
            return generate_table_sql(schema, sql_type, opts.schema_prefix, None, quote);
        }
    }
    let table_ref = format_table_identifier(opts.table_name, opts.schema_prefix, None, quote);
    if sql_type == GeneratedSqlType::Select {
        return format!("SELECT *\nFROM {table_ref};");
    }
    format!(
        "/* No column metadata available for {} */",
        opts.table_ref_label.unwrap_or(opts.table_name)
    )
}
