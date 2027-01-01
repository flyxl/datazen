//! Adapt verified native ER facts without changing the shared predictor.
use super::{DeclaredForeignKey, PredictionColumn, PredictionTable};
use crate::native_er_catalog::{Identity, PredictionMetadata, Reply, Request};
use std::collections::{BTreeMap, BTreeSet};

/// The owner supplies its still-current request (attachment and epoch) and
/// the exact physical namespace it resolved, not the navigator's display label.
pub fn from_verified_catalog(
    expected: &Request,
    physical_schema: Option<&str>,
    reply: &Reply,
) -> Option<Vec<PredictionTable>> {
    if &reply.request != expected {
        return None;
    }
    let tables = reply.result.as_ref().ok()?;
    let names: BTreeSet<_> = expected.tables.iter().map(String::as_str).collect();
    if names.len() != tables.len() || names.len() != expected.tables.len() {
        return None;
    }
    let mut by_name = BTreeMap::new();
    for table in tables {
        let id = &table.relation;
        if id.database != expected.database
            || id.schema.as_deref() != physical_schema
            || !names.contains(id.table.as_str())
            || by_name
                .insert(id.table.to_ascii_lowercase(), table)
                .is_some()
        {
            return None;
        }
    }
    tables
        .iter()
        .map(|table| {
            let PredictionMetadata::Complete { nullable, indexes } = &table.prediction else {
                return None;
            };
            let id = &table.relation;
            let cols = column_names(table.columns.iter().map(|c| c.name.as_str()))?;
            if nullable.len() != cols.len() {
                return None;
            }
            let keys = |names: &[String]| {
                names
                    .iter()
                    .map(|n| cols.get(&n.to_ascii_lowercase()).map(|v| (*v).to_owned()))
                    .collect::<Option<Vec<_>>>()
            };
            let valid_indexes = indexes
                .iter()
                .map(|i| {
                    if i.columns.is_empty() {
                        return None;
                    }
                    Some((i.unique, keys(&i.columns)?))
                })
                .collect::<Option<Vec<_>>>()?;
            let indexed: BTreeSet<_> = valid_indexes
                .iter()
                .flat_map(|(_, cols)| cols.iter().map(String::as_str))
                .collect();
            let columns = table
                .columns
                .iter()
                .map(|col| {
                    Some(PredictionColumn {
                        name: col.name.clone(),
                        data_type: col.sql_type.clone(),
                        nullable: *nullable.get(&col.name)?,
                        indexed: indexed.contains(col.name.as_str()),
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            let primary_key = keys(&table.primary_keys)?;
            let declared_foreign_keys = table
                .foreign_keys
                .iter()
                .map(|fk| {
                    if fk.columns.is_empty()
                        || fk.columns.len() != fk.target_columns.len()
                        || fk.target.database != id.database
                        || fk.target.schema != id.schema
                    {
                        return None;
                    }
                    let target = by_name.get(&fk.target.table.to_ascii_lowercase());
                    let referenced_columns = target
                        .and_then(|t| {
                            let map = column_names(t.columns.iter().map(|c| c.name.as_str()))?;
                            if fk.target_columns.iter().all(Option::is_none) {
                                if t.primary_keys.len() != fk.columns.len() {
                                    return None;
                                }
                                return t
                                    .primary_keys
                                    .iter()
                                    .map(|n| {
                                        map.get(&n.to_ascii_lowercase()).map(|v| (*v).to_owned())
                                    })
                                    .collect();
                            }
                            fk.target_columns
                                .iter()
                                .map(|n| {
                                    map.get(&n.as_ref()?.to_ascii_lowercase())
                                        .map(|v| (*v).to_owned())
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    // Preserve declared source suppression even for unknown targets.
                    Some(DeclaredForeignKey {
                        columns: keys(&fk.columns)?,
                        referenced_table: identity(target.map_or(&fk.target, |t| &t.relation)),
                        referenced_columns,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            Some(PredictionTable {
                id: identity(id),
                name: id.table.clone(),
                schema: Some(namespace(id)),
                columns,
                primary_key,
                unique_column_sets: valid_indexes
                    .iter()
                    .filter(|(unique, _)| *unique)
                    .map(|(_, v)| v.clone())
                    .collect(),
                declared_foreign_keys,
            })
        })
        .collect()
}

fn column_names<'a>(names: impl Iterator<Item = &'a str>) -> Option<BTreeMap<String, &'a str>> {
    let mut columns = BTreeMap::new();
    for name in names {
        if columns.insert(name.to_ascii_lowercase(), name).is_some() {
            return None;
        }
    }
    Some(columns)
}

fn namespace(value: &Identity) -> String {
    let database = &value.database;
    match &value.schema {
        Some(schema) => format!("{}:{database}+{}:{schema}", database.len(), schema.len()),
        None => format!("{}:{database}-", database.len()),
    }
}

fn identity(value: &Identity) -> String {
    format!("{}{}:{}", namespace(value), value.table.len(), value.table)
}

#[cfg(test)]
mod tests;
