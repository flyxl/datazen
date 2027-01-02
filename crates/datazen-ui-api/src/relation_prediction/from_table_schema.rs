
use std::collections::HashSet;

use crate::types::ColumnSchema;
use crate::{ForeignKeyInfo, IndexInfo, TableSchema};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PredictionColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub indexed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeclaredForeignKey {
    pub columns: Vec<String>,
    pub referenced_table: String,
    pub referenced_columns: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PredictionTable {
    pub id: String,
    pub name: String,
    pub schema: Option<String>,
    pub columns: Vec<PredictionColumn>,
    pub primary_key: Vec<String>,
    pub unique_column_sets: Vec<Vec<String>>,
    pub declared_foreign_keys: Vec<DeclaredForeignKey>,
}

fn unique_column_sets(schema: &TableSchema) -> Vec<Vec<String>> {
    let mut sets = Vec::new();
    if !schema.primary_keys.is_empty() {
        sets.push(schema.primary_keys.clone());
    }
    for index in &schema.indexes {
        if !index.is_unique || index.columns.is_empty() {
            continue;
        }
        sets.push(index.columns.clone());
    }
    sets
}

fn declared_foreign_keys(schema: &TableSchema) -> Vec<DeclaredForeignKey> {
    schema
        .foreign_keys
        .iter()
        .map(|fk| DeclaredForeignKey {
            columns: fk.columns.clone(),
            referenced_table: fk.referenced_table.clone(),
            referenced_columns: fk.referenced_columns.clone(),
        })
        .collect()
}

pub fn to_prediction_table_from_schema(id: &str, schema: &TableSchema) -> PredictionTable {
    let mut indexed: HashSet<String> = HashSet::new();
    for index in &schema.indexes {
        for column in &index.columns {
            indexed.insert(column.to_lowercase());
        }
    }
    let columns = schema
        .columns
        .iter()
        .map(|column| PredictionColumn {
            name: column.name.clone(),
            data_type: column.data_type.clone(),
            nullable: column.nullable,
            indexed: indexed.contains(&column.name.to_lowercase()),
        })
        .collect();
    PredictionTable {
        id: id.to_string(),
        name: schema.table_name.clone(),
        schema: None,
        columns,
        primary_key: schema.primary_keys.clone(),
        unique_column_sets: unique_column_sets(schema),
        declared_foreign_keys: declared_foreign_keys(schema),
    }
}

pub fn to_prediction_tables_from_schemas(schemas: &[TableSchema]) -> Vec<PredictionTable> {
    schemas
        .iter()
        .map(|schema| to_prediction_table_from_schema(&schema.table_name, schema))
        .collect()
}

#[cfg(test)]
mod tests;
