//! Adapt the ER diagram's table schemas into prediction input.
//!
//! Ported from React `packages/frontend/src/lib/relationPrediction/fromTableSchema.ts`
//! (tasklist T033). The ER diagram already loads a full schema per table —
//! columns with types, the primary key, every index and every declared foreign
//! key — so it can predict over a whole database without any extra IPC. That
//! makes it the cheapest place to use the engine, and the one where a missing
//! relationship is most visible. Kept separate from the
//! `EditorRelationMetadata` adapter (React `fromRelationMetadata.ts`, tasklist
//! T081) because the two carry the same facts in different shapes; sharing one
//! would mean bending one shape into the other for no gain.
//!
//! ## Input types
//!
//! React's input is `TableSchema` from `types/connection.ts`. The adapter uses
//! the single canonical facade definition from `connection_types` (T128) —
//! three names at the crate root, `ColumnSchema` via the `types` aggregate —
//! and reads only the name/type/nullability, key and foreign-key columns from
//! the full shape. There are no local slice twins.
//!
//! ## Output types
//!
//! `PredictionColumn`/`DeclaredForeignKey`/`PredictionTable` are the input
//! half of React `relationPrediction/types.ts` — the slice this adapter
//! populates, landed tasklist T033. The `schema` namespace field landed
//! with the engine (`predict_relations/`, tasklist T082): prediction does
//! not cross schemas, so the engine reads it, while this adapter leaves it
//! unset — the ER diagram feeds table names as ids and the metadata
//! adapter (React `fromRelationMetadata.ts`, still to land) is the caller
//! that knows the namespace. The output half of `types.ts`
//! (`PredictionEvidence*`/`RelationCandidate`/`PredictionOptions`) lives
//! with the engine in `predict_relations/`.

use std::collections::HashSet;

use crate::types::ColumnSchema;
use crate::{ForeignKeyInfo, IndexInfo, TableSchema};

/// One column of a table under consideration (React `types.ts`
/// `PredictionColumn`, the fields this adapter fills).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PredictionColumn {
    pub name: String,
    /// Driver-reported type string, e.g. `integer`, `varchar`.
    pub data_type: String,
    pub nullable: bool,
    /// True when the column is indexed (any index), a weak signal of FK usage.
    pub indexed: bool,
}

/// A declared foreign key, so prediction never restates ground truth (React
/// `types.ts` `DeclaredForeignKey`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeclaredForeignKey {
    pub columns: Vec<String>,
    pub referenced_table: String,
    pub referenced_columns: Vec<String>,
}

/// A table to consider as a source and/or target of a relationship (React
/// `types.ts` `PredictionTable`, the fields this adapter fills plus the
/// engine's schema namespace field).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PredictionTable {
    /// Stable identity used in evidence and output.
    pub id: String,
    /// Bare table name, used for name matching.
    pub name: String,
    /// Schema the table lives in; prediction does not cross schemas.
    /// `None` when the caller does not know (React leaves it `undefined`).
    pub schema: Option<String>,
    pub columns: Vec<PredictionColumn>,
    pub primary_key: Vec<String>,
    /// Every column set covered by a unique index (single-column or
    /// composite). A relationship can only target a key, never an arbitrary
    /// column.
    pub unique_column_sets: Vec<Vec<String>>,
    pub declared_foreign_keys: Vec<DeclaredForeignKey>,
}

/// Every column set a relationship may target: the primary key plus each unique
/// index. Non-unique indexes are not keys and are excluded.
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

/// Convert one ER table schema into prediction input.
///
/// `id` is the identity used in the output; the ER diagram keys nodes by table
/// name, so callers normally pass that (and
/// [`to_prediction_tables_from_schemas`] does).
pub fn to_prediction_table_from_schema(id: &str, schema: &TableSchema) -> PredictionTable {
    // Any index (unique or not) marks its columns as indexed. Membership folds
    // case on both sides, exactly like React's `toLowerCase()` pair.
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
        // React's adapter leaves the namespace undefined; callers that know
        // it (the metadata adapter) are the ones to fill it in.
        schema: None,
        columns,
        primary_key: schema.primary_keys.clone(),
        unique_column_sets: unique_column_sets(schema),
        declared_foreign_keys: declared_foreign_keys(schema),
    }
}

/// Convert a whole ER schema into prediction input, keyed by table name.
pub fn to_prediction_tables_from_schemas(schemas: &[TableSchema]) -> Vec<PredictionTable> {
    schemas
        .iter()
        .map(|schema| to_prediction_table_from_schema(&schema.table_name, schema))
        .collect()
}

#[cfg(test)]
mod tests;
