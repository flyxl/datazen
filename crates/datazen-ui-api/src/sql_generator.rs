use crate::types::ColumnSchema;
use crate::TableSchema;

wire_enum! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum GeneratedSqlType {
        Select => "select",
        Insert => "insert",
        Update => "update",
        Delete => "delete",
    }
}

impl std::fmt::Display for GeneratedSqlType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

pub struct TableSqlDialect {
    pub format_table_ref: Box<dyn Fn(&str, Option<&str>) -> String>,
    pub generate_sql: Box<dyn Fn(GeneratedSqlType, &str, &TableSchema) -> String>,
}

pub struct BaseTableSqlGenerator {
    pub quote_char: String,
}

impl BaseTableSqlGenerator {
    pub fn new(quote_char: &str) -> Self {
        Self {
            quote_char: quote_char.to_owned(),
        }
    }

    pub fn quote(&self, ident: &str) -> String {
        match self.quote_char.as_str() {
            "`" => format!("`{}`", ident.replace('`', "``")),
            "\"" => format!("\"{}\"", ident.replace('"', "\"\"")),
            "[" => format!("[{}]", ident.replace(']', "]]")),
            _ => ident.to_owned(),
        }
    }

    pub fn format_table_ref(&self, table_name: &str, schema_prefix: Option<&str>) -> String {
        match schema_prefix {
            Some(prefix) if !prefix.trim().is_empty() => {
                format!("{}.{}", self.quote(prefix.trim()), self.quote(table_name))
            }
            _ => self.quote(table_name),
        }
    }

    pub fn generate_select(&self, table_ref: &str, schema: &TableSchema) -> String {
        if schema.columns.is_empty() {
            return format!("SELECT *\nFROM {table_ref};");
        }
        let cols = schema
            .columns
            .iter()
            .map(|column| self.quote(&column.name))
            .collect::<Vec<_>>()
            .join(", ");
        format!("SELECT {cols}\nFROM {table_ref};")
    }

    pub fn generate_insert(&self, table_ref: &str, schema: &TableSchema) -> String {
        if schema.columns.is_empty() {
            return format!("INSERT INTO {table_ref}\nDEFAULT VALUES;");
        }
        let insertable: Vec<&ColumnSchema> = schema
            .columns
            .iter()
            .filter(|column| column.is_auto_increment != Some(true))
            .collect();
        if insertable.is_empty() {
            return format!("INSERT INTO {table_ref}\nDEFAULT VALUES;");
        }
        let col_list = insertable
            .iter()
            .map(|column| format!("  {}", self.quote(&column.name)))
            .collect::<Vec<_>>()
            .join(",\n");
        let val_list = insertable
            .iter()
            .map(|column| {
                if let Some(default) = column
                    .default_value
                    .as_ref()
                    .filter(|value| !value.is_empty())
                {
                    return format!("  {default}");
                }
                let lower = column.data_type.to_lowercase();
                if lower.contains("int") || lower.contains("numeric") {
                    "  0".to_owned()
                } else {
                    "  ''".to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join(",\n");
        format!("INSERT INTO {table_ref} (\n{col_list}\n) VALUES (\n{val_list}\n);")
    }

    fn primary_key_names(&self, schema: &TableSchema) -> Vec<String> {
        if !schema.primary_keys.is_empty() {
            return schema.primary_keys.clone();
        }
        schema
            .columns
            .iter()
            .filter(|column| column.is_primary_key == Some(true))
            .map(|column| column.name.clone())
            .collect()
    }

    fn where_clause(&self, schema: &TableSchema) -> String {
        let pks = self.primary_key_names(schema);
        if pks.is_empty() {
            return "/* WARNING: Primary Key not found. Specify condition */".to_owned();
        }
        pks.iter()
            .map(|pk| format!("{} = ", self.quote(pk)))
            .collect::<Vec<_>>()
            .join(" AND ")
    }

    pub fn generate_update(&self, table_ref: &str, schema: &TableSchema) -> String {
        if schema.columns.is_empty() {
            return format!("/* No column metadata available for UPDATE {table_ref} */");
        }
        let non_pk: Vec<&ColumnSchema> = schema
            .columns
            .iter()
            .filter(|column| {
                !schema.primary_keys.contains(&column.name) && column.is_primary_key != Some(true)
            })
            .collect();
        let targets: Vec<&ColumnSchema> = if non_pk.is_empty() {
            schema.columns.iter().collect()
        } else {
            non_pk
        };
        let set_clauses = targets
            .iter()
            .map(|column| format!("  {} = ''", self.quote(&column.name)))
            .collect::<Vec<_>>()
            .join(",\n");
        format!(
            "UPDATE {table_ref}\nSET\n{set_clauses}\nWHERE {};",
            self.where_clause(schema)
        )
    }

    pub fn generate_delete(&self, table_ref: &str, schema: &TableSchema) -> String {
        if schema.columns.is_empty() {
            return format!("/* No column metadata available for DELETE {table_ref} */");
        }
        format!(
            "DELETE FROM {table_ref}\nWHERE {};",
            self.where_clause(schema)
        )
    }

    pub fn generate_sql(
        &self,
        sql_type: GeneratedSqlType,
        table_ref: &str,
        schema: &TableSchema,
    ) -> String {
        match sql_type {
            GeneratedSqlType::Select => self.generate_select(table_ref, schema),
            GeneratedSqlType::Insert => self.generate_insert(table_ref, schema),
            GeneratedSqlType::Update => self.generate_update(table_ref, schema),
            GeneratedSqlType::Delete => self.generate_delete(table_ref, schema),
        }
    }
}

pub fn format_table_identifier(
    table_name: &str,
    schema_prefix: Option<&str>,
    dialect: Option<&TableSqlDialect>,
    fallback_quote: &str,
) -> String {
    if let Some(dialect) = dialect {
        return (dialect.format_table_ref)(table_name, schema_prefix);
    }
    BaseTableSqlGenerator::new(fallback_quote).format_table_ref(table_name, schema_prefix)
}

pub fn generate_table_sql(
    schema: &TableSchema,
    sql_type: GeneratedSqlType,
    schema_prefix: Option<&str>,
    dialect: Option<&TableSqlDialect>,
    fallback_quote: &str,
) -> String {
    let base = BaseTableSqlGenerator::new(fallback_quote);
    let table_ref = match dialect {
        Some(dialect) => (dialect.format_table_ref)(&schema.table_name, schema_prefix),
        None => base.format_table_ref(&schema.table_name, schema_prefix),
    };
    match dialect {
        Some(dialect) => (dialect.generate_sql)(sql_type, &table_ref, schema),
        None => base.generate_sql(sql_type, &table_ref, schema),
    }
}

#[cfg(test)]
mod tests;
